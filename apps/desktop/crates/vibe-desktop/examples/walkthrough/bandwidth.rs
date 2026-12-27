//! A call that uses less of the connection: because the person wants that, because a picture is
//! small or not seen at all, and because the network does not carry more.

use crate::common::{Ear, Eye};
use crate::walk::{Friend, Walk};
use anyhow::{Context as _, ensure};
use gpui::{px, size};
use vibe_desktop::devices::synthetic::{pretend_to_be_seen, running};
use vibe_desktop::preferences::preferences;
use vibe_media::{Call, CallMode};
use vibe_protocol::ParticipantId;

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let before = walk.size()?;
    walk.resize(size(px(1180.0), px(760.0))).await?;
    let sarah = &walk.friend();
    walk.start_a_room().await?;
    walk.is_joined_by(sarah, "Sarah").await?;

    // --- The lobby ------------------------------------------------------------------------------
    walk.click("open-video-call").await?;
    walk.shows("camera-preview").await?;
    walk.says("call-mode-hint", "adjusts to your connection")
        .await?;
    walk.click("call-mode-2").await?;
    walk.hides("camera-preview").await?;
    runs(walk, 1, "the camera is released").await?;
    walk.says("toggle-camera", "Camera unavailable in Audio only")
        .await?;
    walk.press("secondary-e").await?;
    walk.stays_without("camera-preview").await?;
    walk.rest()?;
    walk.done("audio only before a call").await?;
    walk.press("escape").await?;
    walk.hides("join-call").await?;
    // There is nothing to start with a camera now.
    walk.shows("open-call").await?;
    ensure!(!walk.has("open-video-call"), "no video call");
    walk.click("open-call").await?;
    walk.click("call-mode-1").await?;
    walk.says("call-mode-hint", "in both directions").await?;
    walk.says("toggle-camera", "Turn your camera on").await?;
    runs(walk, 1, "the camera waits for the person").await?;
    walk.click("toggle-camera").await?;
    walk.shows("camera-preview").await?;
    walk.done("data saver before a call").await?;
    walk.click("join-call").await?;
    let hers = sarah.talk(700.0).await?;
    let me = walk.core.client.participant_id().context("in the room")?;
    let (my_picture, my_voice) = hers.others.of_id(&me);
    walk.says("face-0-slot", "main").await?;
    walk.until("Sarah gets a small picture", |_| {
        my_picture.is_showing() && my_picture.size().1 <= 360
    })
    .await?;

    // --- During it ------------------------------------------------------------------------------
    walk.click("open-devices").await?;
    walk.click("call-mode-0").await?;
    walk.until("Sarah gets a large picture", |_| my_picture.size().1 == 720)
        .await?;
    walk.rest()?;
    walk.done("automatic").await?;
    walk.click("call-mode-2").await?;
    runs(walk, 1, "the camera is released").await?;
    walk.until("Sarah sees nobody", |_| !my_picture.is_showing())
        .await?;
    walk.rest()?;
    walk.done("audio only").await?;
    walk.press("escape").await?;
    walk.says("toggle-camera", "Camera unavailable in Audio only")
        .await?;
    walk.until("Sarah is heard", |walk| walk.number("face-0") > 0.02)
        .await?;
    hears(sarah, &my_voice).await?;
    let sent = frames(&hers.call, &me).await;
    walk.pause(700).await;
    ensure!(
        frames(&hers.call, &me).await == sent,
        "Sarah's computer sends no pictures"
    );
    ensure!(!walk.has("strain"), "a wish is no trouble");
    walk.rest()?;
    walk.done("voices only").await?;
    walk.click("open-devices").await?;
    walk.click("call-mode-0").await?;
    walk.press("escape").await?;
    walk.says("toggle-camera", "Turn your camera on").await?;
    let sent = frames(&hers.call, &me).await;
    sends_again(walk, &hers.call, &me, sent, "after audio only").await?;
    ensure!(running() == 1, "the camera stays off");
    let kept = walk.cx.update(|cx| {
        let choices = preferences(cx);
        (choices.call_mode, choices.call_camera)
    });
    ensure!(kept == (CallMode::Auto, false), "{kept:?} is kept");

    // --- Nobody looks ---------------------------------------------------------------------------
    // A window that is not seen needs no pictures, and gets them back at once.
    pretend_to_be_seen(Some(false));
    stops_sending(walk, &hers.call, &me).await?;
    walk.until("Sarah is still heard", |walk| {
        walk.number("face-0") > 0.02 || !walk.has("face-0")
    })
    .await?;
    let sent = frames(&hers.call, &me).await;
    pretend_to_be_seen(Some(true));
    sends_again(walk, &hers.call, &me, sent, "after the window was hidden").await?;
    if walk.fullscreen {
        // The same with the real window, which must be on the screen for it.
        pretend_to_be_seen(None);
        walk.come_to_the_front()?;
        let sent = frames(&hers.call, &me).await;
        sends_again(walk, &hers.call, &me, sent, "with the real window").await?;
        let window = walk.window;
        window.update(walk.cx, |_, window, _| window.minimize_window())?;
        stops_sending(walk, &hers.call, &me).await?;
        let sent = frames(&hers.call, &me).await;
        walk.come_to_the_front()?;
        sends_again(walk, &hers.call, &me, sent, "after it was minimized").await?;
        pretend_to_be_seen(Some(true));
    }
    // Nor does somebody who is only a small label.
    walk.click("floating").await?;
    walk.says("face-0-slot", "floating").await?;
    walk.click("minimize-floating").await?;
    walk.hides("face-0").await?;
    stops_sending(walk, &hers.call, &me).await?;
    let sent = frames(&hers.call, &me).await;
    walk.click("restore-floating").await?;
    walk.says("face-0-slot", "floating").await?;
    sends_again(walk, &hers.call, &me, sent, "after the label").await?;
    walk.click("floating").await?;
    walk.says("face-0-slot", "main").await?;

    // --- A bad network --------------------------------------------------------------------------
    walk.click("toggle-camera").await?;
    sees(sarah, &my_picture).await?;
    walk.core.engine.weather().set_loss(Some(22.0));
    walk.says("strain", "Reducing video quality").await?;
    walk.rest()?;
    walk.done("weak connection").await?;
    walk.says("strain", "Video paused").await?;
    walk.until("Sarah sees nobody", |_| !my_picture.is_showing())
        .await?;
    hears(sarah, &my_voice).await?;
    walk.rest()?;
    walk.says("connection-indicator", "Weak connection").await?;
    walk.done("video paused").await?;
    walk.core.engine.weather().set_loss(None);
    walk.until("Sarah sees somebody again", |_| my_picture.is_showing())
        .await?;
    // A small one first. The rest takes its time, which `vibe-media/tests/quality.rs` waits for.
    walk.says("strain", "Reducing video quality").await?;
    walk.click("leave-call").await?;
    walk.shows("open-call").await?;
    walk.until("everything is released", |_| running() == 0)
        .await?;
    let call = hers.call;
    sarah.run(async move { call.leave().await }).await?;
    sarah.leave().await?;
    walk.leave_the_room().await?;
    walk.resize(before).await
}

async fn runs(walk: &mut Walk<'_>, count: usize, what: &str) -> anyhow::Result<()> {
    let waited = walk.until(what, |_| running() == count).await;
    waited.with_context(|| format!("{} devices run", running()))
}

async fn hears(friend: &Friend, ear: &Ear) -> anyhow::Result<()> {
    let ear = ear.clone();
    friend
        .run(async move { ear.goes_on("the voice").await })
        .await
}

async fn sees(friend: &Friend, eye: &Eye) -> anyhow::Result<()> {
    let eye = eye.clone();
    friend
        .run(async move { eye.sees_motion("the camera").await })
        .await
}

/// What a computer has sent to somebody so far.
async fn frames(call: &Call, to: &ParticipantId) -> u64 {
    call.stats(to).await.1.frames
}

async fn stops_sending(walk: &Walk<'_>, call: &Call, to: &ParticipantId) -> anyhow::Result<()> {
    for _ in 0..20 {
        let before = frames(call, to).await;
        walk.pause(500).await;
        if frames(call, to).await == before {
            return Ok(());
        }
    }
    anyhow::bail!("pictures are still sent that nobody sees")
}

async fn sends_again(
    walk: &Walk<'_>,
    call: &Call,
    to: &ParticipantId,
    before: u64,
    when: &str,
) -> anyhow::Result<()> {
    for _ in 0..40 {
        walk.pause(250).await;
        if frames(call, to).await > before + 10 {
            return Ok(());
        }
    }
    anyhow::bail!("the pictures did not come back {when}")
}
