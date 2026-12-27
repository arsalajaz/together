//! Better pictures on this computer: the film and the cameras each for themselves, through
//! another camera and a lost graphics card, and never in the way of the video.

use crate::common;
use crate::walk::{Friend, Walk};
use anyhow::ensure;
use gpui::{px, size};
use vibe_desktop::preferences::preferences;
use vibe_media::{Camera, ShareEnd};
use vibe_render::Trouble;

const FILM: &str = "toggle-film-enhancement";
const CAMERAS: &str = "toggle-camera-enhancement";

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let before = walk.size()?;
    let sarah = &walk.friend();
    walk.start_a_room().await?;
    walk.is_joined_by(sarah, "Sarah").await?;
    let film = sarah.share().await?;
    walk.shows("film").await?;

    // --- The film -------------------------------------------------------------------------------
    walk.says(FILM, "Enhance the film").await?;
    walk.click("toggle-film-details").await?;
    walk.says("film-details", "Enhancement: off").await?;
    walk.click(FILM).await?;
    walk.says(FILM, "The film is enhanced").await?;
    walk.says("film-details", "GPU filters").await?;
    moves(walk, "film-pictures").await?;
    walk.rest()?;
    walk.done("the film is enhanced").await?;
    walk.click("toggle-film-details").await?;

    // --- The cameras, which have nothing to do with it --------------------------------------------
    let hers = sarah.talk(700.0).await?;
    walk.click("open-call").await?;
    walk.click("toggle-camera").await?;
    walk.click("join-call").await?;
    walk.shows("leave-call").await?;
    moves(walk, "face-0-pictures").await?;
    ensure!(!walk.has("face-0-enhanced"), "only the film is");
    walk.click("open-devices").await?;
    walk.rest()?;
    walk.done("the switch for the cameras").await?;
    walk.click("enhance-cameras").await?;
    walk.press("escape").await?;
    walk.shows("face-0-enhanced").await?;
    ensure!(!walk.has("my-face-0-enhanced"), "not this person's own");
    walk.says(FILM, "The film is enhanced").await?;
    walk.rest()?;
    walk.done("the film and the cameras").await?;
    walk.click(FILM).await?;
    walk.says(FILM, "Enhance the film").await?;
    moves(walk, "film-pictures").await?;
    ensure!(walk.has("face-0-enhanced"), "the cameras still are");

    // Large, and with another place for the film.
    walk.click("face-0").await?;
    walk.says("face-0-slot", "main").await?;
    walk.says(CAMERAS, "The cameras are enhanced").await?;
    moves(walk, "face-0-pictures").await?;
    walk.rest()?;
    walk.done("somebody large").await?;

    // --- Another camera -----------------------------------------------------------------------------
    hers.call.set_camera(None);
    walk.hides(CAMERAS).await?;
    hers.call.set_camera(Some(camera(sarah, 640)));
    walk.says(CAMERAS, "The cameras are enhanced").await?;
    moves(walk, "face-0-pictures").await?;
    // In the middle of the call, and with other pictures.
    hers.call.set_camera(Some(camera(sarah, 1280)));
    moves(walk, "face-0-pictures").await?;
    walk.says(CAMERAS, "The cameras are enhanced").await?;

    // --- A small window shows what came ---------------------------------------------------------------
    walk.click("toggle-call-window").await?;
    let small = walk.look_for("call-window").await?;
    moves(walk, "face-0-pictures").await?;
    ensure!(!walk.has("face-0-enhanced"), "as it came");
    walk.click("return-to-room").await?;
    walk.is_closed(small).await?;

    // --- Without the graphics card ----------------------------------------------------------------------
    walk.core.renderer.cause(Trouble::Lost);
    walk.says(CAMERAS, "can’t enhance this camera").await?;
    moves(walk, "face-0-pictures").await?;
    walk.rest()?;
    walk.done("not possible now").await?;
    walk.click(CAMERAS).await?;
    walk.says(CAMERAS, "Enhance the others’ cameras").await?;
    moves(walk, "face-0-pictures").await?;
    walk.click(CAMERAS).await?;
    walk.says(CAMERAS, "The cameras are enhanced").await?;

    // --- Where there is little room ---------------------------------------------------------------------
    walk.resize(size(px(520.0), px(680.0))).await?;
    walk.says(CAMERAS, "The cameras are enhanced").await?;
    walk.are_apart(CAMERAS, "take-photo-0")?;
    walk.done("in a narrow window").await?;
    walk.resize(before).await?;
    walk.click("content-tile").await?;
    walk.shows("film").await?;
    walk.resize(size(px(520.0), px(680.0))).await?;
    walk.are_apart(FILM, "toggle-film-details")?;
    walk.are_apart(FILM, "film-volume")?;
    walk.are_apart(FILM, "leave-call")?;
    walk.done("the film in a narrow window").await?;
    walk.resize(before).await?;

    // --- It is a choice for the next time, too -------------------------------------------------------------
    film.stop(ShareEnd::Stopped);
    hers.call.leave().await;
    walk.click("leave-call").await?;
    walk.leave_the_room().await?;
    let kept = walk.cx.update(|cx| {
        let now = preferences(cx);
        (now.enhance_film, now.enhance_cameras)
    });
    ensure!(kept == (false, true), "{kept:?}");
    Ok(())
}

fn camera(friend: &Friend, width: u32) -> Camera {
    let format = (width, width * 9 / 16, 20);
    common::camera_as(&friend.engine, &friend.running, format)
}

/// New pictures come on screen, whatever is done to them.
async fn moves(walk: &mut Walk<'_>, id: &str) -> anyhow::Result<()> {
    walk.shows(id).await?;
    let before = walk.number(id);
    walk.until("new pictures", |walk| {
        let now = walk.number(id);
        now > before + 10.0 || now + 10.0 < before
    })
    .await
}
