//! Where a new version waits until the app is closed.

use crate::UpdateError;
use semver::Version;
use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

const LOCK: &str = "lock";
/// Which version was tried how often, like "0.2.0 1".
const TRIED: &str = "tried";
/// What is unpacked. After an update on a Mac, the old version.
const NEW: &str = "new";

/// Only one Vibe at a time has it, although several can run.
#[derive(Debug)]
pub(crate) struct Folder {
    path: PathBuf,
    _lock: File,
}

impl Folder {
    /// Also removes what the last update left behind.
    pub fn open(path: &Path) -> Result<Self, UpdateError> {
        std::fs::create_dir_all(path)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.join(LOCK))?;
        lock.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => UpdateError::Busy,
            TryLockError::Error(error) => error.into(),
        })?;
        gone(std::fs::remove_dir_all(path.join(NEW)))?;
        Ok(Self {
            path: path.to_owned(),
            _lock: lock,
        })
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    /// While `name` is on its way. What is there of it stays when that is interrupted.
    pub fn part(&self, name: &str) -> PathBuf {
        self.path.join(format!("{name}.part"))
    }

    /// Removes the files of other versions.
    pub fn keep_only(&self, name: &str) {
        let part = format!("{name}.part");
        for entry in std::fs::read_dir(&self.path)
            .into_iter()
            .flatten()
            .flatten()
        {
            let other = entry.file_name();
            if ![name, &part, LOCK, TRIED].iter().any(|kept| other == *kept) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    /// An empty folder to unpack into.
    #[cfg(target_os = "macos")]
    pub fn new_things(&self) -> io::Result<PathBuf> {
        let new = self.path.join(NEW);
        gone(std::fs::remove_dir_all(&new))?;
        std::fs::create_dir(&new)?;
        Ok(new)
    }

    pub fn count_try(&self, version: &Version) -> io::Result<()> {
        let tries = tries(&self.path, version) + 1;
        std::fs::write(self.path.join(TRIED), format!("{version} {tries}"))
    }
}

/// How often this version should have been installed already.
pub(crate) fn tries(folder: &Path, version: &Version) -> u32 {
    let tried = std::fs::read_to_string(folder.join(TRIED)).unwrap_or_default();
    match tried.split_once(' ') {
        Some((tried, times)) if tried == version.to_string() => times.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

fn gone(removed: io::Result<()>) -> io::Result<()> {
    match removed {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}
