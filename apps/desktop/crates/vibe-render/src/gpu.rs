use crate::RenderError;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The device and the pipelines every video shares.
pub(crate) struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub layout: wgpu::BindGroupLayout,
    pub sampler: wgpu::Sampler,
    pub rgb: wgpu::RenderPipeline,
    #[cfg(target_os = "macos")]
    pub luma: wgpu::RenderPipeline,
    #[cfg(target_os = "macos")]
    pub chroma: wgpu::RenderPipeline,
    pub description: String,
    lost: Arc<AtomicBool>,
}

impl Gpu {
    pub fn new() -> Result<Self, RenderError> {
        pollster::block_on(Self::create())
    }

    async fn create() -> Result<Self, RenderError> {
        let no_device = |error: &dyn std::fmt::Display| RenderError::NoDevice(error.to_string());
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await
            .map_err(|e| no_device(&e))?;
        let info = adapter.get_info();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("vibe video"),
                // 4K shares and Retina windows fit; anything the adapter has is allowed.
                required_limits: adapter.limits(),
                ..Default::default()
            })
            .await
            .map_err(|e| no_device(&e))?;
        let lost = Arc::new(AtomicBool::new(false));
        device.set_device_lost_callback({
            let lost = lost.clone();
            move |reason, _| {
                if reason != wgpu::DeviceLostReason::Destroyed {
                    tracing::warn!("the graphics device was lost");
                }
                lost.store(true, Ordering::Release);
            }
        });

        let shader = device.create_shader_module(wgpu::include_wgsl!("video.wgsl"));
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("video"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(1),
                texture(2),
                texture(3),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("video"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry: &'static str, format| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        Ok(Self {
            rgb: pipeline("fragment_rgb", wgpu::TextureFormat::Bgra8Unorm),
            #[cfg(target_os = "macos")]
            luma: pipeline("fragment_luma", wgpu::TextureFormat::R8Unorm),
            #[cfg(target_os = "macos")]
            chroma: pipeline("fragment_chroma", wgpu::TextureFormat::Rg8Unorm),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            layout,
            description: format!("{} ({:?})", info.name, info.backend),
            device,
            queue,
            lost,
        })
    }

    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }

    /// Submits and waits until the GPU is done, so another device can read the result.
    #[cfg(target_os = "macos")] // Elsewhere pictures are copied, which waits by itself.
    pub fn finish(&self, encoder: wgpu::CommandEncoder) -> Result<(), RenderError> {
        self.queue.submit([encoder.finish()]);
        match self.device.poll(wgpu::PollType::wait_indefinitely()) {
            Ok(_) if !self.is_lost() => Ok(()),
            _ => Err(RenderError::DeviceLost),
        }
    }
}
