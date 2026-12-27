//! A call of three: everybody connected to everybody, or over a call server that is away at
//! first. And back to two.

use crate::walk::{Friend, Talking, Walk};
use anyhow::{Context as _, ensure};
use serde_json::json;
use vibe_desktop::preferences::choose;
use vibe_protocol::ParticipantId;

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let (sarah, li) = (&walk.friend(), &walk.friend());
    walk.start_a_room().await?;
    let settings = json!({ "settings": { "maxParticipants": 3 } });
    walk.ask("room:settings:update", settings).await?;
    walk.is_joined_by(sarah, "Sarah").await?;
    walk.is_joined_by(li, "李").await?;
    let me = walk.core.client.participant_id().context("in the room")?;
    let [her_id, his_id] = [sarah, li].map(|friend| friend.client.participant_id());
    let (her_id, his_id) = (her_id.context("in it")?, his_id.context("in it")?);

    // --- Two ------------------------------------------------------------------------------------
    walk.click("open-call").await?;
    walk.click("toggle-camera").await?;
    walk.click("join-call").await?;
    walk.shows("leave-call").await?;
    let hers = sarah.talk(700.0).await?;
    walk.cx
        .update(|cx| choose(cx, |now| now.connection_details = true));
    walk.click("toggle-people").await?;
    walk.says("diagnostics", "Call: peer to peer · 1 other")
        .await?;
    walk.says("diagnostics", "video 640 × 360").await?;
    meets(sarah, &hers, &me, None).await?;

    // --- Three ----------------------------------------------------------------------------------
    // Muted from here on, over every change.
    walk.click("toggle-microphone").await?;
    let served = walk.call_server.is_some();
    if let Some(calls) = &mut walk.call_server {
        calls.kill();
    }
    let his = li.talk(1_100.0).await?;
    if served {
        walk.click("toggle-people").await?;
        walk.says("no-call-server", "Trying again").await?;
        walk.rest()?;
        walk.done("no call server").await?;
        // Whoever was there still is.
        meets(sarah, &hers, &me, None).await?;
        if let Some(calls) = &mut walk.call_server {
            calls.restart();
        }
        walk.hides("no-call-server").await?;
        walk.click("toggle-people").await?;
    }
    let way = if served {
        "Call: over the call server · 2 others"
    } else {
        "Call: peer to peer · 2 others"
    };
    walk.says("diagnostics", way).await?;
    walk.says("diagnostics", "Receiving 2: ").await?;
    walk.until("both pictures arrive", |walk| {
        let text = walk.text("diagnostics").unwrap_or_default();
        text.matches("video 640 × 360").count() >= 2
    })
    .await?;
    for id in ["face-0", "face-1", "my-face-0"] {
        walk.shows(id).await?;
    }
    meets(sarah, &hers, &me, Some(&his_id)).await?;
    meets(li, &his, &me, Some(&her_id)).await?;
    walk.rest()?;
    walk.done("three people").await?;
    let muted = |walk: &Walk<'_>| {
        let room = walk.room();
        room.is_some_and(|room| room.call.member(&me).is_some_and(|m| !m.audio))
    };
    ensure!(muted(walk), "still muted");
    ensure!(
        his.others.of_id(&me).1.loudness() < 0.001,
        "李 hears somebody who is muted"
    );
    walk.click("toggle-microphone").await?;
    let hears = his.others.of_id(&me).1;
    walk.until("李 hears Arsal", |_| hears.loudness() > 0.01)
        .await?;

    // --- And two again --------------------------------------------------------------------------
    let call = his.call;
    li.run(async move { call.leave().await }).await?;
    walk.hides("face-1").await?;
    ensure!(li.running.running() == 0, "李’s devices are released");
    if served {
        // The server waits a moment, in case somebody else comes.
        walk.says("diagnostics", "Call: over the call server · 1 other")
            .await?;
        walk.pause(10_000).await;
    }
    walk.says("diagnostics", "Call: peer to peer · 1 other")
        .await?;
    meets(sarah, &hers, &me, None).await?;
    walk.done("two again").await?;

    let call = hers.call;
    sarah.run(async move { call.leave().await }).await?;
    sarah.leave().await?;
    li.leave().await?;
    walk.click("toggle-people").await?;
    walk.leave_the_room().await
}

/// A friend sees the person in front of the window move, and the other friend too.
async fn meets(
    friend: &Friend,
    talking: &Talking,
    me: &ParticipantId,
    other: Option<&ParticipantId>,
) -> anyhow::Result<()> {
    for id in [Some(me), other].into_iter().flatten() {
        let (face, _) = talking.others.of_id(id);
        friend
            .run(async move { face.sees_motion("a friend sees the others").await })
            .await?;
    }
    Ok(())
}
