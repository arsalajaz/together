//! Video on the GPU: takes frames from any thread, converts and scales them with wgpu, and
//! hands the interface something it can draw.
//!
//! Frames never queue up. Each video has room for one frame that waits to be drawn, and a newer
//! frame replaces it. Nothing here knows about the interface framework or about audio.

mod convert;
mod frame;
mod gpu;
mod output;
mod stream;

pub use frame::{Colour, Fit, Layout, Matrix, Picture, Plane, Planes, Rotation, View};
#[cfg(target_os = "macos")]
pub use output::macos::PixelBuffer;
pub use output::{Output, OutputKind, Pixels};
pub use stream::{Frame, Renderer, StreamStats, Update, VideoStream};

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("no graphics device: {0}")]
    NoDevice(String),
    #[error("the frame is incomplete or in a format that cannot be shown")]
    BadFrame,
    #[error("the graphics device stopped working")]
    DeviceLost,
    /// Every buffer is still on screen: the frame is dropped.
    #[error("no free output buffer")]
    Busy,
    #[error("the system could not create a video buffer ({0})")]
    Buffer(&'static str),
}
