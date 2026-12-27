//! Who is where during a call: with two and three people, beside a film, on a whole screen and in
//! a small window.

use crate::walk::Walk;
use anyhow::{Context as _, ensure};
use gpui::{px, size};
use serde_json::json;
use vibe_desktop::devices::synthetic::pretend_to_be_full;
use vibe_desktop::layout::{Arrangement, Corner, SelfView, Strip};
use vibe_desktop::preferences::{Preferences, preferences};
use vibe_media::ShareEnd;

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let before = walk.size()?;
    walk.resize(size(px(1180.0), px(760.0))).await?;
    let (sarah, ben) = (&walk.friend(), &walk.friend());
    walk.start_a_room().await?;
    let settings = json!({ "settings": { "maxParticipants": 3 } });
    walk.ask("room:settings:update", settings).await?;
    walk.is_joined_by(sarah, "Sarah").await?;

    // --- Alone, then two ------------------------------------------------------------------------
    walk.click("open-call").await?;
    walk.click("toggle-camera").await?;
    walk.click("join-call").await?;
    walk.shows("waiting").await?;
    walk.says("my-face-0-slot", "main").await?;
    walk.rest()?;
    walk.done("waiting for others").await?;
    let hers = sarah.talk(700.0).await?;
    walk.says("face-0-slot", "main").await?;
    walk.says("my-face-0-slot", "floating").await?;
    ensure!(!walk.has("waiting"), "somebody is here");
    ensure!(!walk.has("strip"), "nobody is left for it");
    walk.are_apart("floating", "leave-call")?;
    walk.rest()?;
    walk.done("two people").await?;

    // --- The floating tile ----------------------------------------------------------------------
    walk.drag("floating", (-700.0, 10.0)).await?;
    is_in(walk, Corner::BottomLeft)?;
    walk.says("face-0-slot", "main").await?;
    // A short way is not enough, and it goes back.
    walk.drag("floating", (90.0, -60.0)).await?;
    is_in(walk, Corner::BottomLeft)?;
    walk.press("up").await?;
    is_in(walk, Corner::TopLeft)?;
    walk.press("right").await?;
    is_in(walk, Corner::TopRight)?;
    walk.rest()?;
    walk.done("in another corner").await?;
    walk.press("enter").await?;
    walk.says("my-face-0-slot", "main").await?;
    walk.says("face-0-slot", "floating").await?;
    // The keyboard is still on what floats.
    walk.press("down").await?;
    is_in(walk, Corner::BottomRight)?;
    walk.click("floating").await?;
    walk.says("face-0-slot", "main").await?;
    walk.click("minimize-floating").await?;
    walk.hides("my-face-0").await?;
    walk.are_apart("restore-floating", "leave-call")?;
    walk.rest()?;
    walk.done("minimized").await?;
    walk.click("restore-floating").await?;
    walk.says("my-face-0-slot", "floating").await?;

    // --- The menu -------------------------------------------------------------------------------
    walk.click("open-layout").await?;
    walk.click("self-view-1").await?;
    walk.says("my-face-0-slot", "strip").await?;
    walk.rest()?;
    walk.done("the menu").await?;
    walk.click("self-view-2").await?;
    walk.hides("my-face-0").await?;
    walk.click("fill-cameras").await?;
    walk.says("face-0-slot", "uncropped").await?;
    walk.click("fill-cameras").await?;
    walk.click("self-view-0").await?;
    walk.press("escape").await?;
    walk.hides("layout-0").await?;
    ensure!(
        chosen(walk).self_view == SelfView::Floating && chosen(walk).fill_cameras,
        "the choices are kept"
    );

    // --- Three ----------------------------------------------------------------------------------
    walk.is_joined_by(ben, "Ben").await?;
    let his = ben.talk(900.0).await?;
    for id in ["face-0-slot", "face-1-slot", "my-face-0-slot"] {
        walk.says(id, "grid").await?;
    }
    walk.are_apart("face-0", "face-1")?;
    walk.are_apart("face-1", "my-face-0")?;
    let (one, two) = (walk.place("face-0"), walk.place("my-face-0"));
    ensure!(
        one.context("a tile")?.size == two.context("a tile")?.size,
        "everybody is the same size"
    );
    walk.rest()?;
    walk.done("three people").await?;

    // The spotlight goes to whoever speaks.
    walk.click("open-layout").await?;
    walk.click("layout-1").await?;
    walk.press("escape").await?;
    hers.call.set_microphone_on(false);
    walk.says("face-1-slot", "main").await?;
    walk.says("face-0-slot", "strip").await?;
    walk.says("my-face-0-slot", "floating").await?;
    walk.rest()?;
    walk.done("spotlight on Ben").await?;
    hers.call.set_microphone_on(true);
    his.call.set_microphone_on(false);
    walk.says("face-0-slot", "main").await?;
    walk.says("face-1-slot", "strip").await?;

    // Somebody pinned stays, whoever speaks, until they go.
    walk.click("face-1").await?;
    walk.says("face-1-slot", "main").await?;
    walk.pause(2_000).await;
    walk.says("face-1-slot", "main").await?;
    walk.click("open-layout").await?;
    walk.shows("unpin").await?;
    walk.rest()?;
    walk.done("Ben is pinned").await?;
    walk.press("escape").await?;
    let call = his.call;
    ben.run(async move { call.leave().await }).await?;
    walk.says("face-0-slot", "main").await?;
    walk.hides("face-1").await?;
    let his = ben.talk(900.0).await?;
    walk.says("face-1-slot", "strip").await?;
    walk.click("open-layout").await?;
    ensure!(!walk.has("unpin"), "the pin went with him");
    walk.click("layout-0").await?;
    ensure!(chosen(walk).call_layout == Arrangement::Auto, "kept");
    walk.press("escape").await?;

    // --- A film ---------------------------------------------------------------------------------
    walk.click("toggle-pin")
        .await
        .err()
        .context("a grid has no pin")?;
    let film = sarah.share().await?;
    walk.shows("film-volume").await?;
    for id in ["face-0-slot", "face-1-slot", "my-face-0-slot"] {
        walk.says(id, "strip").await?;
    }
    walk.are_apart("strip", "film-volume")?;
    walk.are_apart("strip", "film")?;
    is_whole(walk).await?;
    walk.rest()?;
    walk.done("beside a film").await?;

    let wide = walk.number("strip-divider");
    walk.drag("strip-divider", (-80.0, 0.0)).await?;
    ensure!(walk.number("strip-divider") == wide + 80.0, "dragged");
    walk.press("right").await?;
    ensure!(walk.number("strip-divider") == wide + 64.0, "with a key");
    is_whole(walk).await?;
    walk.done("a wider strip").await?;
    walk.double_click("strip-divider").await?;
    ensure!(walk.number("strip-divider") == wide, "as at first");
    walk.click("open-layout").await?;
    for (option, name) in [(1, "left"), (2, "top"), (3, "bottom")] {
        walk.click(&format!("strip-side-{option}")).await?;
        walk.press("escape").await?;
        walk.are_apart("strip", "film")?;
        walk.are_apart("strip", "leave-call")?;
        walk.are_apart("face-1", "my-face-0")?;
        is_whole(walk).await?;
        walk.rest()?;
        walk.done(&format!("the strip at the {name}")).await?;
        walk.click("open-layout").await?;
    }
    walk.click("strip-side-4").await?;
    walk.press("escape").await?;
    walk.hides("strip").await?;
    walk.pause(300).await;
    ensure!(
        walk.number("film") > 0.1 && hers.others.of_id(&me(walk)?).1.loudness() > 0.0,
        "who is hidden is still heard"
    );
    walk.click("open-layout").await?;
    walk.click("strip-side-0").await?;
    walk.press("escape").await?;
    ensure!(chosen(walk).strip == Strip::Right, "kept");

    // Somebody instead of the film, which goes on beside them.
    walk.click("face-0").await?;
    walk.says("face-0-slot", "main").await?;
    walk.says("content-tile-slot", "strip").await?;
    walk.shows("film-volume").await?;
    walk.rest()?;
    walk.done("Sarah instead of the film").await?;
    walk.click("content-tile").await?;
    walk.shows("film").await?;
    walk.click("face-1").await?;
    walk.says("face-1-slot", "main").await?;
    film.stop(ShareEnd::Stopped);
    walk.hides("content-tile").await?;
    walk.says("face-1-slot", "main").await?;
    walk.click("toggle-pin").await?;
    walk.says("face-1-slot", "grid").await?;

    // --- This person's own share --------------------------------------------------------------------
    walk.click("share").await?;
    walk.click("share-window").await?;
    walk.shows("own-preview").await?;
    ensure!(!walk.has("open-stream"), "the card has it");
    walk.rest()?;
    walk.done("sharing beside a call").await?;
    walk.click("face-0").await?;
    walk.says("content-tile-slot", "strip").await?;
    walk.are_apart("open-stream", "toggle-fullscreen")?;
    walk.rest()?;
    walk.done("sharing while Sarah is large").await?;
    walk.click("open-stream").await?;
    walk.shows("stream-sound").await?;
    walk.click("close-sheet").await?;
    walk.press("secondary-shift-s").await?;
    walk.hides("content-tile").await?;
    walk.click("toggle-pin").await?;

    // --- The whole screen -------------------------------------------------------------------------
    let call = his.call;
    ben.run(async move { call.leave().await }).await?;
    walk.says("face-0-slot", "main").await?;
    pretend_to_be_full(true);
    let result = whole_screen(walk).await;
    pretend_to_be_full(false);
    result?;

    // --- A small window with the chat ---------------------------------------------------------------
    let film = sarah.share().await?;
    let his = ben.talk(900.0).await?;
    walk.says("face-1-slot", "strip").await?;
    walk.resize(size(px(720.0), px(560.0))).await?;
    walk.click("toggle-chat").await?;
    walk.are_apart("side-panel", "strip")?;
    walk.are_apart("side-panel", "leave-call")?;
    walk.are_apart("face-0", "leave-call")?;
    is_whole(walk).await?;
    walk.write("still here").await?;
    walk.rest()?;
    walk.done("a small window with the chat").await?;
    walk.click("face-0").await?;
    walk.says("face-0-slot", "main").await?;
    walk.are_apart("side-panel", "floating")?;
    walk.are_apart("strip", "floating")?;
    walk.rest()?;
    walk.done("a small window with Sarah").await?;
    // The click has taken the keyboard from the field. What was written is still there.
    walk.click("close-chat").await?;
    walk.press("secondary-shift-c").await?;
    walk.press("enter").await?;
    walk.until("the message arrived whole", |walk| {
        let chat = walk.core.client.chat();
        chat.last()
            .is_some_and(|message| message.text == "still here")
    })
    .await?;
    walk.click("close-chat").await?;
    walk.resize(before).await?;

    drop(film);
    for (friend, call) in [(sarah, hers.call), (ben, his.call)] {
        friend.run(async move { call.leave().await }).await?;
        friend.leave().await?;
    }
    walk.leave_the_room().await
}

/// Cameras up to the edges, and controls that go away until somebody moves.
async fn whole_screen(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let window = walk.size()?;
    let face = walk.place("face-0").context("Sarah")?;
    ensure!(face.size == window, "{face:?} of {window:?}");
    walk.rest()?;
    walk.done("the whole screen").await?;
    walk.until("the controls go away", |walk| {
        walk.text("controls").as_deref() == Some("hidden")
    })
    .await?;
    walk.done("the whole screen without controls").await?;
    walk.click("floating").await?;
    walk.says("controls", "shown").await?;
    walk.says("my-face-0-slot", "main").await?;
    walk.click("floating").await?;
    walk.click("open-layout").await?;
    walk.click("layout-2").await?;
    walk.says("face-0-slot", "grid").await?;
    walk.press("escape").await?;
    walk.are_apart("face-0", "my-face-0")?;
    walk.rest()?;
    walk.done("a grid on the whole screen").await?;
    walk.click("open-layout").await?;
    walk.click("layout-0").await?;
    walk.press("escape").await
}

fn chosen(walk: &mut Walk<'_>) -> Preferences {
    walk.cx.update(|cx| preferences(cx).clone())
}

fn me(walk: &Walk<'_>) -> anyhow::Result<vibe_protocol::ParticipantId> {
    walk.core.client.participant_id().context("in the room")
}

/// Both what is kept and where the tile is drawn.
fn is_in(walk: &mut Walk<'_>, corner: Corner) -> anyhow::Result<()> {
    let kept = chosen(walk).floating_corner;
    ensure!(kept == corner, "kept {kept:?}, not {corner:?}");
    let tile = walk.place("floating").context("nothing floats")?.center();
    let window = walk.size()?;
    let drawn = Corner::nearest(
        (tile.x.into(), tile.y.into()),
        (window.width.into(), window.height.into()),
    );
    ensure!(drawn == corner, "drawn in {drawn:?}, not {corner:?}");
    Ok(())
}

/// The film is never cropped.
async fn is_whole(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    walk.shows("picture").await?;
    let picture = walk.place("picture").context("no picture")?;
    let shape = picture.size.width / picture.size.height;
    ensure!((shape - 16.0 / 9.0).abs() < 0.03, "{picture:?} is {shape}");
    Ok(())
}
