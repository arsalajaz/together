//! How the connection is, for everybody, and the numbers for whoever asks for them.

use crate::common;
use crate::walk::{Friend, Walk};
use anyhow::{Context as _, ensure};
use vibe_desktop::clipboard;
use vibe_media::{ShareEnd, Viewer};

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let (sarah, li) = (&walk.friend(), &walk.friend());
    walk.start_a_room().await?;
    walk.is_joined_by(sarah, "Sarah").await?;
    walk.ask(
        "room:settings:update",
        serde_json::json!({ "settings": { "maxParticipants": 3 } }),
    )
    .await?;
    walk.is_joined_by(li, "李").await?;
    walk.says("connection-indicator", "Great connection")
        .await?;

    // --- Watching -------------------------------------------------------------------------------
    let film = sarah.share().await?;
    walk.click("toggle-film-details").await?;
    walk.says("film-details", "1280 × 720").await?;
    walk.says("film-details", "Connection: Direct").await?;
    walk.says("film-details", "/ opus").await?;
    walk.rest()?;
    walk.done("details of the film").await?;
    walk.click("toggle-film-details").await?;
    walk.hides("film-details").await?;

    // --- The numbers, once they are wanted ------------------------------------------------------
    walk.click("toggle-people").await?;
    walk.shows("person-0").await?;
    ensure!(!walk.has("diagnostics"), "only for whoever wants them");
    walk.click("room-menu").await?;
    walk.click("menu-settings").await?;
    walk.click("settings-tab-2").await?;
    walk.click("setting-connection-details").await?;
    walk.click("close-sheet").await?;
    walk.says("diagnostics", "Room: connected").await?;
    walk.says("diagnostics", "Screen: watching · connected")
        .await?;
    walk.says("diagnostics", "Resolution: 1280 × 720").await?;
    walk.rest()?;
    walk.done("diagnostics while watching").await?;
    film.stop(ShareEnd::Stopped);
    walk.says("diagnostics", "Screen: nothing shared").await?;

    // --- Sharing with two people, in a call with one of them ------------------------------------
    walk.click("share").await?;
    walk.click("share-window").await?;
    walk.shows("stop-sharing").await?;
    let _sarah_watches = watch(sarah).await?;
    let li_watches = watch(li).await?;
    walk.click("open-call").await?;
    walk.click("join-call").await?;
    walk.shows("leave-call").await?;
    let talking = sarah.talk(700.0).await?;
    walk.says("diagnostics", "Screen: sharing with 2").await?;
    walk.says("diagnostics", "Viewer 2: Watching · 1").await?;
    walk.says("diagnostics", "Call: peer to peer · 1 other")
        .await?;
    walk.says("diagnostics", "Receiving 1: direct").await?;
    walk.says("connection-indicator", "connection").await?;
    walk.rest()?;
    walk.done("diagnostics while sharing").await?;
    // By name for the person who shares, because they know whom to ask about it.
    // In a narrow window the panel is over the button.
    walk.click("toggle-people").await?;
    walk.click("stream-settings").await?;
    walk.says("viewer-0", "Sarah: Watching Now 1").await?;
    walk.says("viewer-1", "李: Watching Now 1").await?;
    walk.click("close-sheet").await?;
    walk.click("toggle-people").await?;

    // --- A copy for whoever helps -----------------------------------------------------------------
    walk.click("copy-diagnostics").await?;
    let report = clipboard::pretend::paste().context("copied")?;
    ensure!(report.starts_with("Vibe diagnostics"), "{report}");
    for wanted in ["Viewer 2: ", "Receiving 1: ", "Server round trip: "] {
        ensure!(report.contains(wanted), "no {wanted} in {report}");
    }
    names_nobody(walk, &report)?;

    // --- Somebody cannot be reached any more --------------------------------------------------------
    drop(li_watches);
    li.leave().await?;
    walk.says("diagnostics", "Screen: sharing with 1").await?;
    walk.core.client.interrupt();
    walk.says("connection-indicator", "Reconnecting").await?;
    walk.done("reconnecting").await?;
    walk.says("connection-indicator", "Great connection")
        .await?;

    let call = talking.call;
    sarah.run(async move { call.leave().await }).await?;
    sarah.leave().await?;
    walk.click("toggle-people").await?;
    walk.leave_the_room().await
}

async fn watch(friend: &Friend) -> anyhow::Result<Viewer> {
    let (engine, client) = (friend.engine.clone(), friend.client.clone());
    let watching = friend.run(async move {
        let (viewer, eye, _) = common::watch(&engine, &client).await;
        eye.sees_motion("the share arrives").await;
        viewer
    });
    watching.await
}

/// Nothing in it says who was in which room, or where they are.
fn names_nobody(walk: &Walk<'_>, report: &str) -> anyhow::Result<()> {
    let room = walk.room().context("in a room")?;
    let mut secrets = vec![
        room.id.as_str().to_owned(),
        walk.server.server_url.to_string(),
    ];
    for person in &room.participants {
        secrets.extend([person.id.as_str().to_owned(), person.display_name.clone()]);
    }
    let sessions = [&room.screen.session_id, &room.call.session_id];
    secrets.extend(
        sessions
            .into_iter()
            .flatten()
            .map(|id| id.as_str().to_owned()),
    );
    ensure!(secrets.len() >= 10, "{} things to look for", secrets.len());
    for secret in secrets {
        ensure!(
            !secret.is_empty() && !report.contains(&secret),
            "{secret} is in {report}"
        );
    }
    for word in report.split_whitespace() {
        let parts = word.split(['.', ':']);
        let numbers = parts.filter(|part| part.parse::<u8>().is_ok()).count();
        ensure!(numbers < 4, "an address: {word}");
    }
    Ok(())
}
