//! The list of a release: which version it is, and which file is for which computer.
//!
//! `scripts/release.mjs` writes it:
//!
//! ```json
//! { "signed": "{\"format\":1,\"version\":\"0.2.0\",\"files\":{…}}", "signature": "…" }
//! ```
//!
//! The list is a text inside of the file, so that what was signed is exactly what is read.

use crate::UpdateError;
use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use semver::Version;
use serde::Deserialize;
use std::collections::HashMap;

/// Of the list. Apps that are out there read only this one: a new kind of list needs a new name.
const FORMAT: u32 = 1;

/// The largest file that is ever fetched. The app has about 20 MB.
const LARGEST: u64 = 1024 * 1024 * 1024;

/// `scripts/release.mjs` uses the same names.
pub(crate) const THIS_COMPUTER: &str = match (
    cfg!(target_os = "macos"),
    cfg!(target_os = "windows"),
    cfg!(target_arch = "aarch64"),
) {
    (true, _, true) => "macos-arm64",
    (true, _, false) => "macos-x64",
    (_, true, true) => "windows-arm64",
    (_, true, false) => "windows-x64",
    _ => "none",
};

#[derive(Deserialize)]
struct Envelope {
    signed: String,
    signature: String,
}

#[derive(Deserialize)]
struct List {
    format: u32,
    version: String,
    files: HashMap<String, Listed>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    name: String,
    size: u64,
    sha256: String,
    minimum_system: String,
    installer: String,
}

/// A version of a system, like 14.0 or 10.0.19041.
pub(crate) type System = [u32; 3];

/// What the app replaces itself with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// Of a file next to the list. Never a path.
    pub(crate) name: String,
    pub(crate) size: u64,
    pub(crate) sha256: [u8; 32],
    pub(crate) minimum_system: System,
    /// What people open to install Vibe themselves. Also a file next to the list.
    pub(crate) installer: String,
}

#[derive(Debug, Clone)]
pub struct Release {
    pub version: Version,
    packages: HashMap<String, Package>,
}

impl Release {
    /// Reads the list, if `key` signed it.
    pub(crate) fn open(file: &[u8], key: &[u8]) -> Result<Self, UpdateError> {
        let envelope: Envelope =
            serde_json::from_slice(file).map_err(|_| UpdateError::Unreadable("not a list"))?;
        let signature = BASE64
            .decode(&envelope.signature)
            .map_err(|_| UpdateError::Untrusted)?;
        UnparsedPublicKey::new(&ED25519, key)
            .verify(envelope.signed.as_bytes(), &signature)
            .map_err(|_| UpdateError::Untrusted)?;
        let list: List = serde_json::from_str(&envelope.signed)
            .map_err(|_| UpdateError::Unreadable("something is missing"))?;
        if list.format != FORMAT {
            return Err(UpdateError::Unreadable("another format"));
        }
        let version =
            Version::parse(&list.version).map_err(|_| UpdateError::Unreadable("the version"))?;
        let packages = list
            .files
            .into_iter()
            .map(|(computer, listed)| Ok((computer, listed.checked()?)))
            .collect::<Result<_, UpdateError>>()?;
        Ok(Self { version, packages })
    }

    pub(crate) fn for_this_computer(&self) -> Option<&Package> {
        self.packages.get(THIS_COMPUTER)
    }
}

impl Listed {
    fn checked(self) -> Result<Package, UpdateError> {
        if !is_plain_name(&self.name) || !is_plain_name(&self.installer) {
            return Err(UpdateError::Unreadable("the name of a file"));
        }
        if !(1..=LARGEST).contains(&self.size) {
            return Err(UpdateError::Unreadable("the size of a file"));
        }
        Ok(Package {
            sha256: checksum(&self.sha256).ok_or(UpdateError::Unreadable("a checksum"))?,
            minimum_system: system(&self.minimum_system)
                .ok_or(UpdateError::Unreadable("the version of a system"))?,
            name: self.name,
            size: self.size,
            installer: self.installer,
        })
    }
}

/// Becomes part of a path and of an address, so nothing that has a meaning in either.
fn is_plain_name(name: &str) -> bool {
    (1..=100).contains(&name.len())
        && name.starts_with(|first: char| first.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-._".contains(&byte))
}

fn checksum(text: &str) -> Option<[u8; 32]> {
    let mut sum = [0; 32];
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    for (byte, place) in sum.iter_mut().zip((0..64).step_by(2)) {
        *byte = u8::from_str_radix(text.get(place..place + 2)?, 16).ok()?;
    }
    Some(sum)
}

/// "14.0" is [14, 0, 0].
fn system(text: &str) -> Option<System> {
    let mut version = [0; 3];
    let mut parts = text.split('.');
    for (place, part) in version.iter_mut().zip(&mut parts) {
        *place = part.parse().ok()?;
    }
    parts.next().is_none().then_some(version)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};
    use serde_json::{Value, json};

    pub fn key() -> (Ed25519KeyPair, Vec<u8>) {
        let pair = Ed25519KeyPair::generate().expect("a key");
        let public = pair.public_key().as_ref().to_vec();
        (pair, public)
    }

    fn sign(pair: &Ed25519KeyPair, list: &Value) -> Vec<u8> {
        let signed = list.to_string();
        let signature = BASE64.encode(pair.sign(signed.as_bytes()));
        json!({ "signed": signed, "signature": signature })
            .to_string()
            .into_bytes()
    }

    fn list() -> Value {
        json!({
            "format": 1,
            "version": "0.2.0",
            "files": {
                THIS_COMPUTER: {
                    "name": "Vibe-0.2.0.zip",
                    "size": 3,
                    "sha256": "ab".repeat(32),
                    "minimumSystem": "14.0",
                    "installer": "Vibe-0.2.0.dmg",
                },
            },
        })
    }

    #[test]
    fn a_list_that_was_signed_is_read() {
        let (pair, public) = key();
        let release = Release::open(&sign(&pair, &list()), &public).expect("opens");
        assert_eq!(release.version, Version::new(0, 2, 0));
        let package = release.for_this_computer().expect("for this computer");
        assert_eq!(package.sha256, [0xab; 32]);
        assert_eq!(package.minimum_system, [14, 0, 0]);
    }

    #[test]
    fn a_list_that_somebody_else_signed_or_changed_is_not() {
        let (pair, public) = key();
        let (stranger, _) = key();
        let refused =
            |file: &[u8]| matches!(Release::open(file, &public), Err(UpdateError::Untrusted));
        assert!(refused(&sign(&stranger, &list())));
        let mut file: Value = serde_json::from_slice(&sign(&pair, &list())).expect("parses");
        let newer = file["signed"].as_str().map(|s| s.replace("0.2.0", "9.9.9"));
        file["signed"] = json!(newer);
        assert!(refused(file.to_string().as_bytes()));
        for signature in ["", "AAAA", "not base64"] {
            file["signature"] = json!(signature);
            assert!(refused(file.to_string().as_bytes()), "{signature}");
        }
    }

    #[test]
    fn a_signed_list_still_has_to_make_sense() {
        let (pair, public) = key();
        for (place, value) in [
            ("/format", json!(2)),
            ("/version", json!("new")),
            (
                &format!("/files/{THIS_COMPUTER}/name"),
                json!("../Vibe.zip"),
            ),
            (&format!("/files/{THIS_COMPUTER}/name"), json!(".hidden")),
            (&format!("/files/{THIS_COMPUTER}/installer"), json!("a b")),
            (&format!("/files/{THIS_COMPUTER}/size"), json!(0)),
            (&format!("/files/{THIS_COMPUTER}/size"), json!(u64::MAX)),
            (&format!("/files/{THIS_COMPUTER}/sha256"), json!("ab")),
            (
                &format!("/files/{THIS_COMPUTER}/minimumSystem"),
                json!("14.0.0.1"),
            ),
        ] {
            let mut list = list();
            *list.pointer_mut(place).expect("is there") = value.clone();
            let opened = Release::open(&sign(&pair, &list), &public);
            assert!(
                matches!(opened, Err(UpdateError::Unreadable(_))),
                "{place} {value}"
            );
        }
    }
}
