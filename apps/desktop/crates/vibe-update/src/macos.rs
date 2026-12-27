//! On a Mac, the app is a folder. The new one is made ready elsewhere, and in the end the two
//! trade places in a single step, so there is never a moment without a complete app.

use super::Obstacle;
use crate::UpdateError;
use crate::folder::Folder;
use crate::release::System;
use objc2_foundation::NSProcessInfo;
use semver::Version;
use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// In every package, whatever people call the app on their computer.
const BUNDLE: &str = "Vibe.app";
const PROGRAM: &str = "Contents/MacOS/Vibe";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    bundle: PathBuf,
}

impl Place {
    pub fn of_this_app() -> Result<Self, Obstacle> {
        let program = std::env::current_exe().and_then(|program| program.canonicalize());
        Self::around(&program.map_err(|_| Obstacle::Misplaced)?)
    }

    /// The app that this program is in.
    pub fn around(program: &Path) -> Result<Self, Obstacle> {
        let bundle = program
            .ancestors()
            .nth(3)
            .filter(|bundle| bundle.extension().is_some_and(|kind| kind == "app"))
            .ok_or(Obstacle::Misplaced)?;
        // Where macOS runs an app from that was downloaded and never moved: a copy that cannot
        // be changed, in a folder with a name made up for this one time.
        if bundle.iter().any(|part| part == "AppTranslocation") {
            return Err(Obstacle::Misplaced);
        }
        let folder = bundle.parent().ok_or(Obstacle::Misplaced)?;
        for changed in [bundle, folder] {
            may_change(changed).map_err(|error| match error.raw_os_error() {
                // The disk image.
                Some(libc::EROFS) => Obstacle::Misplaced,
                _ => Obstacle::NotAllowed,
            })?;
        }
        Ok(Self {
            bundle: bundle.to_owned(),
        })
    }

    /// Things can only trade places on the same volume.
    pub(crate) fn within_reach_of(self, folder: &Path) -> Result<Self, Obstacle> {
        let volume = |path: &Path| path.metadata().ok().map(|found| found.dev());
        // It may not exist yet.
        let there = folder.ancestors().find_map(volume);
        if there.is_some() && there == volume(&self.bundle) {
            Ok(self)
        } else {
            Err(Obstacle::NotAllowed)
        }
    }

    /// Unpacks the new app and starts it once, to see that this computer can.
    pub(crate) fn stage(
        &self,
        file: &Path,
        folder: &Folder,
        version: &Version,
    ) -> Result<PathBuf, UpdateError> {
        let new = folder.new_things()?;
        // The system's own tool, which also packed it. It keeps all that the signature covers.
        ask(Command::new("/usr/bin/ditto")
            .args(["-x", "-k"])
            .args([file, &new]))?;
        let bundle = new.join(BUNDLE);
        ask(Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict"])
            .arg(&bundle))?;
        let answer = ask(Command::new(bundle.join(PROGRAM)).arg("--version"))?;
        if answer.split_whitespace().last() != Some(&version.to_string()) {
            return Err(UpdateError::Unusable("it is another version".into()));
        }
        Ok(bundle)
    }

    pub(crate) fn install(&self, new: &Path, restart: bool) -> io::Result<()> {
        let traded = trade(new, &self.bundle);
        // Also if that failed: whoever asked for a restart gets the old app back.
        if restart {
            open_after_this(&self.bundle)?;
        }
        traded
    }
}

fn may_change(path: &Path) -> io::Result<()> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: a text that ends with a zero, and lives until the call is over.
    match unsafe { libc::access(path.as_ptr(), libc::W_OK) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

fn trade(one: &Path, other: &Path) -> io::Result<()> {
    let one = CString::new(one.as_os_str().as_bytes())?;
    let other = CString::new(other.as_os_str().as_bytes())?;
    // SAFETY: two texts that end with a zero, and live until the call is over.
    match unsafe { libc::renamex_np(one.as_ptr(), other.as_ptr(), libc::RENAME_SWAP) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

/// Opens the app as soon as this one has ended.
fn open_after_this(bundle: &Path) -> io::Result<()> {
    // `-n`: for a moment, macOS still counts the one that has just ended.
    const WAIT: &str =
        r#"while kill -0 "$0" 2>/dev/null; do sleep 0.1; done; exec /usr/bin/open -n "$1""#;
    Command::new("/bin/sh")
        .args(["-c", WAIT, &std::process::id().to_string()])
        .arg(bundle)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Not ended together with this one.
        .process_group(0)
        .spawn()
        .map(drop)
}

/// Runs a program to its end, and returns what it said.
fn ask(command: &mut Command) -> Result<String, UpdateError> {
    let output = command.stdin(Stdio::null()).output()?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let program = Path::new(command.get_program()).file_name();
    let program = program.unwrap_or_default().to_string_lossy();
    Err(UpdateError::Unusable(format!(
        "{program}: {}",
        output.status
    )))
}

pub(crate) fn system() -> System {
    let version = NSProcessInfo::processInfo().operatingSystemVersion();
    [
        version.majorVersion,
        version.minorVersion,
        version.patchVersion,
    ]
    .map(|part| u32::try_from(part).unwrap_or(0))
}

/// macOS may empty it when it runs out of space, but not while the app runs.
pub(crate) fn waiting_room() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|home| !home.is_empty())?;
    Some(Path::new(&home).join("Library/Caches/Vibe/updates"))
}
