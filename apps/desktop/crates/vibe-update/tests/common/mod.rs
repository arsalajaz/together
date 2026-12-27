//! A web server with a release on it, and apps to update. Also used by the walkthrough of
//! `vibe-desktop`.

#![allow(dead_code)] // Not everybody uses all of it.

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use vibe_update::{Obstacle, Place, Source, Updater, Version};

const COMPUTERS: [&str; 4] = ["macos-arm64", "macos-x64", "windows-arm64", "windows-x64"];
pub const FILE: &str = "Vibe-0.2.0.zip";

/// A folder of its own, gone after the test.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("vibe-update-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).expect("a folder");
        // Without the links in the path of the system's own folder.
        Self(folder.canonicalize().expect("exists"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
pub struct Shelf {
    pub files: HashMap<String, Vec<u8>>,
    /// The connection ends after this many bytes of a file, once.
    pub breaks_after: Option<usize>,
    /// The connection stays open after this many bytes of a file, but nothing more comes. Once.
    pub stalls_after: Option<usize>,
    stalled: Vec<TcpStream>,
    /// Sends everything, whatever part was asked for.
    pub ignores_ranges: bool,
    /// Which file, from which byte on.
    pub asked: Vec<(String, usize)>,
}

pub struct Web {
    shelf: Arc<Mutex<Shelf>>,
    pub address: String,
    key: Ed25519KeyPair,
}

impl Web {
    pub fn start() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a free port");
        let port = listener.local_addr().expect("bound").port();
        let shelf = Arc::new(Mutex::new(Shelf::default()));
        let shared = shelf.clone();
        std::thread::spawn(move || {
            for client in listener.incoming().flatten() {
                let mut lines = BufReader::new(&client).lines().map_while(Result::ok);
                let first = lines.next().unwrap_or_default();
                let mut from = 0;
                for line in lines.take_while(|line| !line.is_empty()) {
                    if let Some(range) = line.to_lowercase().strip_prefix("range: bytes=") {
                        from = range.trim_end_matches('-').parse().expect("a number");
                    }
                }
                let name = first.split(' ').nth(1).unwrap_or_default();
                let name = name.trim_start_matches("/files/").to_owned();
                let mut shelf = shared.lock().expect("no test failed here");
                shelf.asked.push((name.clone(), from));
                let _ = answer(&client, &mut shelf, &name, from);
            }
        });
        Self {
            shelf,
            address: format!("http://127.0.0.1:{port}/files/"),
            key: Ed25519KeyPair::generate().expect("a key"),
        }
    }

    pub fn shelf(&self) -> std::sync::MutexGuard<'_, Shelf> {
        self.shelf.lock().expect("no test failed here")
    }

    /// Puts a release there that says it is `version`. `change` changes its list.
    pub fn publish(&self, version: &str, file: &[u8], change: impl Fn(&mut Value)) {
        let sum = digest(&SHA256, file);
        let sum: String = sum.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        let mut entry = json!({
            "name": FILE,
            "size": file.len(),
            "sha256": sum,
            "minimumSystem": "1.0",
            "installer": "Vibe-0.2.0.dmg",
        });
        change(&mut entry);
        let files: HashMap<_, _> = COMPUTERS.map(|name| (name, entry.clone())).into();
        let signed = json!({ "format": 1, "version": version, "files": files }).to_string();
        let signature = BASE64.encode(self.key.sign(signed.as_bytes()));
        let list = json!({ "signed": signed, "signature": signature }).to_string();
        let mut shelf = self.shelf();
        shelf.files.insert("latest.json".into(), list.into_bytes());
        shelf.files.insert(FILE.into(), file.to_owned());
    }

    pub fn source(&self) -> Source {
        let key = BASE64.encode(self.key.public_key().as_ref());
        Source::new(&self.address, &key).expect("valid")
    }

    pub fn updater(&self, place: Result<Place, Obstacle>, folder: &Folder) -> Updater {
        let waiting = folder.0.join("waiting");
        Updater::new(self.source(), place, waiting, Version::new(0, 1, 0))
    }
}

fn answer(
    mut client: &TcpStream,
    shelf: &mut Shelf,
    name: &str,
    from: usize,
) -> std::io::Result<()> {
    let Some(file) = shelf.files.get(name) else {
        return client.write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n");
    };
    let from = if shelf.ignores_ranges { 0 } else { from };
    let rest = &file[from..];
    let status = if from > 0 { "206 Partial" } else { "200 OK" };
    let range = format!("bytes {from}-{}/{}", file.len() - 1, file.len());
    write!(
        client,
        "HTTP/1.1 {status}\r\ncontent-length: {}\r\ncontent-range: {range}\r\n\
         connection: close\r\n\r\n",
        rest.len()
    )?;
    if name == FILE
        && let Some(end) = shelf.breaks_after.take()
    {
        return client.write_all(&rest[..end]);
    }
    if name == FILE
        && let Some(end) = shelf.stalls_after.take()
    {
        shelf.stalled.push(client.try_clone()?);
        return client.write_all(&rest[..end]);
    }
    client.write_all(rest)
}

/// An app that nothing is ever put in the place of.
pub fn some_place(folder: &Folder) -> Place {
    let program = if cfg!(target_os = "macos") {
        folder.0.join("Old.app/Contents/MacOS/Vibe")
    } else {
        std::fs::write(folder.0.join("Uninstall.exe"), "").expect("writes");
        folder.0.join("Vibe.exe")
    };
    std::fs::create_dir_all(program.parent().expect("a folder")).expect("a folder");
    Place::around(&program).expect("can be replaced")
}

/// What belongs to a Mac: apps that are folders, and their signatures.
#[cfg(target_os = "macos")]
pub mod on_a_mac {
    use super::Folder;
    use std::fs::{Permissions, set_permissions};
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;
    use std::process::Command;

    pub fn must(command: &mut Command) {
        let output = command.output().expect("starts");
        assert!(output.status.success(), "{command:?}: {output:?}");
    }

    /// An app that says which version it is.
    pub fn app(bundle: &Path, version: &str) {
        let program = bundle.join("Contents/MacOS/Vibe");
        std::fs::create_dir_all(program.parent().expect("a folder")).expect("a folder");
        let info = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
            <key>CFBundleIdentifier</key><string>local.vibe.test</string>
            <key>CFBundleExecutable</key><string>Vibe</string>
            <key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"#
        );
        std::fs::write(bundle.join("Contents/Info.plist"), info).expect("writes");
        let script = format!("#!/bin/sh\necho vibe-desktop {version}\n");
        std::fs::write(&program, script).expect("writes");
        set_permissions(&program, Permissions::from_mode(0o755)).expect("allowed");
        must(
            Command::new("codesign")
                .args(["--force", "--sign", "-"])
                .arg(bundle),
        );
    }

    pub fn packed(folder: &Folder, version: &str) -> Vec<u8> {
        let (bundle, file) = (folder.0.join("made/Vibe.app"), folder.0.join("made.zip"));
        let _ = std::fs::remove_dir_all(&bundle);
        app(&bundle, version);
        must(
            Command::new("ditto")
                .args(["-c", "-k", "--keepParent"])
                .args([&bundle, &file]),
        );
        std::fs::read(file).expect("is there")
    }
}
