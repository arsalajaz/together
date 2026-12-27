//! ScreenCaptureKit and AVFoundation.

pub mod camera;
pub mod screen;
pub mod sound;

/// Lets an object of the system move to another thread.
#[derive(Clone)]
pub(crate) struct Portable<T>(pub T);

// SAFETY: only used for ScreenCaptureKit's and AVFoundation's objects named where it is used.
// They are documented to be used from any thread, or are only kept alive here.
unsafe impl<T> Send for Portable<T> {}
// SAFETY: as above.
unsafe impl<T> Sync for Portable<T> {}
