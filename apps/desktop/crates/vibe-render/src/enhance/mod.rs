//! Better pictures than those that arrive, made on this computer's graphics card: the looks of
//! photos, and shares and cameras while they run. The shaders are those of the web app
//! (`apps/web/lib/video-enhancement` and `apps/web/lib/photo/look.ts`), which explain why they do
//! what they do.

mod clean;
mod effect;
mod looks;
mod network;
mod quality;

pub(crate) use effect::{Effect, Tools};
pub use effect::{Mode, Purpose};
pub use looks::{Looks, apply_looks};

use crate::convert::extent;
use std::borrow::Cow;
use wgpu::TextureUsages;

/// Between the passes, with more than eight bits: they would add up to visible steps.
const EXACT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const EIGHT_BITS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn texture(
    device: &wgpu::Device,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    usage: TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("enhance"),
        size: extent(width, height),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn buffer(device: &wgpu::Device, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("enhance"),
        size,
        usage,
        mapped_at_creation: false,
    })
}

fn shader(device: &wgpu::Device, source: impl Into<Cow<'static, str>>) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("enhance"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

/// One pass over the whole picture, with one result or more. `constants`: what the shader leaves
/// open.
fn pass<const RESULTS: usize>(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    entry: &'static str,
    formats: [wgpu::TextureFormat; RESULTS],
    constants: &[(&str, f64)],
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(entry),
        layout: None,
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants,
                ..Default::default()
            },
            targets: &formats.map(|format| Some(format.into())),
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// What a pass reads, by number.
fn inputs(
    device: &wgpu::Device,
    layout: wgpu::BindGroupLayout,
    resources: &[(u32, wgpu::BindingResource<'_>)],
) -> wgpu::BindGroup {
    let entries: Vec<_> = resources
        .iter()
        .map(|(binding, resource)| wgpu::BindGroupEntry {
            binding: *binding,
            resource: resource.clone(),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("enhance"),
        layout: &layout,
        entries: &entries,
    })
}
