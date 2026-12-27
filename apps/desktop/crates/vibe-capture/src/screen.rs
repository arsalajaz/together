//! What to share: a window or a whole display, with or without its sound.

use crate::{CaptureEnd, CaptureError, VideoFrame};
use std::pin::Pin;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceKind {
    Window,
    Display,
}

/// Which sound belongs to a source. Vibe's own sound, and with it the other people's voices, is
/// never part of it, and neither is the microphone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundScope {
    /// Everything the app with this window plays, from its other windows too.
    App,
    /// Everything this computer plays, except Vibe.
    EverythingElse,
    /// It cannot be separated from Vibe's own sound here, so only the picture can be shared.
    Unavailable,
}

impl SourceKind {
    pub fn sound(self) -> SoundScope {
        #[cfg(target_os = "macos")]
        let supported = true;
        #[cfg(target_os = "windows")]
        let supported = crate::windows::can_isolate_sound();
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let supported = false;
        match self {
            _ if !supported => SoundScope::Unavailable,
            Self::Window => SoundScope::App,
            Self::Display => SoundScope::EverythingElse,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenOptions {
    pub sound: bool,
    /// Frames are scaled down to fit into this, and never up.
    pub max_size: (u32, u32),
    pub fps: u32,
}

/// A window or display that is being captured. Dropping it ends the capture.
pub trait Screen: Send {
    /// Delivers pictures of another size and speed from now on, without an interruption. When
    /// that fails, it goes on as before.
    fn reshape(&mut self, max_size: (u32, u32), fps: u32) -> Reshaping;
}

pub type Reshaping = Pin<Box<dyn Future<Output = Result<(), CaptureError>> + Send>>;

/// 48 kHz stereo, interleaved.
pub type SoundHandler = Box<dyn Fn(&[i16]) + Send + Sync>;

/// Where the results go. Called on threads of the system; must not block.
pub struct ScreenHandlers {
    pub picture: Box<dyn Fn(VideoFrame) + Send + Sync>,
    pub sound: SoundHandler,
    /// It ended by itself. Not called after the capture was dropped.
    pub ended: Box<dyn Fn(CaptureEnd) + Send + Sync>,
}

/// The largest size with the source's shape that fits, with even sides, as encoders need them.
#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
pub(crate) fn fit(source: (f64, f64), max: (u32, u32)) -> (u32, u32) {
    let scale = (f64::from(max.0) / source.0)
        .min(f64::from(max.1) / source.1)
        .min(1.0);
    let even = |side: f64| (((side * scale / 2.0).round() as u32) * 2).max(2);
    (even(source.0), even(source.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_keep_their_shape_and_are_never_enlarged() {
        let max = (1920, 1080);
        assert_eq!(fit((3420.0, 2214.0), max), (1668, 1080));
        assert_eq!(fit((800.0, 600.0), max), (800, 600));
        assert_eq!(fit((801.0, 599.0), max), (802, 600));
        assert_eq!(fit((1000.0, 3000.0), max), (360, 1080));
        assert_eq!(fit((3000.0, 1.0), max), (1920, 2));
    }
}
