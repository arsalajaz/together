//! The person's own settings, the room's, and what is still there afterwards.

use crate::walk::Walk;
use anyhow::{Context as _, ensure};
use serde_json::json;
use vibe_client::ConnectionStatus;
use vibe_desktop::preferences::{Appearance, Preferences, choose, preferences};
use vibe_desktop::theme::theme;
use vibe_protocol::ErrorCode;
use vibe_protocol::room::{RoomSettings, ViewingMode};

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let (sarah, sam) = (&walk.friend(), &walk.friend());
    let before = choices(walk);
    walk.start_a_room().await?;
    walk.is_joined_by(sarah, "Sarah").await?;

    // --- One's own ------------------------------------------------------------------------------
    walk.click("room-menu").await?;
    walk.shows("menu-settings").await?;
    walk.press("escape").await?;
    walk.hides("menu-settings").await?;
    walk.press("enter").await?;
    walk.shows("menu-settings").await?;
    // The first one is what else the room could watch.
    walk.press("down").await?;
    walk.press("down").await?;
    walk.press("enter").await?;
    walk.click("settings-name").await?;
    walk.press("secondary-a").await?;
    walk.write("arsal the 2nd").await?;
    walk.click("save-name").await?;
    let friend = sarah.client.clone();
    walk.until("Sarah reads the new name", |_| {
        friend.room().is_some_and(|room| {
            let names = room.participants.iter().map(|p| p.display_name.as_str());
            names.into_iter().any(|name| name == "arsal the 2nd")
        })
    })
    .await?;
    walk.until("the name is kept", |walk| {
        choices(walk).display_name == "arsal the 2nd"
    })
    .await?;
    let dark = walk.cx.update(|cx| theme(cx).dark);
    // Match my device, light, dark.
    walk.click(if dark { "appearance-1" } else { "appearance-2" })
        .await?;
    ensure!(walk.cx.update(|cx| theme(cx).dark) != dark, "other colours");
    walk.rest()?;
    walk.done("my settings").await?;
    walk.click(if dark { "appearance-2" } else { "appearance-1" })
        .await?;
    ensure!(walk.cx.update(|cx| theme(cx).dark) == dark, "and back");

    // --- The room's ---------------------------------------------------------------------------------
    walk.click("settings-tab-1").await?;
    walk.shows("setting-lock").await?;
    walk.rest()?;
    walk.done("room settings").await?;
    walk.click("setting-lock").await?;
    walk.until("the room is locked", |walk| settings(walk).locked)
        .await?;
    walk.shows("room-locked").await?;
    let room = walk.room().context("in a room")?.id.clone();
    let (client, id) = (sam.client.clone(), room.clone());
    let refused = sam
        .run(async move { client.join(&id, "Sam").await })
        .await?;
    ensure!(
        refused.as_ref().err().map(|error| error.code) == Some(ErrorCode::RoomLocked),
        "nobody new comes in: {refused:?}"
    );
    // Whoever is in the room keeps their place through an interruption.
    let friend = sarah.client.clone();
    let _tokio = walk.core.runtime.enter();
    friend.interrupt();
    drop(_tokio);
    walk.until("Sarah’s connection breaks", |_| {
        friend.status() != ConnectionStatus::Connected
    })
    .await?;
    walk.until("Sarah is back in the locked room", |_| {
        friend.status() == ConnectionStatus::Connected && friend.room().is_some()
    })
    .await?;
    walk.click("setting-lock").await?;
    walk.until("the room is open", |walk| !settings(walk).locked)
        .await?;

    // Two, three, four…
    walk.click("room-size-1").await?;
    walk.until("the room is larger", |walk| {
        settings(walk).max_participants == 3
    })
    .await?;
    walk.is_joined_by(sam, "Sam").await?;
    walk.click("room-size-0").await?;
    walk.pause(300).await;
    ensure!(
        settings(walk).max_participants == 3,
        "three people do not fit in a room for two"
    );
    for (control, field) in [
        ("setting-host-only", (|s| s.host_only_controls) as Field),
        ("setting-buffering", |s| !s.sync_buffering),
        ("setting-auto-sync", |s| !s.auto_sync),
    ] {
        walk.click(control).await?;
        walk.until(control, |walk| field(&settings(walk))).await?;
    }
    walk.done("room settings changed").await?;

    // --- Whoever is not the host cannot ----------------------------------------------------------------
    for (event, payload) in [
        ("room:lock", json!({ "locked": true })),
        (
            "room:settings:update",
            json!({ "settings": { "autoSync": true } }),
        ),
        ("room:mode:change", json!({ "mode": ViewingMode::Netflix })),
    ] {
        ensure!(
            sarah.ask(event, payload).await.is_err(),
            "{event} by a guest"
        );
    }
    let she = sarah.client.participant_id().context("in the room")?;
    walk.ask("room:owner:transfer", json!({ "participantId": she }))
        .await?;
    // The form of the room turns into one's own while it is open.
    walk.hides("setting-lock").await?;
    walk.shows("settings-name").await?;
    // One's own and "Advanced".
    ensure!(!walk.has("settings-tab-2"), "no room settings for a guest");
    walk.done("not the host any more").await?;
    walk.press("escape").await?;

    // --- The next room -------------------------------------------------------------------------------------
    walk.leave_the_room().await?;
    walk.rest()?;
    walk.done("first screen with the new name").await?;
    walk.click("create-room").await?;
    walk.shows("invite-someone").await?;
    let room = walk.room().context("in a room")?;
    ensure!(
        room.participants[0].display_name == "arsal the 2nd",
        "the name stays"
    );
    walk.leave_the_room().await?;
    // The other chapters expect the first name.
    walk.cx.update(|cx| choose(cx, |now| *now = before.clone()));
    ensure!(
        before.appearance != Appearance::System,
        "chosen for the pictures"
    );
    sarah.leave().await?;
    sam.leave().await
}

type Field = fn(&RoomSettings) -> bool;

fn choices(walk: &Walk<'_>) -> Preferences {
    walk.cx.update(|cx| preferences(cx).clone())
}

fn settings(walk: &Walk<'_>) -> RoomSettings {
    walk.room().expect("in the room").settings.clone()
}
