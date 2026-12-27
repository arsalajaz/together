//! On Windows, the file of a new version is its installer (`packaging/windows.nsi`). It runs
//! without a window, waits until the app is gone, and needs no administrator.

use super::Obstacle;
use crate::UpdateError;
use crate::folder::Folder;
use crate::release::System;
use semver::Version;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows_version::OsVersion;

/// The installer puts it next to the app.
const UNINSTALLER: &str = "Uninstall.exe";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place(());

impl Place {
    pub fn of_this_app() -> Result<Self, Obstacle> {
        Self::around(&std::env::current_exe().map_err(|_| Obstacle::Misplaced)?)
    }

    /// The installation that this program belongs to. The installer finds it by itself.
    pub fn around(program: &Path) -> Result<Self, Obstacle> {
        let installed = program.with_file_name(UNINSTALLER).is_file();
        installed.then_some(Self(())).ok_or(Obstacle::Misplaced)
    }

    #[allow(clippy::unnecessary_wraps)] // On a Mac it matters.
    pub(crate) fn within_reach_of(self, _: &Path) -> Result<Self, Obstacle> {
        Ok(self)
    }

    #[allow(clippy::unnecessary_wraps)] // There is nothing to unpack.
    pub(crate) fn stage(
        &self,
        file: &Path,
        _: &Folder,
        _: &Version,
    ) -> Result<PathBuf, UpdateError> {
        Ok(file.to_owned())
    }

    pub(crate) fn install(&self, new: &Path, restart: bool) -> io::Result<()> {
        let mut installer = Command::new(new);
        installer.args(["/S", "/UPDATE"]);
        if restart {
            installer.arg("/RESTART");
        }
        installer.spawn().map(drop)
    }
}

pub(crate) fn system() -> System {
    let version = OsVersion::current();
    [version.major, version.minor, version.build]
}

pub(crate) fn waiting_room() -> Option<PathBuf> {
    let root = std::env::var_os("LOCALAPPDATA").filter(|root| !root.is_empty())?;
    Some(Path::new(&root).join("Vibe").join("updates"))
}
