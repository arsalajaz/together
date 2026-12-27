//! A newer version: asking for one, getting it around a room, and one that has to wait.

use crate::releases::{FILE, Folder, Web, some_place};
use crate::walk::Walk;
use anyhow::{Context as _, ensure};
use gpui::{App, Entity};
use serde_json::json;
use vibe_desktop::preferences::preferences;
use vibe_desktop::runtime::Runtime;
use vibe_desktop::updates::{self, Updates, updates};

/// A web server for new versions, and an old one that they replace.
pub struct Releases {
    web: Web,
    folder: Folder,
    new: Vec<u8>,
}

impl Releases {
    #[cfg(target_os = "macos")]
    pub fn start() -> Self {
        use crate::releases::on_a_mac::{app, packed};
        let folder = Folder::new();
        app(&folder.0.join("Old.app"), "0.1.0");
        let new = packed(&folder, "0.2.0");
        let web = Web::start();
        Self { web, folder, new }
    }

    #[cfg(not(target_os = "macos"))]
    pub fn start() -> Self {
        Self {
            web: Web::start(),
            folder: Folder::new(),
            new: b"an installer".repeat(100),
        }
    }

    /// Finds nothing until something is published.
    pub fn look_for_updates(&self, runtime: Runtime, cx: &mut App) {
        let place = some_place(&self.folder);
        updates::start(self.web.updater(Ok(place), &self.folder), runtime, cx);
        // The app ends without returning.
        let folder = self.folder.0.clone();
        cx.on_app_quit(move |_| {
            let _ = std::fs::remove_dir_all(&folder);
            std::future::ready(())
        })
        .detach();
    }
}

fn shared(cx: &App) -> anyhow::Result<Entity<Updates>> {
    updates(cx).context("the app looks for updates")
}

/// Like the item in the menu of macOS, which is always there.
fn ask(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    walk.cx.update(|cx| {
        shared(cx)?.update(cx, |updates, cx| updates.ask(cx));
        Ok(())
    })
}

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let new = walk.releases.new.clone();

    // --- Nothing new ----------------------------------------------------------------------------
    // It was looked for already, and nobody hears that it did not work.
    walk.says("version", concat!("Vibe ", env!("CARGO_PKG_VERSION")))
        .await?;
    walk.done("the version").await?;
    walk.click("check-for-updates").await?;
    walk.says("version", "didn’t work").await?;
    walk.releases.web.publish("0.1.0", &new, |_| ());
    walk.click("check-for-updates").await?;
    walk.says("version", "is the newest version").await?;
    walk.hides("check-for-updates").await?;
    // The answer is gone after a room, and there is no new one that nobody asked for.
    walk.start_a_room().await?;
    walk.leave_the_room().await?;
    walk.shows("check-for-updates").await?;

    // --- One that this computer cannot run ------------------------------------------------------
    let unknown = |file: &mut serde_json::Value| file["minimumSystem"] = json!("999");
    walk.releases.web.publish("0.2.0", &new, unknown);
    ask(walk)?;
    walk.says("version", "needs a newer version of").await?;

    // --- One that comes slowly, and a room meanwhile --------------------------------------------
    walk.releases.web.publish("0.2.0", &new, |_| ());
    walk.releases.web.shelf().stalls_after = Some(new.len() / 2);
    ask(walk)?;
    walk.says("version", "Getting Vibe 0.2.0").await?;
    let waiting = walk.releases.folder.0.join("waiting");
    let part = waiting.join(format!("{FILE}.part"));
    walk.until("half of it is there", |walk| {
        part.metadata().is_ok_and(|part| part.len() > 0)
            && walk.releases.web.shelf().stalls_after.is_none()
    })
    .await?;
    walk.rest()?;
    walk.done("an update on its way").await?;
    walk.releases.web.shelf().asked.clear();
    walk.start_a_room().await?;
    walk.pause(500).await;
    ensure!(
        walk.releases.web.shelf().asked.is_empty(),
        "nothing is fetched while somebody is in a room"
    );

    // --- The choice -----------------------------------------------------------------------------
    walk.click("room-menu").await?;
    walk.click("menu-settings").await?;
    walk.click("settings-tab-2").await?;
    walk.shows("setting-updates").await?;
    walk.done("the setting").await?;
    for on in [false, true] {
        walk.click("setting-updates").await?;
        walk.until("the choice counts", |walk| {
            walk.cx.update(|cx| preferences(cx).update_by_itself) == on
        })
        .await?;
    }
    walk.press("escape").await?;

    // --- Ready ----------------------------------------------------------------------------------
    walk.leave_the_room().await?;
    walk.shows("restart-to-update").await?;
    walk.says("version", "Vibe 0.2.0 is ready").await?;
    let asked = std::mem::take(&mut walk.releases.web.shelf().asked);
    ensure!(
        asked.iter().any(|(name, from)| name == FILE && *from > 0),
        "it went on where it had stopped: {asked:?}"
    );
    walk.rest()?;
    // It is installed when the app ends, in the next chapter.
    walk.done("an update that is ready").await
}
