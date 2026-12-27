//! Photos: still pictures of a camera, several of them merged into one with less noise, and
//! JPEG. Knows nothing about calls or about the interface.

mod burst;
mod still;

pub use burst::{Merged, Options, merge};
pub use still::Still;

/// The largest photo that anybody may send, in bytes and in pixels of a side.
pub const MAX_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_SIDE: u32 = 8192;

#[derive(Debug, thiserror::Error)]
pub enum PhotoError {
    #[error("there are no frames to merge")]
    NoFrames,
    #[error("the frames differ in size")]
    DifferentSizes,
    #[error("the photo could not be written as a JPEG")]
    Encoding,
    #[error("the photo is not a JPEG, or a damaged one")]
    Decoding,
}
