//! The window is closed, and Vibe goes on: the call, the film and the chat are as they were when
//! it is opened again. Only quitting ends them.

use crate::walk::Walk;
use anyhow::{Context as _, ensure};
use gpui::AppContext as _;
use vibe_desktop::background;
use vibe_desktop::devices::synthetic::{pretend_to_be_seen, running};
use vibe_desktop::native_window;
use vibe_media::ShareEnd;

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    walk.shows("create-room").await?;
    close(walk, Way::Button).await?;
    walk.cx.update(background::show);
    is_shown(walk, true).await?;
    walk.shows("create-room").await?;

    let sarah = &walk.friend();
    walk.start_a_room().await?;
    walk.is_joined_by(sarah, "Sarah").await?;
    let film = sarah.share().await?;
    let hers = sarah.talk(700.0).await?;
    walk.click("open-call").await?;
    walk.click("join-call").await?;
    walk.shows("leave-call").await?;
    // What the button would do: it is on.
    walk.says("toggle-microphone", "microphone off").await?;
    let me = walk.core.client.participant_id().context("in the room")?;

    // --- Closed -----------------------------------------------------------------------------------
    for way in [Way::Keys, Way::Button] {
        let devices = running();
        close(walk, way).await?;
        // Nothing asks, and nobody is told that this person has left.
        for _ in 0..3 {
            let before = hers.call.stats(&me).await.1.audio_bytes;
            walk.pause(400).await;
            let after = hers.call.stats(&me).await.1.audio_bytes;
            ensure!(after > before, "voices go on: {before}, then {after}");
        }
        ensure!(running() == devices, "the microphone stays as it was");
        let room = walk.room().context("still in the room")?;
        ensure!(room.participants.len() == 2 && room.screen.live().is_some());
        // Nobody can see the pictures, so nobody has to send them.
        pretend_to_be_seen(None);
        let seen = walk.cx.update_window(walk.window.into(), |_, window, _| {
            native_window::is_in_sight(window)
        })?;
        pretend_to_be_seen(Some(true));
        ensure!(!seen, "a closed window is out of sight");

        sarah.say("Are you still there?").await?;
        walk.cx.update(background::show);
        is_shown(walk, true).await?;
        walk.shows("leave-call").await?;
        walk.shows("picture").await?;
        walk.says("toggle-microphone", "microphone off").await?;
    }
    walk.done("open again").await?;

    // --- Quitting while it is closed --------------------------------------------------------------
    close(walk, Way::Keys).await?;
    walk.cx.update(background::quit);
    is_shown(walk, true).await?;
    walk.shows("confirm-leave").await?;
    walk.done("quit from outside").await?;
    walk.press("escape").await?;
    walk.hides("confirm-leave").await?;
    walk.shows("leave-call").await?;

    // Its own screen goes away with it.
    if walk.fullscreen {
        walk.come_to_the_front()?;
        walk.press("f11").await?;
        walk.until("full screen", Walk::is_fullscreen).await?;
        walk.pause(1_000).await;
        close(walk, Way::Keys).await?;
        ensure!(!walk.is_fullscreen(), "no empty screen stays behind");
        walk.cx.update(background::show);
        is_shown(walk, true).await?;
    }

    film.stop(ShareEnd::Stopped);
    walk.leave_the_room().await?;
    drop(hers);
    sarah.leave().await
}

#[derive(Clone, Copy)]
enum Way {
    /// The system's own.
    Button,
    Keys,
}

async fn close(walk: &mut Walk<'_>, way: Way) -> anyhow::Result<()> {
    match way {
        #[cfg(target_os = "macos")]
        Way::Button => walk.cx.update_window(walk.window.into(), |_, window, _| {
            native_window::press_close(window)
        })?,
        _ if cfg!(target_os = "macos") => walk.press("cmd-w").await?,
        _ => walk.press("alt-f4").await?,
    }
    is_shown(walk, false).await
}

async fn is_shown(walk: &mut Walk<'_>, shown: bool) -> anyhow::Result<()> {
    let what = if shown { "open" } else { "closed" };
    walk.until(&format!("the window is {what}"), |walk| {
        let window = walk.window.into();
        let now = walk
            .cx
            .update_window(window, |_, window, _| native_window::is_shown(window));
        now.is_ok_and(|now| now == shown)
    })
    .await
}
