//! Coming in with an invitation, sending one, and news while the chat is closed.

use crate::common;
use crate::walk::{Friend, Walk};
use anyhow::{Context as _, ensure};
use serde_json::json;
use vibe_client::ConnectionStatus;
use vibe_desktop::clipboard::pretend;
use vibe_protocol::invite::invite_link;

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let (sarah, eva) = (&walk.friend(), &walk.friend());

    // --- Before joining -------------------------------------------------------------------------
    let client = sarah.client.clone();
    sarah
        .run(async move { client.create("Sarah").await })
        .await??;
    let room = sarah.client.room().context("Sarah is in a room")?;
    let link = invite_link(&walk.server.web_url, &room.id);
    let (engine, client, running) = (
        sarah.engine.clone(),
        sarah.client.clone(),
        sarah.running.clone(),
    );
    let (call, others) = sarah
        .run(async move {
            let microphone = common::microphone(&engine, &running, 700.0);
            common::join(&engine, &client, Some(microphone), None).await
        })
        .await?;
    pretend::hold(&link, true);
    walk.click("name").await?;
    walk.press("secondary-a").await?;
    walk.write("Arsal").await?;
    walk.named = true;
    walk.click("invitation").await?;
    walk.press("secondary-v").await?;
    walk.says("room-preview", "Sarah’s room · 1 of 2 here · 1 in the call")
        .await?;
    ensure!(!walk.has("look-again"), "this is fresh");
    walk.rest()?;
    walk.done("a call is on").await?;

    // Locked between the look and the answer.
    sarah.ask("room:lock", json!({ "locked": true })).await?;
    walk.click("join-room").await?;
    walk.says("join-problem", "locked").await?;
    walk.says("room-preview", "locked").await?;
    walk.rest()?;
    walk.done("the room is locked").await?;
    sarah.ask("room:lock", json!({ "locked": false })).await?;
    walk.click("look-again").await?;
    walk.hides("join-problem").await?;
    walk.until("it is open again", |walk| {
        walk.text("room-preview")
            .is_some_and(|text| !text.contains("locked"))
    })
    .await?;
    ensure!(!walk.has("look-again"), "nothing to check again");

    // Full, and then not any more.
    let (client, id) = (eva.client.clone(), room.id.clone());
    eva.run(async move { client.join(&id, "Éva").await })
        .await??;
    walk.pause(4_000).await;
    walk.says("room-preview", "Earlier").await?;
    walk.done("an old look at the room").await?;
    walk.click("look-again").await?;
    walk.says("room-preview", "2 of 2 here · full").await?;
    walk.shows("look-again").await?;
    eva.leave().await?;
    walk.click("look-again").await?;
    walk.says("room-preview", "1 of 2 here").await?;

    // --- In the room -------------------------------------------------------------------------------
    walk.click("join-room").await?;
    walk.shows("open-call").await?;
    // The call was there before: nothing announces it.
    walk.stays_without("call-notice").await?;
    walk.click("invite").await?;
    walk.says("invite-state", "The room is full: 2 of 2")
        .await?;
    ensure!(
        !walk.has("open-room-settings"),
        "the room’s settings are the host’s"
    );
    walk.click("close-sheet").await?;

    // --- Chat while it is closed ---------------------------------------------------------------------
    walk.click("toggle-chat").await?;
    walk.write("half a sen").await?;
    walk.click("close-chat").await?;
    sarah.say("look at this").await?;
    walk.says("chat-notice", "Sarah: look at this").await?;
    sarah.say("and at that").await?;
    walk.says("chat-notice", "Sarah: and at that").await?;
    walk.says("unread", "2").await?;
    walk.rest()?;
    walk.done("a message while the chat is closed").await?;
    walk.click("reply").await?;
    walk.hides("chat-notice").await?;
    walk.says("unread", "0").await?;
    // The keyboard is in the field, and what was written before is still there.
    walk.write("tence").await?;
    walk.done("what was begun is still there").await?;
    walk.press("enter").await?;
    walk.until("the sentence arrived whole", |walk| {
        let chat = walk.core.client.chat();
        chat.last().is_some_and(|m| m.text == "half a sentence")
    })
    .await?;
    sarah.say("this one is read at once").await?;
    walk.stays_without("chat-notice").await?;
    walk.click("close-chat").await?;

    // --- A call that begins --------------------------------------------------------------------------
    sarah.run(async move { call.leave().await }).await?;
    drop(others);
    let begun = sarah.talk(700.0).await?;
    walk.says("call-notice", "Sarah started a call").await?;
    walk.rest()?;
    walk.done("a call begins").await?;
    // Over before anybody answered.
    let call = begun.call;
    sarah.run(async move { call.leave().await }).await?;
    walk.hides("call-notice").await?;
    let begun = sarah.talk(700.0).await?;
    walk.click("join-new-call").await?;
    walk.shows("join-call").await?;
    ensure!(!walk.has("call-notice"), "it is answered");
    ensure!(!walk.has("leave-call"), "nobody joins by accident");
    walk.click("close-sheet").await?;

    // --- A reconnect brings all of it again, and nothing of it is news --------------------------------
    walk.click("dismiss-notice").await.ok();
    walk.core.client.interrupt();
    walk.until("the connection is lost", |walk| {
        walk.core.client.status() != ConnectionStatus::Connected
    })
    .await?;
    sarah.say("are you there?").await?;
    walk.until("back in the room", |walk| {
        walk.core.client.status() == ConnectionStatus::Connected
    })
    .await?;
    // Written in the meantime: that is.
    walk.says("chat-notice", "Sarah: are you there?").await?;
    walk.says("unread", "1").await?;
    ensure!(!walk.has("call-notice"), "the call was there before");
    walk.click("dismiss-chat-notice").await?;
    walk.core.client.interrupt();
    walk.until("back in the room", |walk| {
        walk.core.client.status() == ConnectionStatus::Connected
    })
    .await?;
    walk.stays_without("chat-notice").await?;
    walk.stays_without("call-notice").await?;
    walk.says("unread", "1").await?;
    let call = begun.call;
    sarah.run(async move { call.leave().await }).await?;
    walk.leave_the_room().await?;
    sarah.leave().await?;

    host(walk, eva).await
}

/// The invitation, for somebody who can do something about it.
async fn host(walk: &mut Walk<'_>, guest: &Friend) -> anyhow::Result<()> {
    walk.start_a_room().await?;
    let room = walk.room().context("in a room")?.id.clone();
    let link = invite_link(&walk.server.web_url, &room);

    // One click copies, and shows what was copied.
    pretend::hold("something else", true);
    walk.click("invite").await?;
    walk.shows("invitation-link").await?;
    ensure!(
        pretend::paste().as_ref() == Some(&link),
        "the link is copied"
    );
    walk.rest()?;
    walk.done("invite someone").await?;
    #[cfg(target_os = "macos")]
    system_list(walk).await?;
    // The field gives the whole link, and takes nothing.
    pretend::hold("something else", true);
    walk.click("invitation-link").await?;
    walk.write("x").await?;
    walk.press("secondary-c").await?;
    ensure!(pretend::paste().as_ref() == Some(&link), "copied by hand");
    walk.press("escape").await?;
    walk.hides("invitation-link").await?;

    // The shortcut needs no look at it, as long as it works.
    pretend::hold("something else", true);
    walk.press("secondary-shift-i").await?;
    walk.until("the link is copied", |_| {
        pretend::paste().as_ref() == Some(&link)
    })
    .await?;
    ensure!(!walk.has("invitation-link"), "nothing to see");
    pretend::hold("something else", false);
    walk.press("secondary-shift-i").await?;
    walk.says("copy-problem", "copy it yourself").await?;
    walk.rest()?;
    walk.done("the clipboard is busy").await?;
    pretend::hold("something else", true);
    walk.click("copy-link").await?;
    walk.hides("copy-problem").await?;
    ensure!(pretend::paste().as_ref() == Some(&link), "copied after all");
    walk.click("close-sheet").await?;

    // Locked: the way to change that is right there.
    walk.ask("room:lock", json!({ "locked": true })).await?;
    walk.shows("room-locked").await?;
    pretend::hold("something else", true);
    walk.click("invite").await?;
    walk.says("invite-state", "locked").await?;
    ensure!(
        pretend::paste().as_deref() == Some("something else"),
        "a useless link is not copied by itself"
    );
    walk.rest()?;
    walk.done("the invitation to a locked room").await?;
    walk.click("open-room-settings").await?;
    walk.click("setting-lock").await?;
    walk.hides("room-locked").await?;
    walk.press("escape").await?;
    walk.is_joined_by(guest, "Éva").await?;
    walk.leave_the_room().await?;
    guest.leave().await
}

/// The list of the system opens over the window, and the app goes on behind it.
#[cfg(target_os = "macos")]
async fn system_list(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    use objc2_app_kit::NSApplication;
    use vibe_desktop::system_share;
    let windows = || {
        let main = objc2::MainThreadMarker::new()?;
        let windows = NSApplication::sharedApplication(main).windows();
        Some(windows.iter().filter(|window| window.isVisible()).count())
    };
    let before = windows();
    walk.click("send-link").await?;
    walk.until("the system’s list is open", |_| windows() > before)
        .await?;
    ensure!(walk.has("invitation-link"), "the app draws behind it");
    ensure!(system_share::close(), "there was a list to close");
    walk.until("the list is closed", |_| windows() == before)
        .await
}
