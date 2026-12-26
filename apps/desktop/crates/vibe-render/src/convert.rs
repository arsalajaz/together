//! Drawing one frame: getting it onto the GPU, and the pass that turns it into an output.

use crate::RenderError;
use crate::frame::{Colour, Layout, Matrix, Picture, Planes, Rotation, View};
use crate::gpu::Gpu;
use crate::output::{Output, OutputKind, Outputs};
use crate::stream::Frame;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    to_rgb_y: [f32; 4],
    to_rgb_u: [f32; 4],
    to_rgb_v: [f32; 4],
    offsets: [f32; 4],
    uv_matrix: [f32; 4],
    uv_offset: [f32; 2],
    tap_x: [f32; 2],
    tap_y: [f32; 2],
    taps: u32,
    interleaved: u32,
}

impl Params {
    fn new(colour: Colour, rotation: Rotation, mirror: bool, layout: Layout, nv12: bool) -> Self {
        let (kr, kb) = match colour.matrix {
            Matrix::Bt601 => (0.299, 0.114),
            Matrix::Bt709 => (0.2126, 0.0722),
        };
        let kg = 1.0 - kr - kb;
        let (y_scale, c_scale, y_offset) = if colour.full_range {
            (1.0, 1.0, 0.0)
        } else {
            (255.0 / 219.0, 255.0 / 224.0, 16.0 / 255.0)
        };
        let c = |value: f32| value * c_scale;
        let u = [
            0.0,
            c(-2.0 * kb * (1.0 - kb) / kg),
            c(2.0 * (1.0 - kb)),
            0.0,
        ];
        let v = [
            c(2.0 * (1.0 - kr)),
            c(-2.0 * kr * (1.0 - kr) / kg),
            0.0,
            0.0,
        ];

        // Where a step right and a step down on screen lead in the unturned source.
        let (right, down) = match rotation {
            Rotation::None => ([1.0, 0.0], [0.0, 1.0]),
            Rotation::Cw90 => ([0.0, -1.0], [1.0, 0.0]),
            Rotation::Cw180 => ([-1.0, 0.0], [0.0, -1.0]),
            Rotation::Cw270 => ([0.0, 1.0], [-1.0, 0.0]),
        };
        let across = if mirror {
            -layout.visible.0
        } else {
            layout.visible.0
        };
        let right = [right[0] * across, right[1] * across];
        let down = [down[0] * layout.visible.1, down[1] * layout.visible.1];
        // A box filter over the source pixels under one output pixel.
        let taps = (layout.shrink.ceil() as u32).clamp(1, 4);
        let step = |axis: [f32; 2], length: u32| {
            let pixels = (length * taps) as f32;
            [axis[0] / pixels, axis[1] / pixels]
        };
        Self {
            to_rgb_y: [y_scale, y_scale, y_scale, 0.0],
            to_rgb_u: u,
            to_rgb_v: v,
            offsets: [y_offset, 128.0 / 255.0, 128.0 / 255.0, 0.0],
            uv_matrix: [right[0], right[1], down[0], down[1]],
            uv_offset: [
                0.5 - (right[0] + down[0]) / 2.0,
                0.5 - (right[1] + down[1]) / 2.0,
            ],
            tap_x: step(right, layout.width),
            tap_y: step(down, layout.height),
            taps,
            interleaved: u32::from(nv12),
        }
    }
}

/// Textures a frame in ordinary memory is copied into. Reused while the size stays the same.
struct Uploads {
    size: (u32, u32),
    nv12: bool,
    planes: Vec<wgpu::Texture>,
}

/// One video's textures and buffers.
pub(crate) struct Converter {
    params: wgpu::Buffer,
    uploads: Option<Uploads>,
    outputs: Outputs,
}

impl Converter {
    pub fn new(gpu: &Gpu, kind: OutputKind) -> Self {
        let params = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("video params"),
            size: size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            params,
            uploads: None,
            outputs: Outputs::new(kind),
        }
    }

    pub fn draw(
        &mut self,
        gpu: &Gpu,
        frame: &dyn Frame,
        view: View,
    ) -> Result<Output, RenderError> {
        #[cfg(target_os = "macos")]
        if let Some(buffer) = frame.pixel_buffer()
            && let Some(input) = crate::output::macos::wrap_input(gpu, &buffer)
        {
            // Already on the GPU: decoded by VideoToolbox, or captured by the system.
            let rotation = frame.rotation();
            return self.pass(gpu, &input.planes, input.size, input.colour, rotation, view);
        }
        let mut result = Err(RenderError::BadFrame);
        frame.with_picture(&mut |picture| result = self.upload_and_draw(gpu, &picture, view));
        result
    }

    fn upload_and_draw(
        &mut self,
        gpu: &Gpu,
        picture: &Picture,
        view: View,
    ) -> Result<Output, RenderError> {
        let limit = gpu.device.limits().max_texture_dimension_2d;
        if !picture.is_complete() || picture.width.max(picture.height) > limit {
            return Err(RenderError::BadFrame);
        }
        let size = (picture.width, picture.height);
        let (cw, ch) = picture.chroma_size();
        let nv12 = matches!(picture.planes, Planes::Nv12 { .. });
        let uploads = match &mut self.uploads {
            Some(uploads) if uploads.size == size && uploads.nv12 == nv12 => uploads,
            slot => {
                let texture = |width, height, format| {
                    gpu.device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("video input"),
                        size: extent(width, height),
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                        texture_binding_view_dimension: None,
                    })
                };
                let one = wgpu::TextureFormat::R8Unorm;
                let mut planes = vec![texture(size.0, size.1, one)];
                if nv12 {
                    planes.push(texture(cw, ch, wgpu::TextureFormat::Rg8Unorm));
                } else {
                    planes.push(texture(cw, ch, one));
                    planes.push(texture(cw, ch, one));
                }
                slot.insert(Uploads { size, nv12, planes })
            }
        };
        let sources: Vec<_> = match &picture.planes {
            Planes::I420 { y, u, v } => vec![(y, size), (u, (cw, ch)), (v, (cw, ch))],
            Planes::Nv12 { y, uv } => vec![(y, size), (uv, (cw, ch))],
        };
        for (texture, (plane, (width, height))) in uploads.planes.iter().zip(sources) {
            gpu.queue.write_texture(
                texture.as_image_copy(),
                plane.data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(plane.stride),
                    rows_per_image: None,
                },
                extent(width, height),
            );
        }
        let planes = uploads.planes.clone();
        self.pass(gpu, &planes, size, picture.colour, picture.rotation, view)
    }

    fn pass(
        &mut self,
        gpu: &Gpu,
        planes: &[wgpu::Texture],
        size: (u32, u32),
        colour: Colour,
        rotation: Rotation,
        view: View,
    ) -> Result<Output, RenderError> {
        let layout = Layout::new(size, rotation, view);
        let nv12 = planes.len() == 2;
        let params = Params::new(colour, rotation, view.mirror, layout, nv12);
        gpu.queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&params));
        let views: Vec<_> = planes
            .iter()
            .map(|t| t.create_view(&Default::default()))
            .collect();
        let (Some(y), Some(u)) = (views.first(), views.get(1)) else {
            return Err(RenderError::BadFrame);
        };
        let v = views.get(2).unwrap_or(u);
        let entry = |binding, view| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        };
        let inputs = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("video"),
            layout: &gpu.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.params.as_entire_binding(),
                },
                entry(1, y),
                entry(2, u),
                entry(3, v),
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&gpu.sampler),
                },
            ],
        });
        self.outputs
            .draw(gpu, (layout.width, layout.height), &inputs)
    }
}

pub(crate) fn extent(width: u32, height: u32) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

/// Draws the full-target triangle once.
pub(crate) fn encode(
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::Texture,
    pipeline: &wgpu::RenderPipeline,
    inputs: &wgpu::BindGroup,
) {
    let view = target.create_view(&Default::default());
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("video"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, inputs, &[]);
    pass.draw(0..3, 0..1);
}
