//! Cameras.

use crate::{CaptureEnd, VideoFrame};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraInfo {
    /// Stays the same when the camera is plugged in again.
    pub id: String,
    /// As the system names it, for people.
    pub name: String,
}

/// Where the results go. Called on threads of the system; must not block.
pub struct CameraHandlers {
    pub picture: Box<dyn Fn(VideoFrame) + Send + Sync>,
    /// It ended by itself. Not called after the camera was dropped.
    pub ended: Box<dyn Fn(CaptureEnd) + Send + Sync>,
}
