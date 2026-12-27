//! The room switches between shared screens and Netflix while two people talk.

use crate::walk::Walk;
use anyhow::{Context as _, ensure};
use serde_json::json;
use std::time::Duration;
use vibe_desktop::devices::synthetic;
use vibe_protocol::room::ViewingMode;

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let sarah = &walk.friend();
    walk.start_a_room().await?;
    walk.is_joined_by(sarah, "Sarah").await?;
    let me = walk.core.client.participant_id().context("in the room")?;

    // --- A call goes on when the mode changes -------------------------------------------------
    walk.click("open-call").await?;
    walk.click("toggle-camera").await?;
    walk.click("join-call").await?;
    walk.shows("leave-call").await?;
    let talking = sarah.talk(700.0).await?;
    let (face, voice) = talking.others.of_id(&me);
    let (eye, ear) = (face.clone(), voice.clone());
    sarah
        .run(async move {
            eye.sees_motion("Sarah sees Arsal").await;
            ear.hears(synthetic::VOICES[0], "Sarah hears Arsal").await;
        })
        .await?;
    // The camera and the voice.
    ensure!(synthetic::running() == 2, "only the call's devices run");
    sarah.switch_to(ViewingMode::Netflix).await?;
    walk.shows("return-to-screen").await?;
    walk.shows("face-0").await?;
    walk.shows("my-face-0").await?;
    walk.are_apart("face-0", "return-to-screen")?;
    walk.are_apart("face-0", "my-face-0")?;
    walk.are_apart("return-to-screen", "leave-call")?;
    let (eye, ear) = (face.clone(), voice.clone());
    sarah
        .run(async move {
            eye.sees_motion("Arsal’s camera goes on").await;
            ear.hears(synthetic::VOICES[0], "Arsal’s voice goes on")
                .await;
        })
        .await?;
    walk.rest()?;
    walk.done("netflix and call").await?;

    // --- Sharing is not possible, whichever way it is asked for ---------------------------------
    walk.press("secondary-shift-s").await?;
    walk.stays_without("share-window").await?;
    walk.click("share").await?;
    walk.stays_without("share-window").await?;
    walk.done("no sharing here").await?;
    // The call's own controls are.
    walk.press("secondary-e").await?;
    walk.until("the camera goes off for Sarah", |_| !face.is_showing())
        .await?;
    walk.click("toggle-camera").await?;
    walk.until("the camera is back for Sarah", |_| face.is_showing())
        .await?;

    // --- Back again: nothing is captured until somebody asks for it -----------------------------
    walk.click("return-to-screen").await?;
    walk.hides("return-to-screen").await?;
    ensure!(is_on(walk, ViewingMode::Screen), "the room has switched");
    walk.shows("face-0").await?;
    ensure!(synthetic::running() == 2, "returning starts no capture");

    // --- The mode changes while the chooser is open -----------------------------------------------
    synthetic::choose_slowly(Duration::from_millis(900));
    walk.click("share").await?;
    walk.click("share-window").await?;
    sarah.switch_to(ViewingMode::Netflix).await?;
    walk.hides("share-window").await?;
    walk.shows("return-to-screen").await?;
    sarah.switch_to(ViewingMode::Screen).await?;
    walk.hides("return-to-screen").await?;
    // Long after the chooser would have answered.
    walk.pause(1_500).await;
    ensure!(synthetic::running() == 2, "a late choice starts nothing");
    ensure!(
        walk.has("share") && !walk.has("stop-sharing"),
        "not sharing"
    );
    ensure!(!is_shared(walk), "the room knows of no share");
    synthetic::choose_slowly(Duration::ZERO);
    // And the next choice works as always.
    walk.click("share").await?;
    walk.click("share-window").await?;
    walk.shows("stop-sharing").await?;
    walk.until("the share runs", |walk| is_shared(walk)).await?;

    // --- Switching ends the own share: asks first, and "no" changes nothing --------------------------
    walk.click("room-menu").await?;
    walk.click("menu-netflix").await?;
    walk.shows("confirm-mode").await?;
    walk.rest()?;
    walk.done("switching ends the share").await?;
    walk.click("close-sheet").await?;
    walk.hides("confirm-mode").await?;
    ensure!(is_shared(walk) && walk.has("stop-sharing"), "it goes on");
    walk.click("room-menu").await?;
    walk.click("menu-netflix").await?;
    walk.click("confirm-mode").await?;
    walk.shows("netflix").await?;
    walk.until("the capture is released", |_| synthetic::running() == 2)
        .await?;
    walk.click("return-to-screen").await?;
    walk.hides("return-to-screen").await?;
    walk.click("share").await?;
    walk.click("share-window").await?;
    walk.shows("stop-sharing").await?;
    walk.until("the share runs", |walk| is_shared(walk)).await?;

    // --- Somebody else switches while this person shares --------------------------------------------
    sarah.switch_to(ViewingMode::Netflix).await?;
    walk.hides("stop-sharing").await?;
    walk.until("the capture is released", |_| synthetic::running() == 2)
        .await?;
    let (eye, ear) = (face.clone(), voice.clone());
    sarah
        .run(async move {
            eye.sees_motion("the call survives the share").await;
            ear.hears(synthetic::VOICES[0], "the voice does too").await;
        })
        .await?;
    walk.done("share ended by the room").await?;

    // --- Only the host decides ------------------------------------------------------------------------
    let she = sarah.client.participant_id().context("in the room")?;
    walk.ask("room:owner:transfer", json!({ "participantId": she }))
        .await?;
    walk.shows("return-to-screen").await?;
    sarah
        .ask(
            "room:settings:update",
            json!({ "settings": { "hostOnlyControls": true } }),
        )
        .await?;
    walk.shows("why-not-switch").await?;
    ensure!(!walk.has("return-to-screen"), "a guest cannot switch");
    walk.rest()?;
    walk.done("only the host switches").await?;
    sarah.switch_to(ViewingMode::Screen).await?;
    walk.hides("why-not-switch").await?;
    walk.click("room-menu").await?;
    walk.click("menu-netflix").await?;
    walk.stays_without("netflix").await?;
    ensure!(is_on(walk, ViewingMode::Screen), "a guest does not switch");
    walk.press("escape").await?;

    let call = talking.call;
    sarah.run(async move { call.leave().await }).await?;
    walk.leave_the_room().await?;
    walk.until("every device is released", |_| synthetic::running() == 0)
        .await?;
    sarah.leave().await
}

fn is_on(walk: &Walk<'_>, mode: ViewingMode) -> bool {
    walk.room().is_some_and(|room| room.mode == mode)
}

fn is_shared(walk: &Walk<'_>) -> bool {
    walk.room().is_some_and(|room| room.screen.live().is_some())
}
