//! A stand-in for the extension in this person's browser. It speaks to the server as the real one
//! does; that one is tested in `apps/web/e2e/desktop-extension.spec.ts`.

use crate::walk::Walk;
use anyhow::Context as _;
use serde_json::{Value, json};
use std::sync::Arc;
use vibe_protocol::quality::QualitySettings;
use vibe_testkit::Companion;

/// Somebody's browser.
pub struct Browser {
    pub companion: Arc<Companion>,
    runtime: vibe_desktop::runtime::Runtime,
}

impl Browser {
    pub async fn open(walk: &Walk<'_>) -> anyhow::Result<Self> {
        let (runtime, server) = (walk.core.runtime.clone(), walk.server.clone());
        let connecting = async move { Companion::new(&server).await };
        let companion = runtime.run(connecting).await;
        Ok(Self {
            companion: Arc::new(companion.context("no browser")?),
            runtime,
        })
    }

    /// Types what the app shows.
    pub async fn pair(&self, code: String) -> anyhow::Result<Result<(), vibe_protocol::ErrorCode>> {
        let companion = self.companion.clone();
        let pairing = async move { companion.pair(&code).await.map(|_| ()) };
        let paired = self.runtime.run(pairing).await.context("pairing failed")?;
        Ok(paired.map_err(|error| error.code))
    }

    pub async fn ask(&self, event: &'static str, payload: Value) -> anyhow::Result<Value> {
        let companion = self.companion.clone();
        let asking = async move { companion.ask(event, payload).await };
        Ok(self.runtime.run(asking).await.context("no answer")??)
    }

    /// The player says how it is doing.
    pub async fn plays(&self, ready: bool, away: f64) -> anyhow::Result<()> {
        let companion = self.companion.clone();
        let saying = async move { companion.plays("Simulated Show", ready, away).await };
        Ok(self.runtime.run(saying).await.context("no answer")??)
    }

    pub async fn has_no_player(&self) -> anyhow::Result<()> {
        let status = json!({
            "available": false, "ready": false, "mediaId": null, "title": null, "driftMs": null
        });
        self.ask("netflix:ready", status).await.map(|_| ())
    }

    /// Shares a tab, as far as the room can tell.
    pub async fn shares_a_tab(&self, sound: bool) -> anyhow::Result<()> {
        let quality = QualitySettings::default();
        let request = json!({ "source": "tab", "audio": sound, "quality": quality });
        self.ask("screen:start", request).await.map(|_| ())
    }

    /// Loses its connection without a word.
    pub fn disappear(self) {}
}
