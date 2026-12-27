//! Better moving pictures. What is done depends on what the video is, and how much of it on
//! what this computer can do in time (see `quality`).

use super::clean::{Cleaner, Cleaning, Levels};
use super::network::{Network, Upscaler};
use super::quality::{AutoQuality, Level, needs_upscale};
use super::{EIGHT_BITS, inputs, pass, shader, texture};
use crate::convert::encode;
use crate::frame::View;
use crate::gpu::Gpu;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use wgpu::{BindingResource, TextureUsages};

/// More pixels than this are left as they are.
const LARGEST: u64 = 3840 * 2160;

/// What a video shows decides what makes it better.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// A shared screen: clearer edges, and calmer areas between them.
    Share,
    /// Somebody's camera: less noise, and more light if there is too little.
    Camera,
    /// The same for one of several small ones, which is never enlarged by a network.
    SmallCamera,
}

/// What happens to a video now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Mode {
    /// Nobody asked for anything.
    #[default]
    Off,
    /// The original is shown until everything is ready.
    Starting,
    /// It does not work here, or not in time. The original is shown.
    Original,
    /// Without enlarging.
    Filters,
    /// Also twice as wide and high.
    Small,
    Medium,
    Large,
}

impl Mode {
    /// Whether something else than the original is on screen.
    pub fn is_enhanced(self) -> bool {
        self >= Self::Filters
    }
}

impl From<Level> for Mode {
    fn from(level: Level) -> Self {
        match level {
            Level::Original => Self::Original,
            Level::Filters => Self::Filters,
            Level::Small => Self::Small,
            Level::Medium => Self::Medium,
            Level::Large => Self::Large,
        }
    }
}

/// What the effects of one graphics device share.
#[derive(Default)]
pub(crate) struct Tools {
    share: Option<Arc<ShareTools>>,
    camera: Option<Arc<CameraTools>>,
    networks: HashMap<Level, Loading>,
}

enum Loading {
    Coming(Receiver<Option<Network>>),
    Ready(Arc<Network>),
    /// There is none.
    Failed,
}

struct ShareTools {
    filter: wgpu::RenderPipeline,
}

struct CameraTools {
    cleaner: Cleaner,
    present: wgpu::RenderPipeline,
}

impl Tools {
    fn share(&mut self, device: &wgpu::Device) -> Arc<ShareTools> {
        let make = || {
            let module = shader(device, include_str!("share.wgsl"));
            Arc::new(ShareTools {
                filter: pass(device, &module, "fragment", [EIGHT_BITS; 2], &[]),
            })
        };
        self.share.get_or_insert_with(make).clone()
    }

    fn camera(&mut self, device: &wgpu::Device) -> Arc<CameraTools> {
        let make = || {
            let module = shader(
                device,
                concat!(
                    include_str!("common.wgsl"),
                    include_str!("tone.wgsl"),
                    include_str!("present.wgsl")
                ),
            );
            Arc::new(CameraTools {
                cleaner: Cleaner::new(device),
                present: pass(device, &module, "present", [EIGHT_BITS], &[]),
            })
        };
        self.camera.get_or_insert_with(make).clone()
    }

    /// Made on another thread, so that the video goes on meanwhile. An error: there is none.
    fn network(&mut self, gpu: &Gpu, level: Level) -> Result<Option<Arc<Network>>, ()> {
        let loading = self.networks.entry(level).or_insert_with(|| {
            let (made, coming) = channel();
            let (device, queue) = (gpu.device.clone(), gpu.queue.clone());
            let making = std::thread::Builder::new().name("vibe-network".into());
            let _ = making.spawn(move || {
                let _ = made.send(Network::new(&device, &queue, level));
            });
            Loading::Coming(coming)
        });
        if let Loading::Coming(coming) = loading {
            *loading = match coming.try_recv() {
                Ok(Some(network)) => Loading::Ready(Arc::new(network)),
                Err(TryRecvError::Empty) => return Ok(None),
                Ok(None) | Err(TryRecvError::Disconnected) => {
                    tracing::warn!(?level, "no network");
                    Loading::Failed
                }
            };
        }
        match loading {
            Loading::Ready(network) => Ok(Some(network.clone())),
            _ => Err(()),
        }
    }
}

/// One video that is made better.
pub(crate) struct Effect {
    kind: Kind,
    quality: AutoQuality,
    /// What the pictures were made with, which can be less than what `quality` wants already.
    active: Level,
    upscaler: Option<(Arc<Network>, Upscaler)>,
    size: (u32, u32),
}

enum Kind {
    Share {
        tools: Arc<ShareTools>,
        filter: Option<Filter>,
        /// The picture as it came.
        source: Option<wgpu::Texture>,
    },
    Camera {
        tools: Arc<CameraTools>,
        levels: Levels,
        cleaning: Option<Cleaning>,
        /// Clean and bright, one for each of the two results of `cleaning`.
        present: Option<([wgpu::BindGroup; 2], wgpu::Texture)>,
    },
}

/// A finished picture.
pub(crate) struct Better {
    pub texture: wgpu::Texture,
    pub level: Level,
}

impl Effect {
    pub fn new(gpu: &Gpu, tools: &mut Tools, purpose: Purpose) -> Self {
        let kind = match purpose {
            Purpose::Share => Kind::Share {
                tools: tools.share(&gpu.device),
                filter: None,
                source: None,
            },
            Purpose::Camera | Purpose::SmallCamera => {
                let tools = tools.camera(&gpu.device);
                Kind::Camera {
                    levels: Levels::new(&gpu.device, &tools.cleaner),
                    tools,
                    cleaning: None,
                    present: None,
                }
            }
        };
        Self {
            kind,
            quality: AutoQuality::new(false),
            active: Level::Filters,
            upscaler: None,
            size: (0, 0),
        }
    }

    /// Always does this much, however long it takes.
    pub fn hold(&mut self, mode: Mode) {
        self.quality.trust(match mode {
            Mode::Large => Level::Large,
            Mode::Medium => Level::Medium,
            Mode::Small => Level::Small,
            _ => Level::Filters,
        });
    }

    /// The next picture goes into this texture, as large as it came. `None`: it is too large.
    /// `turned`: its size when it is upright.
    pub fn prepare(
        &mut self,
        gpu: &Gpu,
        purpose: Purpose,
        size: (u32, u32),
        turned: (u32, u32),
        view: View,
    ) -> Option<wgpu::Texture> {
        if u64::from(size.0) * u64::from(size.1) > LARGEST {
            return None;
        }
        let limit = gpu.device.limits().max_texture_dimension_2d;
        let place = (view.width, view.height);
        // Only one large video at a time gets a network, which limits what the card has to hold.
        let upscale =
            purpose != Purpose::SmallCamera && needs_upscale(turned, place, view.fit, limit);
        let is_new = self.size != size;
        if is_new || upscale != self.quality.upscale {
            self.size = size;
            self.quality.resize(size.0 * size.1, upscale);
        }
        if is_new {
            self.upscaler = None;
            self.active = Level::Filters;
        }
        let device = &gpu.device;
        let usage = TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT;
        match &mut self.kind {
            Kind::Share { source, filter, .. } => {
                if is_new {
                    *filter = None;
                    *source = Some(texture(device, size, EIGHT_BITS, usage));
                }
                source.clone()
            }
            Kind::Camera {
                tools,
                levels,
                cleaning,
                present,
            } => {
                if is_new {
                    let new = Cleaning::new(device, &gpu.queue, &tools.cleaner, levels, size);
                    let groups = new.results.each_ref().map(|result| {
                        let view = result.create_view(&Default::default());
                        inputs(
                            device,
                            tools.present.get_bind_group_layout(0),
                            &[
                                (0, BindingResource::TextureView(&view)),
                                (1, levels.now.as_entire_binding()),
                            ],
                        )
                    });
                    let bright = texture(device, size, EIGHT_BITS, usage);
                    *cleaning = Some(new);
                    *present = Some((groups, bright));
                }
                cleaning.as_ref().map(|cleaning| cleaning.source.clone())
            }
        }
    }

    /// Follows what `quality` found. Goes on as before while a network is on its way.
    fn follow(&mut self, gpu: &Gpu, tools: &mut Tools) {
        let level = self.quality.level();
        if level == self.active || level == Level::Original {
            return;
        }
        if level == Level::Filters {
            self.upscaler = None;
            self.active = level;
            return;
        }
        let picture = match &self.kind {
            Kind::Share { source, .. } => source.as_ref(),
            Kind::Camera { present, .. } => present.as_ref().map(|(_, bright)| bright),
        };
        match (tools.network(gpu, level), picture) {
            (Ok(Some(network)), Some(picture)) => {
                // The one before makes room first.
                self.upscaler = None;
                let upscaler = Upscaler::new(&gpu.device, &network, picture);
                self.upscaler = Some((network, upscaler));
                self.active = level;
            }
            (Err(()), _) => {
                self.quality.filters_only();
                self.upscaler = None;
                self.active = Level::Filters;
            }
            _ => {}
        }
    }

    /// Makes what is in the texture of `prepare` better.
    pub fn run(
        &mut self,
        gpu: &Gpu,
        tools: &mut Tools,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Option<Better> {
        self.follow(gpu, tools);
        let upscaler = &self.upscaler;
        let enlarge = |encoder: &mut _, picture: &wgpu::Texture| match upscaler {
            Some((network, upscaler)) => {
                upscaler.run(encoder, network);
                upscaler.result.clone()
            }
            None => picture.clone(),
        };
        let texture = match &mut self.kind {
            // Enlarged first, and filtered afterwards.
            Kind::Share {
                tools,
                filter,
                source,
            } => {
                let picture = enlarge(encoder, source.as_ref()?);
                let filter = match filter {
                    Some(filter) if filter.picture == picture => filter,
                    slot => slot.insert(Filter::new(&gpu.device, tools, picture)),
                };
                filter.run(encoder, tools);
                filter.result.clone()
            }
            // The other way round: a network would take the noise for something to show.
            Kind::Camera {
                tools,
                levels,
                cleaning,
                present,
            } => {
                let (cleaning, (groups, bright)) = (cleaning.as_mut()?, present.as_ref()?);
                cleaning.run(encoder, &tools.cleaner, levels);
                encode(encoder, bright, &tools.present, &groups[cleaning.newest]);
                enlarge(encoder, bright)
            }
        };
        Some(Better {
            texture,
            level: self.active,
        })
    }

    /// How long a picture took. Returns whether to go on at all.
    pub fn observe(&mut self, mode: Mode, render_ms: f32, frame_ms: f32, missed: bool) -> bool {
        if Mode::from(self.quality.level()) == mode {
            self.quality.observe(render_ms, frame_ms, missed);
        }
        self.quality.level() != Level::Original
    }
}

/// The filter of a shared screen, for pictures of one size.
struct Filter {
    picture: wgpu::Texture,
    /// The last two pictures without what was sharpened: that must not add up.
    calm: [wgpu::TextureView; 2],
    groups: [wgpu::BindGroup; 2],
    newest: usize,
    result: wgpu::Texture,
}

impl Filter {
    fn new(device: &wgpu::Device, tools: &ShareTools, picture: wgpu::Texture) -> Self {
        let size = (picture.width(), picture.height());
        let usage = TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT;
        let new = || texture(device, size, EIGHT_BITS, usage);
        let view = |texture: &wgpu::Texture| texture.create_view(&Default::default());
        // New textures are blank, which says that there is no picture before the first.
        let calm = [(); 2].map(|()| view(&new()));
        let input = view(&picture);
        let groups = calm.each_ref().map(|before| {
            inputs(
                device,
                tools.filter.get_bind_group_layout(0),
                &[
                    (0, BindingResource::TextureView(&input)),
                    (1, BindingResource::TextureView(before)),
                ],
            )
        });
        Self {
            picture,
            calm,
            groups,
            newest: 0,
            result: new(),
        }
    }

    fn run(&mut self, encoder: &mut wgpu::CommandEncoder, tools: &ShareTools) {
        let (before, next) = (self.newest, 1 - self.newest);
        let result = self.result.create_view(&Default::default());
        let attachment = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("enhance"),
            color_attachments: &[attachment(&result), attachment(&self.calm[next])],
            ..Default::default()
        });
        pass.set_pipeline(&tools.filter);
        pass.set_bind_group(0, &self.groups[before], &[]);
        pass.draw(0..3, 0..1);
        self.newest = next;
    }
}
