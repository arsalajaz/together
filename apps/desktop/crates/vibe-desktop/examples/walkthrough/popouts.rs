//! The small windows that stay on top: the film and the people, again and again, without another
//! connection, and gone with what they show.

use crate::walk::{Talking, Walk};
use anyhow::{Context as _, ensure};
use gpui::{AnyWindowHandle, AppContext as _, px, size};
use vibe_desktop::devices::synthetic::running;
use vibe_desktop::native_window;
use vibe_media::{Presenter, ShareEnd};
use vibe_protocol::ParticipantId;

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let before = walk.size()?;
    walk.resize(size(px(1180.0), px(760.0))).await?;
    let sarah = &walk.friend();
    walk.start_a_room().await?;
    walk.is_joined_by(sarah, "Sarah").await?;
    let film = sarah.share().await?;
    let hers = sarah.talk(700.0).await?;
    walk.click("open-call").await?;
    walk.click("join-call").await?;
    walk.shows("leave-call").await?;
    walk.until("the film is heard", |walk| walk.number("film") > 0.1)
        .await?;
    let me = walk.core.client.participant_id().context("in the room")?;
    let connections = Connections { film, hers, me };
    let mut sent = connections.sent().await?;

    // --- The film -------------------------------------------------------------------------------
    walk.click("toggle-film-window").await?;
    let small = walk.look_for("small-film").await?;
    walk.shows("picture").await?;
    walk.says("toggle-film-sound", "sound off").await?;
    ensure!(is_on_top(walk, small)?, "above everything else");
    walk.done("the film in a small window").await?;
    walk.click("toggle-film-sound").await?;
    walk.done("its controls").await?;
    walk.click("toggle-film-sound").await?;
    walk.back_to_the_room();
    walk.says("film-elsewhere", "Sarah’s screen is in a small window")
        .await?;
    ensure!(!walk.has("picture"), "it is only in one place");
    walk.rest()?;
    walk.done("the room meanwhile").await?;
    // Either window has the same controls.
    walk.click("toggle-film-sound").await?;
    walk.here = small;
    walk.says("toggle-film-sound", "sound on").await?;
    walk.until("silent", |walk| walk.number("small-film") < 0.001)
        .await?;
    walk.press("m").await?;
    walk.until("heard again", |walk| walk.number("small-film") > 0.1)
        .await?;
    walk.back_to_the_room();
    walk.says("toggle-film-sound", "sound off").await?;

    // Every way back, one after the other. The film is on the stage at once each time.
    for (round, way) in ["return", "toggle", "here", "keys", "return", "keys"]
        .into_iter()
        .enumerate()
    {
        if round > 0 {
            walk.click("toggle-film-window").await?;
        }
        let small = walk.look_for("small-film").await?;
        walk.shows("picture").await?;
        match way {
            "return" => walk.click("return-to-room").await?,
            "keys" => walk.press("secondary-w").await?,
            other => {
                walk.back_to_the_room();
                let id = if other == "here" {
                    "bring-film-back"
                } else {
                    "toggle-film-window"
                };
                walk.click(id).await?;
            }
        }
        walk.is_closed(small).await?;
        walk.shows("picture").await?;
        walk.shows("film").await?;
        sent = connections.go_on(walk, sent).await?;
    }
    ensure!(walk.number("film") > 0.1, "still heard");
    walk.rest()?;
    walk.done("back on the stage").await?;

    // --- The people -----------------------------------------------------------------------------
    walk.click("toggle-film-window").await?;
    let film_window = walk.look_for("small-film").await?;
    walk.back_to_the_room();
    walk.click("toggle-call-window").await?;
    let call_window = walk.look_for("call-window").await?;
    ensure!(is_on_top(walk, call_window)?, "above everything else");
    walk.says("face-0-slot", "large").await?;
    walk.says("my-face-0-slot", "small").await?;
    ensure!(!walk.has("content-tile"), "nothing but people");
    walk.done("the call in a small window").await?;
    let places = [film_window, call_window].map(|window| {
        let bounds = walk
            .cx
            .update_window(window, |_, window, _| window.bounds());
        bounds.unwrap_or_default()
    });
    ensure!(!places[0].intersects(&places[1]), "{places:?} are apart");
    // Its controls are those of the room, and the other way round.
    walk.click("toggle-microphone").await?;
    walk.says("toggle-microphone", "microphone on").await?;
    walk.back_to_the_room();
    walk.says("toggle-microphone", "microphone on").await?;
    walk.click("toggle-microphone").await?;
    walk.here = call_window;
    walk.says("toggle-microphone", "microphone off").await?;
    walk.press("secondary-e").await?;
    walk.says("toggle-camera", "camera off").await?;
    walk.until("one camera, one microphone", |_| running() == 2)
        .await?;
    walk.done("the call with my camera").await?;
    // Whoever is small becomes large, also here.
    walk.click("my-face-0").await?;
    walk.says("my-face-0-slot", "large").await?;
    walk.click("face-0").await?;
    walk.says("face-0-slot", "large").await?;
    walk.press("secondary-e").await?;
    walk.says("toggle-camera", "camera on").await?;
    sent = connections.go_on(walk, sent).await?;
    // Closed with the system's own button.
    #[cfg(target_os = "macos")]
    walk.cx.update_window(call_window, |_, window, _| {
        native_window::press_close(window)
    })?;
    #[cfg(not(target_os = "macos"))]
    walk.press("secondary-w").await?;
    walk.is_closed(call_window).await?;
    walk.shows("leave-call").await?;
    walk.click("toggle-call-window").await?;
    let call_window = walk.look_for("call-window").await?;
    // Quitting asks in the room.
    walk.press("secondary-q").await?;
    walk.back_to_the_room();
    walk.shows("confirm-leave").await?;
    walk.press("escape").await?;
    walk.hides("confirm-leave").await?;
    connections.go_on(walk, sent).await?;

    // --- Everything has an end --------------------------------------------------------------------
    walk.here = call_window;
    walk.click("leave-call").await?;
    walk.is_closed(call_window).await?;
    walk.shows("open-call").await?;
    ensure!(
        walk.cx.update(|cx| cx.windows().len()) == 2,
        "the film stays where it is"
    );
    let Connections { film, hers, .. } = connections;
    film.stop(ShareEnd::Stopped);
    walk.is_closed(film_window).await?;
    walk.shows("share-screen").await?;

    // Others do not see Vibe on a whole screen, only on it: not in the share.
    walk.click("open-call").await?;
    walk.click("join-call").await?;
    walk.click("toggle-call-window").await?;
    let call_window = walk.look_for("call-window").await?;
    let room = walk.window.into();
    ensure!(!is_hidden(walk, room)? && !is_hidden(walk, call_window)?);
    walk.back_to_the_room();
    walk.click("share").await?;
    walk.click("share-display").await?;
    walk.shows("stop-sharing").await?;
    for window in [room, call_window] {
        walk.here = window;
        walk.until("the window is left out", |walk| {
            walk.has("");
            is_hidden(walk, window).unwrap_or(false)
        })
        .await?;
    }
    walk.back_to_the_room();
    walk.done("sharing the whole screen").await?;
    walk.click("stop-sharing").await?;
    walk.until("the window is there again", |walk| {
        walk.has("");
        is_hidden(walk, room).is_ok_and(|hidden| !hidden)
    })
    .await?;
    walk.leave_the_room().await?;
    walk.is_closed(call_window).await?;
    walk.until("everything is released", |_| running() == 0)
        .await?;
    drop(hers);
    sarah.leave().await?;
    walk.resize(before).await
}

/// What Sarah sends to this person. It goes on counting for as long as the connection is the
/// same one.
struct Connections {
    film: Presenter,
    hers: Talking,
    me: ParticipantId,
}

impl Connections {
    async fn sent(&self) -> anyhow::Result<[u64; 2]> {
        let film = self.film.stats().await;
        ensure!(film.len() == 1, "{} connections for the film", film.len());
        let call = self.hers.call.stats(&self.me).await.1;
        Ok([film[0].1.frames, call.audio_bytes])
    }

    async fn go_on(&self, walk: &Walk<'_>, before: [u64; 2]) -> anyhow::Result<[u64; 2]> {
        for _ in 0..40 {
            let now = self.sent().await?;
            ensure!(
                now[0] >= before[0] && now[1] >= before[1],
                "another connection: {before:?}, then {now:?}"
            );
            if now[0] > before[0] && now[1] > before[1] {
                return Ok(now);
            }
            walk.pause(50).await;
        }
        anyhow::bail!("nothing arrives any more")
    }
}

fn is_on_top(walk: &mut Walk<'_>, window: AnyWindowHandle) -> anyhow::Result<bool> {
    Ok(state(walk, window)?.0)
}

fn is_hidden(walk: &mut Walk<'_>, window: AnyWindowHandle) -> anyhow::Result<bool> {
    Ok(state(walk, window)?.1)
}

fn state(walk: &mut Walk<'_>, window: AnyWindowHandle) -> anyhow::Result<(bool, bool)> {
    let state = walk
        .cx
        .update_window(window, |_, window, _| native_window::state(window))?;
    state.context("no native window")
}
