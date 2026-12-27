//! One tab of the browser: how to share it, what this app shows meanwhile, and the ways it ends.

use crate::browser::Browser;
use crate::walk::Walk;
use anyhow::{Context as _, ensure};
use gpui::{px, size};
use serde_json::json;
use vibe_desktop::devices::synthetic;
use vibe_protocol::room::{ClientKind, ViewingMode};

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let before = walk.size()?;
    let sarah = &walk.friend();
    walk.start_a_room().await?;
    walk.is_joined_by(sarah, "Sarah").await?;

    // --- Without the extension: what it takes, and everything else as always ----------------------
    walk.click("share-screen").await?;
    for source in ["share-window", "share-display", "share-tab"] {
        walk.shows(source).await?;
    }
    walk.rest()?;
    walk.done("three sources").await?;
    walk.click("share-tab").await?;
    walk.shows("tab-needs-extension").await?;
    walk.shows("get-extension").await?;
    ensure!(!walk.has("share-window"), "one thing at a time");
    walk.click("tab-back").await?;
    walk.shows("share-window").await?;
    walk.click("share-tab").await?;
    walk.click("show-code").await?;
    walk.shows("pairing-code").await?;
    walk.rest()?;
    walk.done("what a tab needs").await?;
    let browser = Browser::open(walk).await?;
    let code = walk.text("pairing-code").context("a code")?;
    ensure!(browser.pair(code).await?.is_ok(), "pairs");
    walk.shows("tab-steps").await?;
    walk.rest()?;
    walk.done("choose it in the browser").await?;

    // --- It runs: seen by Sarah, and not by oneself -------------------------------------------------
    browser.shares_a_tab(true).await?;
    walk.says("sharing-what", "browser tab").await?;
    ensure!(!walk.has("tab-steps"), "the sheet has done its work");
    walk.says("shared-sound", "With its sound").await?;
    walk.says("viewers", "Sarah can watch it now").await?;
    walk.says("share", "Stop sharing").await?;
    ensure!(!walk.has("film"), "nobody watches themselves");
    ensure!(synthetic::running() == 0, "this app captures nothing");
    let seen = sarah.client.room().context("in the room")?;
    let (_, presenter, client) = seen.screen.live().context("a share")?;
    ensure!(
        Some(presenter) == walk.core.client.participant_id().as_ref()
            && client == ClientKind::Extension,
        "the browser shares, as Arsal"
    );
    ensure!(seen.participants.len() == 2, "two people");
    walk.rest()?;
    walk.done("a tab is shared").await?;

    // --- Beside a call ----------------------------------------------------------------------------------
    walk.click("open-call").await?;
    walk.click("join-call").await?;
    let talking = sarah.talk(700.0).await?;
    walk.shows("face-0").await?;
    walk.are_apart("face-0", "sharing-what")?;
    walk.are_apart("stop-sharing", "leave-call")?;
    walk.click("face-0").await?;
    walk.shows("content-tile").await?;
    walk.rest()?;
    walk.done("with a call").await?;
    walk.click("content-tile").await?;
    walk.shows("stop-sharing").await?;
    walk.resize(size(px(520.0), px(640.0))).await?;
    walk.are_apart("stop-sharing", "leave-call")?;
    walk.rest()?;
    walk.done("in a narrow window").await?;
    walk.resize(before).await?;
    let call = talking.call;
    sarah.run(async move { call.leave().await }).await?;
    walk.click("leave-call").await?;
    walk.hides("leave-call").await?;

    // --- It ends here, which needs no words --------------------------------------------------------------------------------------
    walk.hides("notice").await?;
    walk.click("stop-sharing").await?;
    walk.hides("sharing-what").await?;
    walk.shows("share-screen").await?;
    ensure!(!is_shared(walk), "nor does the room know of one");
    walk.stays_without("notice").await?;

    // --- It ends in the browser, and nobody has said why ------------------------------------------------------
    browser.shares_a_tab(false).await?;
    walk.says("shared-sound", "Without sound").await?;
    let share = walk.room().context("in the room")?;
    let (session, ..) = share.screen.live().context("a share")?;
    browser
        .ask("screen:stop", json!({ "sessionId": session }))
        .await?;
    walk.hides("sharing-what").await?;
    walk.says("notice", "Your tab is no longer shared").await?;

    // --- Instead of what this app shares, which stops first ------------------------------------------------------
    walk.click("share-screen").await?;
    walk.click("share-window").await?;
    walk.shows("own-preview").await?;
    ensure!(
        browser.shares_a_tab(true).await.is_err(),
        "never two shares of one person"
    );
    walk.click("change-source").await?;
    walk.click("share-tab").await?;
    walk.shows("stop-for-tab").await?;
    ensure!(!walk.has("tab-steps"), "first things first");
    walk.click("stop-for-tab").await?;
    walk.shows("tab-steps").await?;
    ensure!(synthetic::running() == 0, "the window is released");
    browser.shares_a_tab(true).await?;
    walk.says("sharing-what", "browser tab").await?;

    // --- The browser was faster than the system's chooser ------------------------------------------------------------
    walk.click("stop-sharing").await?;
    walk.shows("share-screen").await?;
    synthetic::choose_slowly(std::time::Duration::from_millis(900));
    walk.click("share-screen").await?;
    walk.click("share-window").await?;
    browser.shares_a_tab(true).await?;
    walk.says("sharing-what", "browser tab").await?;
    walk.pause(1_500).await;
    synthetic::choose_slowly(std::time::Duration::ZERO);
    ensure!(synthetic::running() == 0, "a late choice starts nothing");
    walk.says("sharing-what", "browser tab").await?;

    // --- Something else to watch ends it, after a question ----------------------------------------------------------------
    walk.click("room-menu").await?;
    walk.click("menu-netflix").await?;
    walk.shows("confirm-mode").await?;
    walk.rest()?;
    walk.done("switching ends it").await?;
    walk.hides("notice").await?;
    walk.click("confirm-mode").await?;
    walk.shows("netflix").await?;
    walk.stays_without("notice").await?;
    ensure!(!is_shared(walk), "the tab is no longer shared");
    sarah.switch_to(ViewingMode::Screen).await?;
    walk.shows("share-screen").await?;

    // --- The browser is gone while it shares -----------------------------------------------------------------------------------
    browser.shares_a_tab(true).await?;
    walk.says("viewers", "Sarah can watch it now").await?;
    browser.disappear();
    walk.says("viewers", "lost the connection").await?;
    walk.done("the browser is away").await?;
    walk.click("stop-sharing").await?;
    walk.shows("share-screen").await?;

    // --- Leaving asks, and takes the browser along -------------------------------------------------------------------------------
    let browser = Browser::open(walk).await?;
    walk.click("share-screen").await?;
    walk.click("share-tab").await?;
    walk.click("show-code").await?;
    walk.shows("pairing-code").await?;
    let code = walk.text("pairing-code").context("a code")?;
    ensure!(browser.pair(code).await?.is_ok(), "pairs");
    browser.shares_a_tab(true).await?;
    walk.says("sharing-what", "browser tab").await?;
    walk.click("leave-room").await?;
    walk.shows("confirm-leave").await?;
    walk.rest()?;
    walk.done("leaving ends it").await?;
    walk.click("confirm-leave").await?;
    walk.shows("create-room").await?;
    let gone = browser.companion.clone();
    walk.until("the browser is out as well", |_| gone.is_gone())
        .await?;
    sarah.leave().await
}

fn is_shared(walk: &Walk<'_>) -> bool {
    walk.room().is_some_and(|room| room.screen.live().is_some())
}
