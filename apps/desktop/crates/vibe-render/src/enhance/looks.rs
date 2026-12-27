//! How a photo that was taken in a call can look. The person who took it has all of them.
//!
//! *Enhanced* is what the camera app of a phone would make of it: less noise, a little sharper,
//! brighter if it is dim, with more contrast and livelier colours. Skin of every tone keeps the
//! brightness and the colour that the camera saw. *Smooth* is the same with softer skin, which
//! still has some of its texture.

use super::clean::{Cleaner, Cleaning, Levels};
use super::{EIGHT_BITS, EXACT, buffer, inputs, pass, shader, texture};
use crate::RenderError;
use crate::convert::{encode, extent};
use crate::gpu::Device;
use wgpu::{BufferUsages, TextureUsages};

/// More pixels than any camera of a call has.
const LARGEST: u32 = 4096 * 3072;

/// Pixels of the same size as the photo: red, green, blue and alpha.
#[derive(Debug, Clone)]
pub struct Looks {
    pub enhanced: Vec<u8>,
    pub smooth: Vec<u8>,
}

/// Makes all looks of a photo, which takes a moment. Fails without a real graphics card: the
/// photo itself is still there then. Its device is its own, so no video waits for it.
pub fn apply_looks(size: (u32, u32), rgba: &[u8]) -> Result<Looks, RenderError> {
    let Device {
        device,
        queue,
        info,
        lost,
    } = Device::open()?;
    if info.device_type == wgpu::DeviceType::Cpu {
        return Err(RenderError::NoDevice("only a pretended one".into()));
    }
    let (width, height) = size;
    let limit = device.limits().max_texture_dimension_2d;
    let is_fine = width.min(height) > 0
        && width.max(height) <= limit
        && width.saturating_mul(height) <= LARGEST
        && rgba.len() == width as usize * height as usize * 4;
    if !is_fine {
        return Err(RenderError::BadFrame);
    }

    let look = shader(
        &device,
        concat!(
            include_str!("common.wgsl"),
            include_str!("tone.wgsl"),
            include_str!("look.wgsl")
        ),
    );
    let smooth_skin = pass(&device, &look, "smoothSkin", [EXACT], &[]);
    let finish = |smooth| {
        pass(
            &device,
            &look,
            "finish",
            [EIGHT_BITS],
            &[("SMOOTH", smooth)],
        )
    };

    let cleaner = Cleaner::new(&device);
    let levels = Levels::new(&device, &cleaner);
    let mut cleaning = Cleaning::new(&device, &queue, &cleaner, &levels, size);
    queue.write_texture(
        cleaning.source.as_image_copy(),
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: None,
        },
        extent(width, height),
    );
    let usage = TextureUsages::RENDER_ATTACHMENT;
    let smoothed = texture(&device, size, EXACT, usage | TextureUsages::TEXTURE_BINDING);
    let output = texture(&device, size, EIGHT_BITS, usage | TextureUsages::COPY_SRC);
    let view = |texture: &wgpu::Texture| texture.create_view(&Default::default());

    let mut encoder = device.create_command_encoder(&Default::default());
    cleaning.run(&mut encoder, &cleaner, &levels);
    let cleaned = view(cleaning.result());
    let of_cleaned = [(0, wgpu::BindingResource::TextureView(&cleaned))];
    let of_cleaned = inputs(&device, smooth_skin.get_bind_group_layout(0), &of_cleaned);
    encode(&mut encoder, &smoothed, &smooth_skin, &of_cleaned);
    queue.submit([encoder.finish()]);

    let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let source = view(&cleaning.source);
    let finish_from = |picture: &wgpu::TextureView, pipeline: &wgpu::RenderPipeline| {
        let inputs = inputs(
            &device,
            pipeline.get_bind_group_layout(0),
            &[
                (0, wgpu::BindingResource::TextureView(picture)),
                (1, levels.now.as_entire_binding()),
                (2, wgpu::BindingResource::TextureView(&source)),
            ],
        );
        let bytes = u64::from(row) * u64::from(height);
        let copy = buffer(
            &device,
            bytes,
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        );
        let mut encoder = device.create_command_encoder(&Default::default());
        encode(&mut encoder, &output, pipeline, &inputs);
        encoder.copy_texture_to_buffer(
            output.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &copy,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            extent(width, height),
        );
        queue.submit([encoder.finish()]);
        let slice = copy.slice(..);
        let (mapped, is_mapped) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = mapped.send(result.is_ok());
        });
        let waited = device.poll(wgpu::PollType::wait_indefinitely());
        if waited.is_err() || lost.is_lost() || is_mapped.try_recv() != Ok(true) {
            return Err(RenderError::DeviceLost);
        }
        let rows = slice.get_mapped_range();
        let rows = rows.map_err(|_| RenderError::DeviceLost)?;
        let mut pixels = Vec::with_capacity(rgba.len());
        for line in rows.chunks(row as usize) {
            pixels.extend_from_slice(&line[..width as usize * 4]);
        }
        Ok(pixels)
    };
    Ok(Looks {
        enhanced: finish_from(&cleaned, &finish(0.0))?,
        smooth: finish_from(&view(&smoothed), &finish(1.0))?,
    })
}
