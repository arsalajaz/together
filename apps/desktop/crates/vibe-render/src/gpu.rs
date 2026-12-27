use crate::RenderError;
use std::sync::{Arc, OnceLock};

/// Whether the graphics card was taken away, or something went wrong on it, and why. Everything
/// that was made on it is useless then.
#[derive(Clone, Default)]
pub(crate) struct Lost(Arc<OnceLock<String>>);

impl Lost {
    pub fn is_lost(&self) -> bool {
        self.0.get().is_some()
    }

    #[cfg(test)]
    pub fn why(&self) -> Option<&str> {
        self.0.get().map(String::as_str)
    }

    /// The first reason stays. The others mostly follow from it.
    fn now(&self, why: String) {
        let _ = self.0.set(why);
    }
}

/// An open graphics card.
pub(crate) struct Device {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub info: wgpu::AdapterInfo,
    pub lost: Lost,
}

impl Device {
    pub fn open() -> Result<Self, RenderError> {
        pollster::block_on(Self::request())
    }

    async fn request() -> Result<Self, RenderError> {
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
        let lost = Lost::default();
        device.set_device_lost_callback({
            let lost = lost.clone();
            move |reason, message| {
                if reason != wgpu::DeviceLostReason::Destroyed {
                    tracing::warn!(message, "the graphics device was lost");
                }
                lost.now(format!("lost ({reason:?}): {message}"));
            }
        });
        // Out of memory, mostly. Without this, the app ends.
        device.on_uncaptured_error(Arc::new({
            let lost = lost.clone();
            move |error| {
                tracing::warn!(%error, "the graphics device refused something");
                lost.now(format!("refused: {error}"));
            }
        }));
        Ok(Self {
            device,
            queue,
            info,
            lost,
        })
    }
}

/// The device and the pipelines every video shares.
pub(crate) struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub layout: wgpu::BindGroupLayout,
    pub sampler: wgpu::Sampler,
    pub rgb: wgpu::RenderPipeline,
    /// The same for a picture that is made better before it is shown.
    pub raw: wgpu::RenderPipeline,
    #[cfg(target_os = "macos")]
    pub luma: wgpu::RenderPipeline,
    #[cfg(target_os = "macos")]
    pub chroma: wgpu::RenderPipeline,
    pub description: String,
    /// Not a program that pretends to be a graphics card.
    pub is_real: bool,
    lost: Lost,
}

impl Gpu {
    pub fn new() -> Result<Self, RenderError> {
        let Device {
            device,
            queue,
            info,
            lost,
        } = Device::open()?;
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
            raw: pipeline("fragment_rgb", wgpu::TextureFormat::Rgba8Unorm),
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
            is_real: info.device_type != wgpu::DeviceType::Cpu,
            device,
            queue,
            lost,
        })
    }

    pub fn is_lost(&self) -> bool {
        self.lost.is_lost()
    }

    /// What everything on it needs, where the system tells.
    pub fn bytes(&self) -> Option<u64> {
        #[cfg(target_os = "macos")]
        {
            use objc2_metal::MTLDevice as _;
            // SAFETY: the device is only asked, and not destroyed.
            let hal = unsafe { self.device.as_hal::<wgpu::hal::api::Metal>() }?;
            Some(hal.raw_device().currentAllocatedSize() as u64)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let report = self.device.generate_allocator_report()?;
            Some(report.total_allocated_bytes)
        }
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
