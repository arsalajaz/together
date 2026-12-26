//! macOS: wgpu draws straight into the planes of a `CVPixelBuffer`, and GPUI samples the same
//! memory. No copies.
//!
//! GPUI's surface takes one format only: NV12, full range, which it reads as BT.601.

use crate::RenderError;
use crate::convert::{encode, extent};
use crate::frame::{Colour, Matrix, Picture, Plane, Planes, Rotation};
use crate::gpu::Gpu;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_core_foundation::{
    CFDictionary, CFMutableDictionary, CFNumber, CFRetained, CFString, CFType, kCFBooleanTrue,
};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane,
    CVPixelBufferGetHeight, CVPixelBufferGetHeightOfPlane, CVPixelBufferGetIOSurface,
    CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress,
    CVPixelBufferLockFlags, CVPixelBufferPool, CVPixelBufferUnlockBaseAddress,
    kCVImageBufferYCbCrMatrix_ITU_R_601_4, kCVImageBufferYCbCrMatrixKey, kCVPixelBufferHeightKey,
    kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferMetalCompatibilityKey,
    kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferPoolAllocationThresholdKey,
    kCVPixelBufferWidthKey, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
    kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, kCVReturnSuccess,
    kCVReturnWouldExceedAllocationThreshold,
};
use objc2_io_surface::IOSurfaceRef;
use objc2_metal::{
    MTLDevice, MTLPixelFormat, MTLStorageMode, MTLTexture, MTLTextureDescriptor, MTLTextureType,
    MTLTextureUsage,
};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ptr::NonNull;

/// Buffers per video: one on screen, one the interface hands to the display, two that wait, and
/// one being drawn. More would only add memory.
const MAX_BUFFERS: i32 = 5;

/// A reference to a video buffer owned by the system.
#[derive(Debug, Clone)]
pub struct PixelBuffer(CFRetained<CVPixelBuffer>);

// SAFETY: CoreVideo buffers are reference counted atomically and may be used from any thread.
// Their contents are only written by the GPU, before the buffer is handed out.
unsafe impl Send for PixelBuffer {}
// SAFETY: as above; nothing here changes a buffer through a shared reference.
unsafe impl Sync for PixelBuffer {}

impl PixelBuffer {
    pub fn new(buffer: CFRetained<CVPixelBuffer>) -> Self {
        Self(buffer)
    }

    /// Adds a reference to a buffer that somebody else owns.
    ///
    /// # Safety
    /// `buffer` must be null or point to a live `CVPixelBuffer`.
    pub unsafe fn retain(buffer: *mut std::ffi::c_void) -> Option<Self> {
        let buffer = NonNull::new(buffer.cast::<CVPixelBuffer>())?;
        // SAFETY: the caller promises that the pointer is a live CVPixelBuffer.
        Some(Self(unsafe { CFRetained::retain(buffer) }))
    }

    pub fn get(&self) -> &CFRetained<CVPixelBuffer> {
        &self.0
    }

    pub fn as_ptr(&self) -> *mut std::ffi::c_void {
        CFRetained::as_ptr(&self.0).as_ptr().cast()
    }

    /// Gives up this reference as a pointer. Whoever takes it must release it.
    pub fn into_raw(self) -> *mut std::ffi::c_void {
        CFRetained::into_raw(self.0).as_ptr().cast()
    }

    pub fn size(&self) -> (u32, u32) {
        (
            CVPixelBufferGetWidth(&self.0) as u32,
            CVPixelBufferGetHeight(&self.0) as u32,
        )
    }

    /// Lends the planes in ordinary memory. Nothing is lent when the buffer has another format
    /// than 4:2:0 in two planes.
    pub fn with_picture(&self, read: &mut dyn FnMut(Picture<'_>)) {
        let Some(full_range) = self.full_range() else {
            return;
        };
        let read_only = CVPixelBufferLockFlags::ReadOnly;
        // SAFETY: the buffer is live, and unlocked below with the same flags.
        if unsafe { CVPixelBufferLockBaseAddress(&self.0, read_only) } != kCVReturnSuccess {
            return;
        }
        let (width, height) = self.size();
        let plane = |index: usize| {
            let stride = CVPixelBufferGetBytesPerRowOfPlane(&self.0, index);
            let rows = CVPixelBufferGetHeightOfPlane(&self.0, index);
            let start = CVPixelBufferGetBaseAddressOfPlane(&self.0, index).cast::<u8>();
            if start.is_null() {
                return None;
            }
            // SAFETY: CoreVideo keeps `rows` rows of `stride` bytes there while it is locked.
            let data = unsafe { std::slice::from_raw_parts(start, stride * rows) };
            Some(Plane {
                data,
                stride: stride as u32,
            })
        };
        if let (Some(y), Some(uv)) = (plane(0), plane(1)) {
            read(Picture {
                width,
                height,
                planes: Planes::Nv12 { y, uv },
                colour: Colour {
                    matrix: matrix_of(self),
                    full_range,
                },
                rotation: Rotation::None,
            });
        }
        // SAFETY: locked above; the slices are not used any more.
        unsafe { CVPixelBufferUnlockBaseAddress(&self.0, read_only) };
    }

    /// Whether brightness runs from 0 to 255. `None` for formats that are not handled here.
    fn full_range(&self) -> Option<bool> {
        match CVPixelBufferGetPixelFormatType(&self.0) {
            f if f == kCVPixelFormatType_420YpCbCr8BiPlanarFullRange => Some(true),
            f if f == kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange => Some(false),
            _ => None,
        }
    }

    fn surface(&self) -> Option<CFRetained<IOSurfaceRef>> {
        CVPixelBufferGetIOSurface(Some(&self.0))
    }
}

pub(crate) struct Input {
    pub planes: Vec<wgpu::Texture>,
    pub size: (u32, u32),
    pub colour: Colour,
}

/// Makes a system buffer readable by the shader without copying it. `None` when it has another
/// format or no shareable memory; the frame is then read through ordinary memory.
pub(crate) fn wrap_input(gpu: &Gpu, buffer: &PixelBuffer) -> Option<Input> {
    let full_range = buffer.full_range()?;
    let surface = buffer.surface()?;
    let size = buffer.size();
    let planes = planes_of(gpu, &surface, size, wgpu::TextureUsages::TEXTURE_BINDING)?;
    let colour = Colour {
        matrix: matrix_of(buffer),
        full_range,
    };
    Some(Input {
        planes: planes.into(),
        size,
        colour,
    })
}

/// The matrix the buffer is tagged with.
fn matrix_of(buffer: &PixelBuffer) -> Matrix {
    // SAFETY: the keys and values are constants of CoreVideo, and the mode pointer may be null.
    let (tag, bt601) = unsafe {
        (
            buffer
                .0
                .attachment(kCVImageBufferYCbCrMatrixKey, std::ptr::null_mut()),
            kCVImageBufferYCbCrMatrix_ITU_R_601_4,
        )
    };
    match tag.as_ref().and_then(|tag| tag.downcast_ref::<CFString>()) {
        Some(tag) if tag == bt601 => Matrix::Bt601,
        // As browsers assume: a film that gets smaller on a slow line must keep its colours.
        _ => Matrix::Bt709,
    }
}

/// The luma and chroma planes of a surface as wgpu textures over the same memory.
fn planes_of(
    gpu: &Gpu,
    surface: &IOSurfaceRef,
    (width, height): (u32, u32),
    usage: wgpu::TextureUsages,
) -> Option<[wgpu::Texture; 2]> {
    // SAFETY: the device is only used to create textures, and not destroyed.
    let hal = unsafe { gpu.device.as_hal::<wgpu::hal::api::Metal>() }?;
    let device: &Retained<ProtocolObject<dyn MTLDevice>> = hal.raw_device();
    let metal_usage = if usage.contains(wgpu::TextureUsages::RENDER_ATTACHMENT) {
        MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead
    } else {
        MTLTextureUsage::ShaderRead
    };
    let storage = if device.hasUnifiedMemory() {
        MTLStorageMode::Shared
    } else {
        MTLStorageMode::Managed
    };
    let plane = |index: usize, width: u32, height: u32| -> Option<wgpu::Texture> {
        let (metal, format) = if index == 0 {
            (MTLPixelFormat::R8Unorm, wgpu::TextureFormat::R8Unorm)
        } else {
            (MTLPixelFormat::RG8Unorm, wgpu::TextureFormat::Rg8Unorm)
        };
        // SAFETY: the sizes are those of the surface's planes, and there are no mipmaps.
        let descriptor = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                metal,
                width as usize,
                height as usize,
                false,
            )
        };
        descriptor.setUsage(metal_usage);
        descriptor.setStorageMode(storage);
        let raw: Retained<ProtocolObject<dyn MTLTexture>> =
            device.newTextureWithDescriptor_iosurface_plane(&descriptor, surface, index)?;
        // SAFETY: `raw` was created on this device with exactly this format, size and usage.
        // The Metal texture retains the surface, so the memory outlives the wgpu texture. The
        // contents count as initialised: inputs are filled, outputs are cleared when drawn.
        unsafe {
            let texture = wgpu::hal::metal::Device::texture_from_raw(
                raw,
                format,
                MTLTextureType::Type2D,
                1,
                1,
                wgpu::hal::CopyExtent {
                    width,
                    height,
                    depth: 1,
                },
                None,
            );
            Some(gpu.device.create_texture_from_hal::<wgpu::hal::api::Metal>(
                texture,
                &wgpu::TextureDescriptor {
                    label: Some("video surface"),
                    size: extent(width, height),
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                },
                wgpu::TextureUses::UNINITIALIZED,
                true,
            ))
        }
    };
    Some([
        plane(0, width, height)?,
        plane(1, width.div_ceil(2), height.div_ceil(2))?,
    ])
}

#[derive(Default)]
pub(crate) struct SurfaceOutput {
    pool: Option<Pool>,
}

struct Pool {
    size: (u32, u32),
    buffers: CFRetained<CVPixelBufferPool>,
    limit: CFRetained<CFDictionary>,
    /// The pool hands the same few surfaces out again and again: their textures are kept.
    textures: HashMap<u32, [wgpu::Texture; 2]>,
}

impl SurfaceOutput {
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        size: (u32, u32),
        inputs: &wgpu::BindGroup,
    ) -> Result<PixelBuffer, RenderError> {
        let pool = match &mut self.pool {
            Some(pool) if pool.size == size => pool,
            slot => slot.insert(Pool::new(size)?),
        };
        let buffer = pool.next()?;
        let surface = buffer.surface().ok_or(RenderError::Buffer("surface"))?;
        let id = surface.id();
        let [luma, chroma] = match pool.textures.entry(id) {
            Entry::Occupied(planes) => planes.into_mut(),
            Entry::Vacant(place) => {
                let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
                let planes = planes_of(gpu, &surface, size, usage);
                place.insert(planes.ok_or(RenderError::Buffer("texture"))?)
            }
        };
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encode(&mut encoder, luma, &gpu.luma, inputs);
        encode(&mut encoder, chroma, &gpu.chroma, inputs);
        // GPUI has a queue of its own, which does not wait for this one.
        gpu.finish(encoder)?;
        Ok(buffer)
    }
}

impl Pool {
    fn new(size: (u32, u32)) -> Result<Self, RenderError> {
        let number = |n: i32| CFNumber::new_i32(n);
        // SAFETY: all keys are CoreVideo constants that stay valid for the whole program.
        let (attributes, limit) = unsafe {
            let empty = CFDictionary::<CFString, CFType>::empty();
            let attributes = CFMutableDictionary::<CFString, CFType>::empty();
            let format = kCVPixelFormatType_420YpCbCr8BiPlanarFullRange as i32;
            attributes.set(kCVPixelBufferPixelFormatTypeKey, &number(format));
            attributes.set(kCVPixelBufferWidthKey, &number(size.0 as i32));
            attributes.set(kCVPixelBufferHeightKey, &number(size.1 as i32));
            attributes.set(kCVPixelBufferIOSurfacePropertiesKey, empty.as_ref());
            if let Some(yes) = kCFBooleanTrue {
                attributes.set(kCVPixelBufferMetalCompatibilityKey, yes);
            }
            let limit = CFMutableDictionary::<CFString, CFType>::empty();
            limit.set(
                kCVPixelBufferPoolAllocationThresholdKey,
                &number(MAX_BUFFERS),
            );
            (attributes, limit)
        };
        let mut pool = std::ptr::null_mut();
        // SAFETY: the attributes are a valid dictionary and the output pointer is writable.
        let status = unsafe {
            CVPixelBufferPool::create(
                None,
                None,
                Some(attributes.as_opaque()),
                NonNull::from(&mut pool),
            )
        };
        let pool = NonNull::new(pool)
            .filter(|_| status == kCVReturnSuccess)
            .ok_or(RenderError::Buffer("pool"))?;
        Ok(Self {
            size,
            // SAFETY: a successful create call hands its reference to us.
            buffers: unsafe { CFRetained::from_raw(pool) },
            // SAFETY: a mutable dictionary is a dictionary; it is not changed any more.
            limit: unsafe { CFRetained::cast_unchecked(limit) },
            textures: HashMap::new(),
        })
    }

    /// A buffer nobody uses any more: the pool takes one back when its last reference, the
    /// interface's included, is gone.
    fn next(&self) -> Result<PixelBuffer, RenderError> {
        let mut buffer = std::ptr::null_mut();
        // SAFETY: the pool and the dictionary are valid and the output pointer is writable.
        let status = unsafe {
            CVPixelBufferPool::create_pixel_buffer_with_aux_attributes(
                None,
                &self.buffers,
                Some(&self.limit),
                NonNull::from(&mut buffer),
            )
        };
        if status == kCVReturnWouldExceedAllocationThreshold {
            return Err(RenderError::Busy);
        }
        NonNull::new(buffer)
            .filter(|_| status == kCVReturnSuccess)
            // SAFETY: a successful create call hands its reference to us.
            .map(|buffer| PixelBuffer(unsafe { CFRetained::from_raw(buffer) }))
            .ok_or(RenderError::Buffer("buffer"))
    }
}
