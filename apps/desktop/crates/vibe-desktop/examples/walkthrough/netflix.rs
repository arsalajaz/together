//! Netflix night: the browser is connected with a code, and the app plays and pauses for
//! everyone. Two people stay two people.

use crate::browser::Browser;
use crate::walk::Walk;
use anyhow::{Context as _, ensure};
use gpui::{px, size};
use serde_json::json;
use vibe_desktop::{clipboard, links};

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let before = walk.size()?;
    let sarah = &walk.friend();
    walk.start_a_room().await?;
    walk.is_joined_by(sarah, "Sarah").await?;
    walk.click("watch-netflix").await?;

    // --- Getting ready: the extension -------------------------------------------------------------
    walk.shows("netflix-setup").await?;
    walk.says("step-extension", "not done yet").await?;
    walk.says("netflix-title", "Nothing picked yet").await?;
    ensure!(!walk.has("netflix-play-pause"), "nothing to play");
    walk.click("get-extension").await?;
    let page = links::pretend::opened();
    ensure!(
        page.len() == 1 && page[0].ends_with("/extension"),
        "{page:?}"
    );
    walk.click("show-code").await?;
    walk.shows("pairing-code").await?;
    walk.rest()?;
    walk.done("the code").await?;
    let old = walk.text("pairing-code").context("a code")?;
    walk.click("copy-code").await?;
    walk.says("copy-code", "Copied").await?;
    let copied = walk.cx.update(|cx| clipboard::paste(cx));
    ensure!(copied.as_deref() == Some(&*old), "the code can be pasted");

    // A newer code takes the place of the first.
    walk.click("show-code").await?;
    let shown = old.clone();
    walk.until("a new code", move |walk| {
        walk.text("pairing-code").is_some_and(|code| code != shown)
    })
    .await?;
    let code = walk.text("pairing-code").context("a code")?;
    let browser = Browser::open(walk).await?;
    let refused = browser.pair(old).await?;
    ensure!(
        refused == Err(vibe_protocol::ErrorCode::PairingInvalid),
        "the first code is of no use any more"
    );
    ensure!(browser.pair(code.to_lowercase()).await?.is_ok(), "pairs");
    walk.says("step-extension", "done").await?;
    walk.hides("pairing-code").await?;
    ensure!(people(walk) == 2, "the browser is no third person");
    walk.rest()?;
    walk.done("the browser is connected").await?;

    // --- Getting ready: the player -----------------------------------------------------------------
    walk.click("open-netflix").await?;
    let page = links::pretend::opened();
    ensure!(page == ["https://www.netflix.com/browse"], "{page:?}");
    browser.plays(false, 0.0).await?;
    walk.says("step-netflix", "done").await?;
    walk.says("readiness-0", "Getting ready").await?;
    let film = json!({
        "commandId": "abcdefgh-1", "baseRevision": 0, "mediaId": "netflix:80000001",
        "title": "Simulated Show", "positionSeconds": 3_725.0, "playing": false
    });
    browser.ask("netflix:media:change", film).await?;
    walk.says("netflix-title", "Simulated Show").await?;
    walk.says("netflix-status", "Paused").await?;
    walk.says("netflix-position", "1:02:05").await?;
    browser.plays(true, 40.0).await?;
    walk.hides("netflix-setup").await?;
    walk.shows("netflix-all-set").await?;
    walk.says("netflix-ready-count", "1 of 1 ready").await?;
    walk.says("readiness-0", "In sync").await?;
    walk.says("readiness-1", "Hasn’t opened Netflix yet")
        .await?;
    walk.click("open-netflix").await?;
    let page = links::pretend::opened();
    ensure!(
        page == ["https://www.netflix.com/watch/80000001"],
        "{page:?}"
    );

    // --- For everyone ---------------------------------------------------------------------------------
    walk.click("netflix-play-pause").await?;
    walk.says("netflix-status", "Playing").await?;
    walk.until("the browser would play", |walk| {
        walk.room().is_some_and(|room| room.playback.playing)
    })
    .await?;
    walk.until("the time goes on", |walk| {
        let time = walk.text("netflix-position");
        time.is_some_and(|time| time.as_str() > "1:02:05")
    })
    .await?;
    let at = position(walk);
    walk.click("netflix-ahead").await?;
    walk.until("ahead", |walk| position(walk) > at + 9.0)
        .await?;
    walk.click("netflix-back").await?;
    walk.until("back", |walk| position(walk) < at + 8.0).await?;
    walk.click("netflix-resync").await?;
    walk.shows("notice").await?;
    walk.rest()?;
    walk.done("everyone watches").await?;

    // Somebody’s video is slow, so the others wait.
    walk.pause(2_100).await;
    browser.plays(true, -2_600.0).await?;
    walk.says("readiness-0", "Catching up").await?;
    let slow = json!({ "mediaId": "netflix:80000001" });
    browser.ask("netflix:buffering:start", slow.clone()).await?;
    walk.says("readiness-0", "Loading video").await?;
    walk.says("netflix-status", "Waiting").await?;
    walk.says("netflix-waiting", "Waiting for Arsal").await?;
    walk.done("waiting for somebody").await?;
    browser.ask("netflix:buffering:end", slow).await?;
    walk.says("netflix-status", "Playing").await?;
    // The server passes small changes on every two seconds at most.
    walk.pause(2_100).await;
    browser.plays(true, 0.0).await?;
    walk.says("readiness-0", "In sync").await?;

    // --- With a call -------------------------------------------------------------------------------------
    walk.click("open-call").await?;
    walk.click("join-call").await?;
    walk.shows("leave-call").await?;
    let talking = sarah.talk(700.0).await?;
    walk.shows("face-0").await?;
    walk.are_apart("face-0", "netflix")?;
    walk.are_apart("netflix", "leave-call")?;
    walk.click("netflix-play-pause").await?;
    walk.says("netflix-status", "Paused").await?;
    walk.rest()?;
    walk.done("with a call").await?;
    walk.resize(size(px(520.0), px(640.0))).await?;
    walk.are_apart("netflix", "leave-call")?;
    walk.click("netflix-play-pause").await?;
    walk.says("netflix-status", "Playing").await?;
    walk.done("in a narrow window").await?;
    walk.resize(before).await?;
    let call = talking.call;
    sarah.run(async move { call.leave().await }).await?;
    walk.click("leave-call").await?;
    walk.hides("leave-call").await?;

    // --- Only the host -------------------------------------------------------------------------------------
    let she = sarah.client.participant_id().context("in the room")?;
    walk.ask("room:owner:transfer", json!({ "participantId": she }))
        .await?;
    let settings = json!({ "settings": { "hostOnlyControls": true } });
    walk.shows("netflix-play-pause").await?;
    sarah.ask("room:settings:update", settings).await?;
    walk.hides("netflix-play-pause").await?;
    walk.shows("why-not-play").await?;
    ensure!(!walk.has("dock-play-pause"), "nor in the dock");
    walk.rest()?;
    walk.done("only the host plays").await?;
    let settings = json!({ "settings": { "hostOnlyControls": false } });
    sarah.ask("room:settings:update", settings).await?;
    walk.shows("netflix-play-pause").await?;

    // --- Disconnected, and connected again -----------------------------------------------------------------
    walk.click("disconnect-extension").await?;
    walk.shows("netflix-setup").await?;
    walk.says("step-extension", "not done yet").await?;
    let gone = browser.companion.clone();
    walk.until("the browser is told", |_| gone.is_gone())
        .await?;
    ensure!(people(walk) == 2, "both are still here");
    let browser = Browser::open(walk).await?;
    walk.click("show-code").await?;
    walk.shows("pairing-code").await?;
    let code = walk.text("pairing-code").context("a code")?;
    ensure!(browser.pair(code).await?.is_ok(), "pairs again");
    walk.says("step-extension", "done").await?;
    // Its own way out leaves the person in the room as well.
    browser.has_no_player().await?;
    walk.says("step-netflix", "not done yet").await?;
    browser.ask("pairing:end", json!({})).await?;
    walk.says("step-extension", "not done yet").await?;
    ensure!(people(walk) == 2, "both are still here");

    // --- Back to shared screens ------------------------------------------------------------------------------
    walk.click("return-to-screen").await?;
    walk.hides("netflix").await?;
    walk.shows("share-screen").await?;
    let share = sarah.share().await?;
    walk.shows("film").await?;
    share.stop(vibe_media::ShareEnd::Stopped);
    walk.hides("film").await?;
    walk.leave_the_room().await?;
    sarah.leave().await
}

fn people(walk: &Walk<'_>) -> usize {
    walk.room().map_or(0, |room| room.participants.len())
}

fn position(walk: &Walk<'_>) -> f64 {
    let now = walk.core.client.server_now();
    walk.room().map_or(0.0, |room| room.playback.position(now))
}
