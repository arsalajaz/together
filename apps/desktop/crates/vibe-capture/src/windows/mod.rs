//! Windows Graphics Capture, WASAPI and Media Foundation.
//!
//! Type-checked on macOS, and not yet run on a Windows computer: see docs/DESKTOP.md.

pub mod camera;
pub mod screen;
mod sound;

pub use sound::{Speaker, can_isolate_sound, default_speakers};

use crate::CaptureError;
use windows::Win32::Foundation::{E_ACCESSDENIED, RPC_E_CHANGED_MODE};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

/// Lets an object of the system move to another thread.
struct Portable<T>(T);

// SAFETY: only used for handles, and for objects that are free of threads: Direct3D devices and
// contexts behind a mutex, and capture sessions of a free-threaded frame pool.
unsafe impl<T> Send for Portable<T> {}

/// COM for the current thread, for as long as this lives.
struct Com(bool);

impl Com {
    fn new() -> Self {
        // SAFETY: balanced by `drop`, on the same thread, as this is not `Send`.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(result != RPC_E_CHANGED_MODE && result.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: belongs to the successful call in `new`.
            unsafe { CoUninitialize() };
        }
    }
}

fn explain(error: windows::core::Error) -> CaptureError {
    match error.code() {
        E_ACCESSDENIED => CaptureError::Denied,
        code => CaptureError::System(format!("{code}")),
    }
}
