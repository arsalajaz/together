//! Watching: how loud the film is, its keys, and how much of the window it gets.

use crate::walk::Walk;
use anyhow::{Context as _, ensure};
use gpui::{px, size};
use vibe_desktop::preferences::preferences;
use vibe_media::ShareEnd;

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let friend = &walk.friend();
    let before = walk.size()?;
    walk.start_a_room().await?;
    walk.is_joined_by(friend, "Sarah").await?;
    let film = friend.share().await?;
    let talking = friend.talk(700.0).await?;
    walk.shows("film-volume").await?;
    walk.click("open-call").await?;
    walk.click("join-call").await?;
    walk.shows("leave-call").await?;
    walk.until("the film is heard", |walk| walk.number("film") > 0.1)
        .await?;
    walk.until("Sarah is heard", |walk| walk.number("face-0") > 0.1)
        .await?;
    let (loud, voice) = (walk.number("film"), walk.number("face-0"));
    walk.are_apart("film-volume", "leave-call")?;
    walk.are_apart("film-volume", "my-face-0")?;
    walk.rest()?;
    walk.done("film and voices").await?;

    // --- Sound ----------------------------------------------------------------------------------
    // From the middle all the way to the left, and below the slider.
    walk.drag("film-volume", (-200.0, 30.0)).await?;
    walk.says("film-volume", "0%").await?;
    walk.until("the film is silent", |walk| walk.number("film") < 0.001)
        .await?;
    ensure!(volume(walk) == 0.0, "kept: {}", volume(walk));
    let same = walk.number("face-0");
    ensure!(
        (same - voice).abs() < 0.06,
        "the voice is as loud as before: {voice}, then {same}"
    );
    walk.rest()?;
    walk.done("a silent film").await?;
    // As loud as before, not as the last bit that could be heard on the way down.
    walk.click("toggle-film-sound").await?;
    walk.says("film-volume", "100%").await?;
    walk.press("tab").await?;
    for _ in 0..10 {
        walk.press("left").await?;
    }
    walk.says("film-volume", "50%").await?;
    walk.until("half as loud", |walk| {
        (walk.number("film") / loud - 0.5).abs() < 0.1
    })
    .await?;
    ensure!(volume(walk) == 0.5, "kept: {}", volume(walk));

    // --- Its keys -------------------------------------------------------------------------------
    walk.click("film").await?;
    walk.press("m").await?;
    walk.says("film-volume", "0%").await?;
    ensure!(volume(walk) == 0.5, "silence is for now");
    walk.press("m").await?;
    walk.says("film-volume", "50%").await?;

    walk.click("toggle-chat").await?;
    walk.write("fmt?").await?;
    walk.pause(200).await;
    ensure!(!walk.is_fullscreen(), "typing f");
    walk.says("film-volume", "50%").await?;
    ensure!(walk.has("leave-room"), "typing t");
    ensure!(!walk.has("shortcuts"), "typing ?");
    walk.press("enter").await?;
    walk.until("the message arrived whole", |walk| {
        let chat = walk.core.client.chat();
        chat.last().is_some_and(|message| message.text == "fmt?")
    })
    .await?;
    walk.write("half").await?;

    // --- Nothing but the film -------------------------------------------------------------------
    walk.click("film").await?;
    walk.press("t").await?;
    walk.hides("leave-room").await?;
    ensure!(!walk.has("close-chat"), "no panel beside the film");
    ensure!(walk.has("leave-call"), "the call stays in reach");
    walk.are_apart("film-volume", "leave-call")?;
    keeps_its_shape(walk)?;
    walk.rest()?;
    walk.done("theater").await?;
    // The page with all keys, during which the others do nothing.
    walk.press("?").await?;
    walk.shows("shortcuts").await?;
    walk.press("m").await?;
    walk.press("t").await?;
    walk.press("?").await?;
    walk.says("film-volume", "50%").await?;
    walk.rest()?;
    walk.done("every shortcut").await?;
    walk.press("escape").await?;
    walk.hides("shortcuts").await?;
    ensure!(!walk.has("leave-room"), "still nothing but the film");
    walk.press("escape").await?;
    walk.shows("leave-room").await?;
    ensure!(walk.has("close-chat"), "the panel is back");
    // Opening a panel is a wish to see it.
    walk.click("toggle-theater").await?;
    walk.hides("close-chat").await?;
    walk.press("secondary-shift-c").await?;
    walk.shows("close-chat").await?;
    ensure!(walk.has("leave-room"), "and the rest with it");
    walk.press("enter").await?;
    walk.until("the draft was still there", |walk| {
        let chat = walk.core.client.chat();
        chat.last().is_some_and(|message| message.text == "half")
    })
    .await?;
    walk.click("close-chat").await?;

    // --- Other windows ----------------------------------------------------------------------------
    for (width, height) in [(1300.0, 500.0), (560.0, 780.0), (720.0, 560.0)] {
        walk.resize(size(px(width), px(height))).await?;
        walk.pause(300).await;
        keeps_its_shape(walk)?;
        walk.are_apart("film-volume", "leave-call")?;
        walk.are_apart("toggle-fullscreen", "my-face-0")?;
        walk.are_apart("leave-call", "face-0")?;
        walk.rest()?;
        walk.done(&format!("{width} wide")).await?;
    }
    walk.click("toggle-people").await?;
    walk.are_apart("side-panel", "film-volume")?;
    walk.are_apart("side-panel", "leave-call")?;
    walk.click("toggle-people").await?;
    walk.resize(before).await?;
    if walk.fullscreen {
        fill_the_screen(walk).await?;
    }

    // --- The next film ----------------------------------------------------------------------------
    walk.click("toggle-theater").await?;
    walk.hides("leave-room").await?;
    film.stop(ShareEnd::Stopped);
    walk.hides("film").await?;
    walk.shows("leave-room").await?;
    ensure!(!walk.has("film-volume"), "nothing to be loud");
    let film = friend.share().await?;
    walk.shows("film-volume").await?;
    walk.says("film-volume", "50%").await?;
    walk.until("half as loud from its beginning", |walk| {
        (walk.number("film") / loud - 0.5).abs() < 0.1
    })
    .await?;
    let call = talking.call;
    friend.run(async move { call.leave().await }).await?;
    drop(film);
    friend.leave().await?;
    walk.leave_the_room().await
}

/// Four times in and out. Only works in front of somebody: with a locked screen the system puts the
/// window back at once.
async fn fill_the_screen(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    walk.come_to_the_front()?;
    walk.click("film").await?;
    for (way, full) in [
        ("double click", true),
        ("f", false),
        ("f again", true),
        ("escape", false),
    ] {
        match way {
            "double click" => walk.double_click("film").await?,
            "escape" => walk.press("escape").await?,
            _ => walk.press("f").await?,
        }
        walk.until(way, |walk| walk.is_fullscreen() == full).await?;
        // The system moves the window for a while.
        walk.pause(1_500).await;
        ensure!(
            walk.is_fullscreen() == full,
            "the system took “{way}” back. Is the screen locked?"
        );
        keeps_its_shape(walk)?;
        walk.done(way).await?;
    }
    Ok(())
}

fn volume(walk: &mut Walk<'_>) -> f32 {
    walk.cx.update(|cx| preferences(cx).film_volume)
}

/// All of the picture is on the window, as wide for its height as it was captured.
fn keeps_its_shape(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let picture = walk.place("picture").context("no picture")?;
    let film = walk.place("film").context("no film")?;
    let shape = picture.size.width / picture.size.height;
    ensure!((shape - 16.0 / 9.0).abs() < 0.02, "{picture:?} is {shape}");
    ensure!(
        film.dilate(px(1.0)).contains(&picture.origin)
            && film.dilate(px(1.0)).contains(&picture.bottom_right()),
        "{picture:?} is cut off by {film:?}"
    );
    let fills = (film.size.width - picture.size.width).min(film.size.height - picture.size.height);
    ensure!(fills < px(2.0), "{picture:?} could be larger in {film:?}");
    Ok(())
}
