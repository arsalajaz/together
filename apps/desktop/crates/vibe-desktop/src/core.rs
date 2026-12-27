//! What every screen works with: the session, the media engine, the graphics card, the devices.

use crate::devices::Devices;
use crate::runtime::Runtime;
use anyhow::Context as _;
use std::rc::Rc;
use vibe_client::{RoomClient, ServerConfig};
use vibe_media::{AudioMode, Engine, Timing};
use vibe_render::Renderer;

/// Cheap to clone; all clones mean the same session.
#[derive(Clone)]
pub struct Core {
    pub client: RoomClient,
    pub engine: Engine,
    pub renderer: Rc<Renderer>,
    pub runtime: Runtime,
    pub devices: Devices,
}

impl Core {
    pub fn new(config: ServerConfig, runtime: Runtime, devices: Devices) -> anyhow::Result<Self> {
        let audio = match devices {
            Devices::Real => AudioMode::Devices,
            #[cfg(feature = "synthetic")]
            Devices::Synthetic { .. } => {
                AudioMode::Pretend(crate::devices::synthetic::desk().clone())
            }
        };
        let renderer = Renderer::new()
            .context("Vibe can’t show video, because it found no graphics card it can use.")?;
        let _tokio = runtime.enter();
        Ok(Self {
            client: RoomClient::new(config),
            engine: Engine::new(audio, Timing::default()),
            renderer: Rc::new(renderer),
            runtime: runtime.clone(),
            devices,
        })
    }
}
