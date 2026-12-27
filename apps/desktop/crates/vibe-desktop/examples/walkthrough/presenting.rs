//! Everything a person can do with their own share while somebody watches and talks.

use crate::common;
use crate::walk::Walk;
use anyhow::ensure;
use gpui::px;
use vibe_desktop::devices::synthetic::{EVERYTHING, FILM, Mishap, VOICES, next_choice, running};
use vibe_media::ViewerPhase;
use vibe_protocol::quality::PresetId;
use vibe_protocol::room::CaptureSource;

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    walk.start_a_room().await?;
    let friend = &walk.friend();
    walk.is_joined_by(friend, "Sarah").await?;

    // --- Before the share -------------------------------------------------------------------
    walk.click("share-screen").await?;
    walk.says("quality-hint", "most things").await?;
    walk.click("quality-details").await?;
    walk.says("quality-estimate", "8 Mbps").await?;
    walk.rest()?;
    walk.done("every option").await?;
    walk.click("quality-0").await?;
    walk.says("quality-estimate", "2.5 Mbps").await?;
    walk.click("quality-details").await?;
    walk.click("share-window").await?;
    walk.shows("own-preview").await?;
    let (engine, client) = (friend.engine.clone(), friend.client.clone());
    let (viewer, eye, ear) = friend
        .run(async move {
            let watching = common::watch(&engine, &client).await;
            watching.1.sees_motion("Sarah sees the share").await;
            watching.2.hears(FILM, "Sarah hears the share").await;
            watching
        })
        .await?;
    walk.says("viewers", "Sarah is watching").await?;
    let session = viewer.session().clone();
    let is_seen = eye.clone();
    walk.until("720p arrives", |_| is_seen.size() == (1280, 720))
        .await?;
    walk.rest()?;
    walk.done("sharing with a preview").await?;

    // --- A call at the same time ------------------------------------------------------------
    walk.click("open-call").await?;
    walk.click("join-call").await?;
    walk.shows("leave-call").await?;
    let me = walk.core.client.participant_id().expect("in the room");
    let talking = friend.talk(700.0).await?;
    let (_, my_voice) = talking.others.of_id(&me);
    let listening = my_voice.clone();
    friend
        .run(async move { listening.hears(VOICES[0], "Sarah hears Arsal").await })
        .await?;

    // --- Quality while it runs --------------------------------------------------------------
    walk.click("stream-settings").await?;
    walk.says("viewer-0", "Watching").await?;
    walk.says("viewer-0", "1280 × 720").await?;
    walk.rest()?;
    walk.done("sound and quality").await?;
    walk.click("quality-details").await?;
    walk.click("quality-preset-0").await?;
    walk.says("quality-hint", "Your own").await?;
    walk.until("480p arrives", |_| is_seen.size().1 == 480)
        .await?;
    walk.until("the room knows", |walk| {
        let quality = walk.room().and_then(|room| room.screen.quality);
        quality.is_some_and(|q| q.preset_id == PresetId::P480F30)
    })
    .await?;
    walk.says("viewer-0", "852 × 480").await?;
    walk.rest()?;
    walk.done("own settings").await?;
    walk.click("quality-1").await?;
    walk.says("quality-hint", "most things").await?;
    walk.until("1080p arrives", |_| is_seen.size() == (1920, 1080))
        .await?;
    walk.click("quality-details").await?;
    walk.click("close-sheet").await?;

    // --- Another source ---------------------------------------------------------------------
    let before = eye.changes();
    next_choice(Mishap::Cancelled);
    walk.click("change-source").await?;
    walk.click("share-window").await?;
    walk.pause(200).await;
    ensure!(!walk.has("notice"), "closing the chooser needs no words");
    next_choice(Mishap::Gone);
    walk.click("share-window").await?;
    walk.says("notice", "goes on").await?;
    walk.done("the source was gone").await?;
    walk.until("the old picture went on", |_| eye.changes() > before + 10)
        .await?;
    ensure!(
        ear.strength(FILM) > 0.05,
        "the old sound went on: {}",
        ear.strength(FILM)
    );

    // From one app to the whole computer: that is more than anybody heard until now.
    walk.click("share-display").await?;
    walk.shows("every-sound").await?;
    walk.rest()?;
    walk.done("more sound than before").await?;
    walk.click("sound-back").await?;
    walk.click("share-display").await?;
    walk.click("every-sound").await?;
    walk.says("sharing-what", "whole screen").await?;
    ensure!(!walk.has("notice"), "it worked: nothing to complain about");
    walk.says("shared-sound", "every sound").await?;
    let listening = ear.clone();
    friend
        .run(async move {
            listening.hears(EVERYTHING, "the new sound").await;
            listening.stops_hearing(FILM, "the old one is gone").await;
        })
        .await?;
    walk.until("the room knows", |walk| {
        walk.room()
            .is_some_and(|room| room.screen.source == Some(CaptureSource::Screen))
    })
    .await?;
    ensure!(
        viewer.view().borrow().phase == ViewerPhase::Connected && *viewer.session() == session,
        "Sarah kept her connection"
    );
    walk.rest()?;
    walk.done("the whole screen").await?;

    // --- Sound that was not captured --------------------------------------------------------
    walk.click("change-source").await?;
    walk.click("with-sound").await?;
    walk.click("share-window").await?;
    walk.says("shared-sound", "Without").await?;
    let listening = ear.clone();
    friend
        .run(async move { listening.stops_hearing(EVERYTHING, "silence").await })
        .await?;
    walk.click("stream-settings").await?;
    walk.click("stream-sound").await?;
    let listening = ear.clone();
    friend
        .run(async move { listening.hears(FILM, "sound from now on").await })
        .await?;
    walk.click("stream-sound").await?;
    walk.says("stream-sound-details", "Paused").await?;
    walk.click("close-sheet").await?;
    walk.says("shared-sound", "paused").await?;

    // --- The preview ------------------------------------------------------------------------
    if walk.size()?.height < px(700.0) {
        // In a low window the small videos take the place that it needs.
        ensure!(!walk.has("preview-toggle"), "no place for it");
        walk.click("open-layout").await?;
        walk.click("strip-side-4").await?;
        walk.press("escape").await?;
    }
    walk.click("preview-toggle").await?;
    walk.hides("own-preview").await?;
    walk.rest()?;
    walk.done("no preview").await?;
    walk.click("preview-toggle").await?;
    walk.shows("own-preview").await?;
    let listening = my_voice.clone();
    friend
        .run(async move {
            listening.goes_on("the call went on").await;
            listening.hears(VOICES[0], "Arsal is still heard").await;
        })
        .await?;
    // The picture, its sound, and the microphone.
    ensure!(running() == 3, "{} devices run", running());

    // --- The end ----------------------------------------------------------------------------
    walk.click("change-source").await?;
    walk.press("secondary-shift-s").await?;
    walk.hides("change-source").await?;
    ensure!(!walk.has("share-window"), "its sheet closed with it");
    ensure!(running() == 1, "{} devices run", running());
    let call = talking.call;
    friend.run(async move { call.leave().await }).await?;
    drop(viewer);
    friend.leave().await?;

    walk.click("room-menu").await?;
    walk.click("menu-settings").await?;
    walk.click("settings-tab-2").await?;
    walk.says("quality-hint", "most things").await?;
    walk.click("quality-2").await?;
    walk.rest()?;
    walk.done("advanced settings").await?;
    walk.press("escape").await?;
    walk.leave_the_room().await
}
