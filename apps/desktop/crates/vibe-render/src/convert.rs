//! Drawing one frame: getting it onto the GPU, and the pass that turns it into an output.

use crate::RenderError;
use crate::enhance::{Effect, Mode, Purpose, Tools};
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
    planes: u32,
}

/// What the textures of a frame hold. The numbers are those of the shader.
#[derive(Clone, Copy)]
enum Input {
    I420 = 0,
    Nv12 = 1,
    Rgb = 2,
}

impl Params {
    fn new(colour: Colour, rotation: Rotation, mirror: bool, layout: Layout, input: Input) -> Self {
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
        let (to_rgb, offsets) = match input {
            Input::Rgb => (
                [
                    [1.0, 0.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0, 0.0],
                ],
                [0.0; 4],
            ),
            Input::I420 | Input::Nv12 => (
                [[y_scale, y_scale, y_scale, 0.0], u, v],
                [y_offset, 128.0 / 255.0, 128.0 / 255.0, 0.0],
            ),
        };
        Self {
            to_rgb_y: to_rgb[0],
            to_rgb_u: to_rgb[1],
            to_rgb_v: to_rgb[2],
            offsets,
            uv_matrix: [right[0], right[1], down[0], down[1]],
            uv_offset: [
                0.5 - (right[0] + down[0]) / 2.0,
                0.5 - (right[1] + down[1]) / 2.0,
            ],
            tap_x: step(right, layout.width),
            tap_y: step(down, layout.height),
            taps,
            planes: input as u32,
        }
    }
}

/// A frame on the graphics card.
struct Source {
    planes: Vec<wgpu::Texture>,
    size: (u32, u32),
    colour: Colour,
    rotation: Rotation,
}

/// Textures a frame in ordinary memory is copied into. Reused while the size stays the same.
struct Uploads {
    size: (u32, u32),
    nv12: bool,
    planes: Vec<wgpu::Texture>,
}

/// Makes a frame better on its way.
pub(crate) struct Enhancing<'a> {
    pub effect: &'a mut Effect,
    pub tools: &'a mut Tools,
    pub purpose: Purpose,
    /// What was done in the end.
    pub mode: Mode,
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
        mut enhancing: Option<&mut Enhancing<'_>>,
    ) -> Result<Output, RenderError> {
        #[cfg(target_os = "macos")]
        if let Some(buffer) = frame.pixel_buffer()
            && let Some(input) = crate::output::macos::wrap_input(gpu, &buffer)
        {
            // Already on the GPU: decoded by VideoToolbox, or captured by the system.
            let source = Source {
                planes: input.planes,
                size: input.size,
                colour: input.colour,
                rotation: frame.rotation(),
            };
            return self.enhance_and_draw(gpu, source, view, enhancing);
        }
        let mut result = Err(RenderError::BadFrame);
        frame.with_picture(&mut |picture| {
            result = self.upload(gpu, &picture).and_then(|source| {
                self.enhance_and_draw(gpu, source, view, enhancing.as_deref_mut())
            });
        });
        result
    }

    fn upload(&mut self, gpu: &Gpu, picture: &Picture) -> Result<Source, RenderError> {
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
        Ok(Source {
            planes: uploads.planes.clone(),
            size,
            colour: picture.colour,
            rotation: picture.rotation,
        })
    }

    fn enhance_and_draw(
        &mut self,
        gpu: &Gpu,
        mut source: Source,
        view: View,
        enhancing: Option<&mut Enhancing<'_>>,
    ) -> Result<Output, RenderError> {
        if let Some(enhancing) = enhancing {
            let better = self.enhance(gpu, &source, view, enhancing)?;
            source.size = (better.width(), better.height());
            source.planes = vec![better];
        }
        let layout = Layout::new(source.size, source.rotation, view);
        let inputs = self.inputs(gpu, &source, source.rotation, view.mirror, layout)?;
        self.outputs
            .draw(gpu, (layout.width, layout.height), &inputs)
    }

    /// The whole frame, as it is stored, and better. It may be larger afterwards.
    fn enhance(
        &mut self,
        gpu: &Gpu,
        source: &Source,
        view: View,
        enhancing: &mut Enhancing<'_>,
    ) -> Result<wgpu::Texture, RenderError> {
        let Enhancing {
            effect,
            tools,
            purpose,
            mode,
        } = enhancing;
        let (width, height) = source.size;
        let upright = if source.rotation.swaps_sides() {
            (height, width)
        } else {
            source.size
        };
        let target = effect.prepare(gpu, *purpose, source.size, upright, view);
        let target = target.ok_or(RenderError::BadFrame)?;
        let layout = Layout {
            width,
            height,
            visible: (1.0, 1.0),
            shrink: 1.0,
        };
        let inputs = self.inputs(gpu, source, Rotation::None, false, layout)?;
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encode(&mut encoder, &target, &gpu.raw, &inputs);
        let better = effect.run(gpu, tools, &mut encoder);
        let better = better.ok_or(RenderError::BadFrame)?;
        gpu.queue.submit([encoder.finish()]);
        *mode = better.level.into();
        Ok(better.texture)
    }

    fn inputs(
        &self,
        gpu: &Gpu,
        source: &Source,
        rotation: Rotation,
        mirror: bool,
        layout: Layout,
    ) -> Result<wgpu::BindGroup, RenderError> {
        let input = match source.planes.len() {
            1 => Input::Rgb,
            2 => Input::Nv12,
            _ => Input::I420,
        };
        let params = Params::new(source.colour, rotation, mirror, layout, input);
        gpu.queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&params));
        let views: Vec<_> = source
            .planes
            .iter()
            .map(|t| t.create_view(&Default::default()))
            .collect();
        let y = views.first().ok_or(RenderError::BadFrame)?;
        let u = views.get(1).unwrap_or(y);
        let v = views.get(2).unwrap_or(u);
        let entry = |binding, view| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        };
        Ok(gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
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
        }))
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
