//! Three people, and everything the host and the presenter can do about each other.

use crate::walk::Walk;
use anyhow::{Context as _, ensure};
use serde_json::json;
use vibe_desktop::devices::synthetic;
use vibe_protocol::ParticipantId;

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let (eva, li) = (&walk.friend(), &walk.friend());
    walk.start_a_room().await?;
    let me = walk.core.client.participant_id().context("in the room")?;

    // --- The panel, by mouse and by keyboard --------------------------------------------------
    walk.click("toggle-people").await?;
    walk.shows("person-0").await?;
    ensure!(!walk.has("person-0-actions"), "nothing to do about oneself");
    walk.press("escape").await?;
    walk.hides("person-0").await?;
    // The keyboard is back on the button that opened it.
    walk.press("enter").await?;
    walk.shows("person-0").await?;
    // One panel at a time, in the same place.
    walk.click("toggle-chat").await?;
    walk.shows("close-chat").await?;
    ensure!(!walk.has("person-0"), "chat takes the place of the people");
    walk.click("close-chat").await?;

    // A name that starts with a letter of two bytes used to end the app here.
    walk.is_joined_by(eva, "Éva").await?;
    walk.rest()?;
    walk.done("Éva is here").await?;
    ensure!(walk.title() == "Arsal & Éva’s room", "{}", walk.title());
    walk.ask(
        "room:settings:update",
        json!({ "settings": { "maxParticipants": 3 } }),
    )
    .await?;
    walk.is_joined_by(li, "李").await?;
    let eva_id = eva.client.participant_id().context("in the room")?;
    let li_id = li.client.participant_id().context("in the room")?;

    // --- Passing the screen on, to a person of one's choice ------------------------------------
    walk.click("share").await?;
    walk.click("share-window").await?;
    walk.shows("stop-sharing").await?;
    walk.click("choose-next").await?;
    walk.click("person-2-actions").await?;
    walk.shows("person-2-ask").await?;
    walk.rest()?;
    walk.done("who shares next").await?;
    walk.click("person-2-ask").await?;
    walk.hides("stop-sharing").await?;
    walk.until("李 is asked to share", |walk| {
        walk.room()
            .is_some_and(|room| room.screen.invited_presenter_id.as_ref() == Some(&li_id))
    })
    .await?;
    walk.until("the capture is released", |_| synthetic::running() == 0)
        .await?;
    let film = li.share().await?;
    walk.shows("toggle-film-sound").await?;
    walk.click("person-2-actions").await?;
    walk.shows("person-2-remove").await?;
    ensure!(!walk.has("person-2-ask"), "李 shares already");
    walk.done("the host and a presenter").await?;
    // The host may ask somebody else. That ends the share.
    walk.click("person-1-actions").await?;
    walk.click("person-1-ask").await?;
    walk.hides("toggle-film-sound").await?;
    drop(film);

    // --- Another host, and back ------------------------------------------------------------------
    walk.click("person-1-actions").await?;
    walk.click("person-1-host").await?;
    walk.until("Éva is the host", |walk| is_host(walk, &eva_id))
        .await?;
    ensure!(walk.title() == "Éva’s room", "{}", walk.title());
    walk.click("person-2-actions").await?;
    walk.shows("person-2-ask").await?;
    ensure!(
        !walk.has("person-2-host") && !walk.has("person-2-remove"),
        "only the host has these"
    );
    walk.done("a guest among the people").await?;
    eva.ask("room:owner:transfer", json!({ "participantId": me }))
        .await?;
    walk.until("Arsal is the host again", |walk| is_host(walk, &me))
        .await?;
    // The same row was open all the time, and has what the new role allows.
    walk.shows("person-2-remove").await?;
    li.leave().await?;
    walk.hides("person-2").await?;
    ensure!(!walk.has("person-2-remove"), "nobody is left to remove");
    walk.click("close-people").await?;

    // --- Removing somebody ends their part in the call ----------------------------------------------
    walk.click("open-call").await?;
    walk.click("toggle-camera").await?;
    walk.click("join-call").await?;
    walk.shows("leave-call").await?;
    let talking = eva.talk(700.0).await?;
    walk.shows("face-0").await?;
    walk.click("toggle-people").await?;
    walk.click("person-1-actions").await?;
    walk.click("person-1-remove").await?;
    walk.hides("face-0").await?;
    walk.hides("person-1").await?;
    let gone = eva.client.clone();
    walk.until("Éva is out", |_| gone.room().is_none()).await?;
    drop(talking);
    ensure!(walk.has("leave-call"), "Arsal’s call goes on");
    walk.click("close-people").await?;

    // --- Being removed releases everything ------------------------------------------------------------
    walk.is_joined_by(li, "李").await?;
    walk.click("share").await?;
    walk.click("share-window").await?;
    walk.shows("stop-sharing").await?;
    // A camera, a voice, and a share with its sound.
    ensure!(synthetic::running() == 4, "{}", synthetic::running());
    let li_id = li.client.participant_id().context("in the room")?;
    walk.ask("room:owner:transfer", json!({ "participantId": li_id }))
        .await?;
    li.ask("participant:remove", json!({ "participantId": me }))
        .await?;
    walk.shows("create-room").await?;
    walk.until("every device is released", |_| synthetic::running() == 0)
        .await?;
    walk.done("removed").await?;
    li.leave().await
}

fn is_host(walk: &Walk<'_>, id: &ParticipantId) -> bool {
    walk.room()
        .is_some_and(|room| room.owner_id.as_ref() == Some(id))
}
