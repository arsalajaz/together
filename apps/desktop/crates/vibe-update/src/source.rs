//! Where new versions come from: a list and files on a web server, next to each other.

use crate::UpdateError;
use crate::folder::Folder;
use crate::release::{Package, Release};
use aws_lc_rs::digest::{Context, SHA256};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use reqwest::header::{CONTENT_RANGE, RANGE};
use reqwest::{Client, Response, StatusCode, Url};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Of the list. `scripts/release.mjs` uses the same name.
const LIST: &str = "latest.json";
const LARGEST_LIST: usize = 64 * 1024;

const TO_CONNECT: Duration = Duration::from_secs(15);
/// Without a single byte. How long a whole file takes depends on the connection.
const SILENCE: Duration = Duration::from_secs(30);

pub struct Source {
    /// The folder that has the list and the files. Ends with a slash.
    folder: Url,
    key: Vec<u8>,
}

impl Source {
    /// What `scripts/package.mjs --update-url` built in.
    pub fn built_in() -> Option<Self> {
        let source = Self::new(
            option_env!("VIBE_UPDATE_URL")?,
            option_env!("VIBE_UPDATE_KEY")?,
        );
        if source.is_none() {
            tracing::error!("built with a wrong address or key for updates");
        }
        source
    }

    /// `key` is the public one, in Base64.
    pub fn new(address: &str, key: &str) -> Option<Self> {
        let folder = Url::parse(address).ok()?;
        let key = BASE64.decode(key).ok()?;
        let fits = matches!(folder.scheme(), "http" | "https")
            && folder.path().ends_with('/')
            && key.len() == 32;
        fits.then_some(Self { folder, key })
    }

    pub(crate) fn address_of(&self, name: &str) -> Result<String, UpdateError> {
        self.url(name).map(Into::into)
    }

    fn url(&self, name: &str) -> Result<Url, UpdateError> {
        let url = self.folder.join(name);
        url.map_err(|_| UpdateError::Unreadable("the name of a file"))
    }

    fn client(&self) -> Result<Client, UpdateError> {
        Client::builder()
            .user_agent("Vibe")
            .connect_timeout(TO_CONNECT)
            .read_timeout(SILENCE)
            // Also after a redirect. Only a test has an address without TLS.
            .https_only(self.folder.scheme() == "https")
            .build()
            .map_err(network)
    }

    pub(crate) async fn latest(&self) -> Result<Release, UpdateError> {
        let request = self.client()?.get(self.url(LIST)?);
        let mut answer = successful(request.send().await.map_err(network)?)?;
        let mut list = Vec::new();
        while let Some(piece) = answer.chunk().await.map_err(network)? {
            list.extend_from_slice(&piece);
            if list.len() > LARGEST_LIST {
                return Err(UpdateError::Unreadable("too long"));
            }
        }
        Release::open(&list, &self.key)
    }

    /// Goes on where the last time ended.
    pub(crate) async fn get(
        &self,
        package: &Package,
        folder: &Folder,
    ) -> Result<PathBuf, UpdateError> {
        let (whole, part) = (folder.file(&package.name), folder.part(&package.name));
        if is_the_one(&whole, package) {
            return Ok(whole);
        }
        let mut have = part.metadata().map_or(0, |part| part.len());
        if have >= package.size {
            have = 0;
        }
        let mut request = self.client()?.get(self.url(&package.name)?);
        if have > 0 {
            request = request.header(RANGE, format!("bytes={have}-"));
        }
        let mut answer = successful(request.send().await.map_err(network)?)?;
        if !goes_on_from(&answer, have) {
            have = 0;
        }
        let mut file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&part)?;
        file.set_len(have)?;
        file.seek(SeekFrom::End(0))?;
        while let Some(piece) = answer.chunk().await.map_err(network)? {
            have += piece.len() as u64;
            if have > package.size {
                break;
            }
            file.write_all(&piece)?;
        }
        file.sync_all()?;
        drop(file);
        if have < package.size {
            return Err(UpdateError::Network("it ended early"));
        }
        if !is_the_one(&part, package) {
            std::fs::remove_file(&part)?;
            return Err(UpdateError::Damaged);
        }
        std::fs::rename(&part, &whole)?;
        Ok(whole)
    }
}

/// Whether the server sends what comes after the first `have` bytes, and not all of it again.
fn goes_on_from(answer: &Response, have: u64) -> bool {
    let range = answer.headers().get(CONTENT_RANGE);
    let range = range.and_then(|range| range.to_str().ok());
    answer.status() == StatusCode::PARTIAL_CONTENT
        && range.is_some_and(|range| range.starts_with(&format!("bytes {have}-")))
}

fn successful(answer: Response) -> Result<Response, UpdateError> {
    if answer.status().is_success() {
        Ok(answer)
    } else {
        Err(UpdateError::Refused(answer.status().as_u16()))
    }
}

/// Without the address, which the library's own words have in them.
fn network(error: reqwest::Error) -> UpdateError {
    UpdateError::Network(if error.is_timeout() {
        "it took too long"
    } else if error.is_connect() {
        "no connection"
    } else {
        "it was interrupted"
    })
}

fn is_the_one(file: &Path, package: &Package) -> bool {
    let fits = file.metadata().is_ok_and(|file| file.len() == package.size);
    fits && checksum(file).is_ok_and(|sum| sum == package.sha256)
}

fn checksum(file: &Path) -> io::Result<[u8; 32]> {
    let mut file = File::open(file)?;
    let mut sum = Context::new(&SHA256);
    let mut piece = vec![0; 64 * 1024];
    loop {
        match file.read(&mut piece)? {
            0 => break,
            read => sum.update(&piece[..read]),
        }
    }
    let mut result = [0; 32];
    result.copy_from_slice(sum.finish().as_ref());
    Ok(result)
}
