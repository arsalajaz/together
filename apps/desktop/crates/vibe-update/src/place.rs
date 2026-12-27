//! Where the app is on this computer, and how another version takes its place.

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod here;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod here;

pub use here::Place;
pub(crate) use here::{system, waiting_room};

/// Why the app cannot replace itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Obstacle {
    /// It was never installed: it runs from the disk image, a download or a build.
    Misplaced,
    /// It belongs to somebody else on this computer.
    NotAllowed,
    /// It was tried several times, and this is still the old version.
    Failed,
}
