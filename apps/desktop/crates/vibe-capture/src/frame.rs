//! One captured picture. Cheap to clone and to send to another thread.

use std::sync::Arc;
use std::time::Instant;
use vibe_render::{Colour, Frame, Picture, Plane, Planes, Rotation};

/// Planes in ordinary memory, for sources that do not hand out buffers of the system.
#[derive(Debug, Clone, Default)]
pub struct I420 {
    pub width: u32,
    pub height: u32,
    pub y: Vec<u8>,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
    pub colour: Colour,
}

impl I420 {
    pub fn new(width: u32, height: u32) -> Self {
        let chroma = (width.div_ceil(2) * height.div_ceil(2)) as usize;
        Self {
            width,
            height,
            y: vec![16; (width * height) as usize],
            u: vec![128; chroma],
            v: vec![128; chroma],
            colour: Colour::default(),
        }
    }
}

#[derive(Debug, Clone)]
enum Image {
    #[cfg(target_os = "macos")]
    Buffer(vibe_render::PixelBuffer),
    Planes(Arc<I420>),
}

#[derive(Debug, Clone)]
pub struct VideoFrame {
    image: Image,
    pub captured_at: Instant,
}

impl VideoFrame {
    pub fn from_planes(planes: Arc<I420>, captured_at: Instant) -> Self {
        Self {
            image: Image::Planes(planes),
            captured_at,
        }
    }

    #[cfg(target_os = "macos")]
    pub fn from_buffer(buffer: vibe_render::PixelBuffer, captured_at: Instant) -> Self {
        Self {
            image: Image::Buffer(buffer),
            captured_at,
        }
    }

    pub fn planes(&self) -> Option<&Arc<I420>> {
        match &self.image {
            #[cfg(target_os = "macos")]
            Image::Buffer(_) => None,
            Image::Planes(planes) => Some(planes),
        }
    }
}

impl Frame for VideoFrame {
    fn with_picture(&self, read: &mut dyn FnMut(Picture<'_>)) {
        match &self.image {
            #[cfg(target_os = "macos")]
            Image::Buffer(buffer) => buffer.with_picture(read),
            Image::Planes(planes) => {
                let half = planes.width.div_ceil(2);
                read(Picture {
                    width: planes.width,
                    height: planes.height,
                    planes: Planes::I420 {
                        y: Plane {
                            data: &planes.y,
                            stride: planes.width,
                        },
                        u: Plane {
                            data: &planes.u,
                            stride: half,
                        },
                        v: Plane {
                            data: &planes.v,
                            stride: half,
                        },
                    },
                    colour: planes.colour,
                    rotation: Rotation::None,
                });
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn pixel_buffer(&self) -> Option<vibe_render::PixelBuffer> {
        match &self.image {
            Image::Buffer(buffer) => Some(buffer.clone()),
            Image::Planes(_) => None,
        }
    }
}
