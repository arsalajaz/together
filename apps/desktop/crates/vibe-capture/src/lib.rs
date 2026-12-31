//! Screens, windows, their sound, and cameras. Everything here belongs to the operating system;
//! nothing here knows about WebRTC or about the interface.

mod camera;
mod error;
mod frame;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(windows, test))]
mod pixels;
mod screen;
#[cfg(feature = "synthetic")]
pub mod synthetic;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "windows")]
pub use self::windows::{
    Speaker,
    camera::{CameraCapture, Device, cameras},
    default_speakers,
    screen::{ScreenCapture, ScreenPick, sources},
};
pub use camera::{CameraHandlers, CameraInfo};
pub use error::{Access, CaptureEnd, CaptureError};
pub use frame::{I420, VideoFrame};
#[cfg(target_os = "macos")]
pub use macos::{
    camera::{CameraCapture, Device, cameras},
    screen::{Picking, ScreenCapture, ScreenPick, pick},
    sound::recording_rate,
};
pub use screen::{Reshaping, Screen, ScreenHandlers, ScreenOptions, SoundScope, SourceKind};
