//! The portable path: one copy from the GPU to memory here, and one back in the interface.

use super::Pixels;
use crate::RenderError;
use crate::convert::{encode, extent};
use crate::gpu::Gpu;

#[derive(Default)]
pub(crate) struct CopyOutput {
    target: Option<Target>,
}

struct Target {
    size: (u32, u32),
    texture: wgpu::Texture,
    buffer: wgpu::Buffer,
    /// Rows in the buffer start at multiples of 256 bytes.
    stride: u32,
}

impl CopyOutput {
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        size: (u32, u32),
        inputs: &wgpu::BindGroup,
    ) -> Result<Pixels, RenderError> {
        let target = match &mut self.target {
            Some(target) if target.size == size => target,
            slot => slot.insert(Target::new(gpu, size)),
        };
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encode(&mut encoder, &target.texture, &gpu.rgb, inputs);
        encoder.copy_texture_to_buffer(
            target.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &target.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(target.stride),
                    rows_per_image: None,
                },
            },
            extent(size.0, size.1),
        );
        gpu.queue.submit([encoder.finish()]);
        let slice = target.buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        let polled = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        if polled.is_err() || gpu.is_lost() || !matches!(rx.try_recv(), Ok(Ok(()))) {
            return Err(RenderError::DeviceLost);
        }
        let row = size.0 as usize * 4;
        let mut bgra = Vec::with_capacity(row * size.1 as usize);
        {
            let mapped = slice
                .get_mapped_range()
                .map_err(|_| RenderError::DeviceLost)?;
            for line in mapped.chunks(target.stride as usize).take(size.1 as usize) {
                bgra.extend_from_slice(&line[..row]);
            }
        }
        target.buffer.unmap();
        Ok(Pixels {
            width: size.0,
            height: size.1,
            bgra,
        })
    }
}

impl Target {
    fn new(gpu: &Gpu, size: (u32, u32)) -> Self {
        let stride = (size.0 * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        Self {
            size,
            texture: gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("video output"),
                size: extent(size.0, size.1),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Bgra8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
                texture_binding_view_dimension: None,
            }),
            buffer: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("video readback"),
                size: u64::from(stride) * u64::from(size.1),
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            stride,
        }
    }
}
