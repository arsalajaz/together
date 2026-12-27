//! A camera's picture without its noise.
//!
//! First it is measured: the noise from the flattest parts of the picture, and the brightness
//! from its middle. Both change slowly over time. Then every pixel becomes the average of
//! similar places around it, now and in the picture before. How strong that is follows the
//! noise, and small pictures get less, because every pixel of them holds more detail.

use super::{EIGHT_BITS, EXACT, buffer, inputs, pass, shader, texture};
use crate::convert::encode;
use wgpu::{BufferUsages, TextureUsages};

/// The noise that counts as such, by the spread within the flattest quarter of the picture.
const NOISE_GAIN: f32 = 4.5;

/// The most, of 255: all of it at 720p, and little for small pictures.
fn noise_cap(height: u32) -> f32 {
    ((height as f32 - 300.0) / 70.0).clamp(2.0, 6.0)
}

/// The passes, for any number of pictures.
pub(super) struct Cleaner {
    measure: wgpu::ComputePipeline,
    update: wgpu::ComputePipeline,
    denoise: wgpu::RenderPipeline,
}

impl Cleaner {
    pub fn new(device: &wgpu::Device) -> Self {
        let measure = shader(
            device,
            concat!(include_str!("common.wgsl"), include_str!("measure.wgsl")),
        );
        let denoise = shader(
            device,
            concat!(include_str!("common.wgsl"), include_str!("denoise.wgsl")),
        );
        let step = |entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: None,
                module: &measure,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Self {
            measure: step("measure"),
            update: step("update"),
            denoise: pass(device, &denoise, "fragment", [EXACT], &[]),
        }
    }
}

/// What was measured of one video. It outlives a change of size, so that the brightness stays.
pub(super) struct Levels {
    bins: wgpu::Buffer,
    pub now: wgpu::Buffer,
    limits: wgpu::Buffer,
    update: wgpu::BindGroup,
}

impl Levels {
    pub fn new(device: &wgpu::Device, cleaner: &Cleaner) -> Self {
        let bins = buffer(device, 128 * 4, BufferUsages::STORAGE);
        let now = buffer(device, 16, BufferUsages::STORAGE);
        let limits = buffer(device, 16, BufferUsages::UNIFORM | BufferUsages::COPY_DST);
        let update = inputs(
            device,
            cleaner.update.get_bind_group_layout(0),
            &[
                (1, bins.as_entire_binding()),
                (2, now.as_entire_binding()),
                (3, limits.as_entire_binding()),
            ],
        );
        Self {
            bins,
            now,
            limits,
            update,
        }
    }
}

/// The textures for pictures of one size.
pub(super) struct Cleaning {
    pub size: (u32, u32),
    /// The next picture goes here.
    pub source: wgpu::Texture,
    /// The last two results. Each is cleaned with the help of the one before.
    pub results: [wgpu::Texture; 2],
    measure: wgpu::BindGroup,
    denoise: [wgpu::BindGroup; 2],
    /// Which of the two is the newer one.
    pub newest: usize,
}

impl Cleaning {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        cleaner: &Cleaner,
        levels: &Levels,
        size: (u32, u32),
    ) -> Self {
        let limits = [NOISE_GAIN, noise_cap(size.1), 0.0, 0.0];
        queue.write_buffer(&levels.limits, 0, bytemuck::bytes_of(&limits));
        let usage = TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT;
        let source = texture(device, size, EIGHT_BITS, usage | TextureUsages::COPY_DST);
        let view = |texture: &wgpu::Texture| texture.create_view(&Default::default());
        // New textures are blank, which says that there is no picture before the first.
        let results = [(); 2].map(|()| texture(device, size, EXACT, usage));
        let input = view(&source);
        let measure = inputs(
            device,
            cleaner.measure.get_bind_group_layout(0),
            &[
                (0, wgpu::BindingResource::TextureView(&input)),
                (1, levels.bins.as_entire_binding()),
            ],
        );
        let denoise = [0, 1].map(|before| {
            inputs(
                device,
                cleaner.denoise.get_bind_group_layout(0),
                &[
                    (0, wgpu::BindingResource::TextureView(&input)),
                    (
                        1,
                        wgpu::BindingResource::TextureView(&view(&results[before])),
                    ),
                    (2, levels.now.as_entire_binding()),
                ],
            )
        });
        Self {
            size,
            source,
            results,
            measure,
            denoise,
            newest: 0,
        }
    }

    /// Measures and cleans what is in `source`.
    pub fn run(&mut self, encoder: &mut wgpu::CommandEncoder, cleaner: &Cleaner, levels: &Levels) {
        let mut measuring = encoder.begin_compute_pass(&Default::default());
        measuring.set_pipeline(&cleaner.measure);
        measuring.set_bind_group(0, &self.measure, &[]);
        let (width, height) = self.size;
        measuring.dispatch_workgroups(width.div_ceil(64), height.div_ceil(64), 1);
        measuring.set_pipeline(&cleaner.update);
        measuring.set_bind_group(0, &levels.update, &[]);
        measuring.dispatch_workgroups(1, 1, 1);
        drop(measuring);
        let (before, next) = (self.newest, 1 - self.newest);
        encode(
            encoder,
            &self.results[next],
            &cleaner.denoise,
            &self.denoise[before],
        );
        self.newest = next;
    }

    pub fn result(&self) -> &wgpu::Texture {
        &self.results[self.newest]
    }
}
