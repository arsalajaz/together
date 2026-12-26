//! How a finished picture reaches the interface. The only part that differs per platform.

mod copy;
#[cfg(target_os = "macos")]
pub mod macos;

use crate::RenderError;
use crate::gpu::Gpu;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputKind {
    /// Shared with the interface on the GPU. macOS only: GPUI 0.3 has no such API on Windows.
    #[cfg(target_os = "macos")]
    Shared,
    /// Read back into memory, and uploaded again by the interface.
    Copied,
}

impl OutputKind {
    /// The best this platform offers.
    pub fn native() -> Self {
        #[cfg(target_os = "macos")]
        return Self::Shared;
        #[cfg(not(target_os = "macos"))]
        return Self::Copied;
    }
}

/// BGRA, tightly packed.
#[derive(Debug, Clone)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[derive(Debug, Clone)]
pub enum Output {
    #[cfg(target_os = "macos")]
    Shared(macos::PixelBuffer),
    Copied(Pixels),
}

pub(crate) enum Outputs {
    #[cfg(target_os = "macos")]
    Shared(macos::SurfaceOutput),
    Copied(copy::CopyOutput),
}

impl Outputs {
    pub fn new(kind: OutputKind) -> Self {
        match kind {
            #[cfg(target_os = "macos")]
            OutputKind::Shared => Self::Shared(Default::default()),
            OutputKind::Copied => Self::Copied(Default::default()),
        }
    }

    pub fn draw(
        &mut self,
        gpu: &Gpu,
        size: (u32, u32),
        inputs: &wgpu::BindGroup,
    ) -> Result<Output, RenderError> {
        match self {
            #[cfg(target_os = "macos")]
            Self::Shared(output) => output.draw(gpu, size, inputs).map(Output::Shared),
            Self::Copied(output) => output.draw(gpu, size, inputs).map(Output::Copied),
        }
    }
}
