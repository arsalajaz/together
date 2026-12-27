//! An evening for two, from the first screen to leaving.

use crate::common;
use crate::walk::Walk;
use anyhow::{Context as _, ensure};
use common::{Eye, Others};
use vibe_media::ShareEnd;

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let friend = &walk.friend();
    // --- The first screen -------------------------------------------------------------------
    walk.done("first screen").await?;
    walk.press("enter").await?;
    ensure!(walk.room().is_none(), "a room without a name");
    walk.write("Arsal").await?;
    walk.press("tab").await?;
    // The next control is the button that starts a room, then comes the invitation.
    walk.press("tab").await?;
    walk.write("not a link").await?;
    walk.press("enter").await?;
    walk.done("not an invitation").await?;
    ensure!(walk.room().is_none(), "joined with a wrong link");
    walk.named = true;
    walk.click("create-room").await?;
    walk.shows("invite-someone").await?;
    walk.rest()?;
    walk.done("alone in the room").await?;

    // --- Somebody comes ---------------------------------------------------------------------
    walk.is_joined_by(friend, "Sarah").await?;
    walk.done("together").await?;

    // --- Sharing ----------------------------------------------------------------------------
    walk.click("share-screen").await?;
    walk.shows("share-window").await?;
    walk.rest()?;
    walk.done("what to share").await?;
    walk.click("share-window").await?;
    walk.shows("stop-sharing").await?;
    let (engine, client) = (friend.engine.clone(), friend.client.clone());
    let (viewer, eye, ear) = friend
        .run(async move {
            let watching = common::watch(&engine, &client).await;
            watching.1.sees_motion("Sarah sees the share").await;
            watching.2.hears(440.0, "Sarah hears the share").await;
            watching
        })
        .await?;
    walk.rest()?;
    // What the card says, once Sarah's computer has confirmed the connection.
    walk.pause(1_200).await;
    walk.done("sharing").await?;
    walk.click("toggle-shared-sound").await?;
    let listening = ear.clone();
    friend
        .run(async move { listening.stops_hearing(440.0, "the sound pauses").await })
        .await?;

    // --- Sarah's turn -----------------------------------------------------------------------
    walk.click("hand-over").await?;
    walk.hides("stop-sharing").await?;
    walk.until("Sarah is invited to share", |walk| {
        walk.room()
            .is_some_and(|room| room.screen.invited_presenter_id.is_some())
    })
    .await?;
    drop(viewer);
    ensure!(!eye.is_showing(), "Sarah still sees a picture");
    let film = friend.share().await?;
    walk.shows("toggle-film-sound").await?;
    walk.done("watching").await?;
    // Until the notice is gone, and three seconds without a hand on the mouse.
    walk.pause(9_800).await;
    walk.done("watching without controls").await?;

    // --- Chat -------------------------------------------------------------------------------
    walk.click("toggle-chat").await?;
    friend.say("this is my favourite part").await?;
    walk.write("mine too").await?;
    walk.press("enter").await?;
    walk.until("both messages arrived", |walk| {
        walk.core.client.chat().len() == 2
    })
    .await?;
    let texts: Vec<String> = friend.client.chat().into_iter().map(|m| m.text).collect();
    ensure!(
        texts.contains(&"mine too".to_owned()),
        "Sarah reads {texts:?}"
    );
    // The field keeps the keyboard while others write and the room changes.
    walk.write("half a sen").await?;
    friend.say("shall we call?").await?;
    walk.write("tence").await?;
    walk.done("chat").await?;
    walk.press("enter").await?;
    walk.until("the sentence arrived whole", |walk| {
        let chat = walk.core.client.chat();
        chat.last().is_some_and(|m| m.text == "half a sentence")
    })
    .await?;

    // --- The call ---------------------------------------------------------------------------
    walk.click("open-call").await?;
    walk.shows("join-call").await?;
    ensure!(
        friend.running.running() == 1,
        "nothing of the friend's runs before the call"
    );
    walk.done("before the call").await?;
    walk.click("toggle-camera").await?;
    walk.pause(700).await;
    walk.done("before the call with camera").await?;
    walk.click("join-call").await?;
    walk.shows("leave-call").await?;
    let me = walk.core.client.participant_id().context("in the room")?;
    let (engine, client) = (friend.engine.clone(), friend.client.clone());
    let running = friend.running.clone();
    let (call, _others, face, voice) = friend
        .run(async move {
            let microphone = common::microphone(&engine, &running, 700.0);
            let camera = common::camera(&engine, &running);
            let (call, others): (_, Others) =
                common::join(&engine, &client, Some(microphone), Some(camera)).await;
            let (face, voice) = others.of_id(&me);
            face.sees_motion("Sarah sees Arsal").await;
            (call, others, face, voice)
        })
        .await?;
    ensure!(voice.loudness() < 1.0, "the voice is not distorted");
    walk.pause(1_000).await;
    walk.done("film and call").await?;
    walk.press("secondary-e").await?;
    {
        let face: Eye = face.clone();
        walk.until("the camera goes off for Sarah", |_| !face.is_showing())
            .await?;
    }
    walk.done("camera off").await?;
    walk.click("toggle-camera").await?;
    walk.until("the camera is back for Sarah", |_| face.is_showing())
        .await?;

    // --- An interruption --------------------------------------------------------------------
    walk.core.client.interrupt();
    walk.done("interrupted").await?;
    walk.until("back in the room", |walk| {
        walk.core.client.status() == vibe_client::ConnectionStatus::Connected
    })
    .await?;

    // --- The film ends, the talk goes on ------------------------------------------------------
    film.stop(ShareEnd::Stopped);
    walk.hides("toggle-film-sound").await?;
    walk.done("only the call").await?;

    // --- Leaving ----------------------------------------------------------------------------
    walk.click("leave-room").await?;
    walk.shows("confirm-leave").await?;
    walk.done("leave the room").await?;
    walk.press("escape").await?;
    walk.hides("confirm-leave").await?;
    ensure!(walk.room().is_some(), "Escape must not leave");
    walk.click("leave-room").await?;
    walk.click("confirm-leave").await?;
    walk.shows("create-room").await?;
    ensure!(walk.room().is_none(), "the session is forgotten");
    ensure!(
        walk.core.client.participant_id().is_none(),
        "no identity left"
    );
    let client = friend.client.clone();
    walk.until("Sarah is alone", |_| {
        client
            .room()
            .is_some_and(|room| room.participants.len() == 1)
    })
    .await?;
    walk.done("first screen again").await?;
    friend.run(async move { call.leave().await }).await?;
    let client = friend.client.clone();
    friend.run(async move { client.leave().await }).await?;
    ensure!(
        friend.running.running() == 0,
        "Sarah’s devices are released"
    );
    Ok(())
}
