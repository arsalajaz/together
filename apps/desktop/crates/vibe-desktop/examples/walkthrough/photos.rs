//! Photos of the others in a call: only of those who let others do it, seen in every version,
//! kept until they are thrown away, and saved only when somebody says so.

use crate::common::camera;
use crate::walk::{Talking, Walk};
use anyhow::{Context as _, anyhow, ensure};
use std::path::{Path, PathBuf};
use vibe_desktop::photos::pretend;
use vibe_media::{Photo, PhotoFailure};
use vibe_protocol::ParticipantId;

/// Gone with the chapter.
struct Folder(PathBuf);

impl Folder {
    fn new() -> anyhow::Result<Self> {
        let path = std::env::temp_dir().join(format!("vibe-photos-{}", std::process::id()));
        std::fs::create_dir_all(&path)?;
        Ok(Self(path))
    }

    /// The names of everything in it, hidden files too.
    fn files(&self) -> anyhow::Result<Vec<String>> {
        let files = std::fs::read_dir(&self.0)?;
        let mut names = files
            .map(|file| Ok(file?.file_name().to_string_lossy().into_owned()))
            .collect::<std::io::Result<Vec<_>>>()?;
        names.sort();
        Ok(names)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let folder = Folder::new()?;
    pretend::save_in(Some(folder.0.clone()));
    let sarah = &walk.friend();
    walk.start_a_room().await?;
    walk.is_joined_by(sarah, "Sarah").await?;
    let hers = sarah.talk(700.0).await?;
    let me = walk.core.client.participant_id().context("in the room")?;

    // --- Of this person -------------------------------------------------------------------------
    walk.click("open-call").await?;
    walk.click("toggle-camera").await?;
    walk.shows("camera-preview").await?;
    walk.shows("allow-photos").await?;
    walk.rest()?;
    walk.done("allowed before the call").await?;
    walk.click("allow-photos").await?;
    walk.click("join-call").await?;
    walk.shows("leave-call").await?;
    walk.shows("take-photo-0").await?;
    ensure!(!allowed(&hers), "Sarah sees that she must not");
    let refused = hers.call.take_photo(&me).await.err();
    ensure!(refused == Some(PhotoFailure::NotAllowed), "{refused:?}");
    walk.stays_without("photo-notice").await?;
    walk.click("open-devices").await?;
    walk.click("allow-photos").await?;
    walk.until("Sarah sees that she may", |_| allowed(&hers))
        .await?;
    walk.rest()?;
    walk.done("allowed during the call").await?;
    walk.press("escape").await?;
    let of_me = photo_by(&hers, &me).await?;
    ensure!(of_me.width >= 640, "as large as the camera's pictures");
    walk.says("photo-notice", "Sarah took a photo of you")
        .await?;
    walk.done("somebody took a photo of me").await?;
    walk.hides("photo-notice").await?;

    // Also where only the people are.
    walk.click("toggle-call-window").await?;
    walk.pause(800).await;
    photo_by(&hers, &me).await?;
    let small = walk.look_for("call-window").await?;
    walk.says("photo-notice", "Sarah took a photo of you")
        .await?;
    walk.done("the same in the small window").await?;
    walk.click("return-to-room").await?;
    walk.is_closed(small).await?;
    walk.shows("take-photo-0").await?;

    // --- Of somebody else -------------------------------------------------------------------------
    walk.rest()?;
    walk.click("take-photo-0").await?;
    walk.shows("photo-0").await?;
    walk.says("photo-0", "640 × 360").await?;
    let enhanced = walk
        .text("photo-0")
        .is_some_and(|text| text.contains("Enhanced"));
    walk.rest()?;
    walk.done("a photo in the tray").await?;
    walk.click("photo-0").await?;
    walk.says("photo-picture", "640 × 360").await?;
    if enhanced {
        walk.says("photo-picture", "enhanced on your computer")
            .await?;
        walk.pause(300).await; // The large picture takes a moment.
        walk.done("enhanced").await?;
        walk.click("photo-version-2").await?;
        walk.says("photo-picture", "with smoother skin").await?;
        walk.click("photo-version-0").await?;
    }
    walk.says("photo-picture", "as their camera took it")
        .await?;
    walk.are_apart("photo-picture", "save-photo")?;
    walk.are_apart("photo-picture", "discard-photo")?;
    walk.pause(300).await;
    walk.done("as it came").await?;
    ensure!(folder.files()?.is_empty(), "nothing is written before Save");

    // The one that is shown, and only that one.
    walk.click("save-photo").await?;
    walk.says("save-photo", "Saved").await?;
    let files = folder.files()?;
    let [name] = files.as_slice() else {
        anyhow::bail!("{files:?} instead of one photo");
    };
    let expected = if enhanced { " (original).jpg" } else { ".jpg" };
    ensure!(name.starts_with("Photo of Sarah 20") && name.ends_with(expected));
    is_a_photo(&folder.0.join(name))?;
    walk.rest()?;
    walk.done("saved").await?;

    // Not after all, and where it cannot be.
    pretend::save_in(None);
    walk.click("save-photo").await?;
    pretend::save_in(Some(folder.0.join("missing")));
    walk.pause(100).await;
    walk.click("save-photo").await?;
    walk.says("photo-problem", "couldn’t be saved there")
        .await?;
    walk.says("save-photo", "Save photo").await?;
    walk.are_apart("photo-picture", "photo-problem")?;
    walk.are_apart("photo-picture", "save-photo")?;
    walk.done("not saved").await?;
    ensure!(folder.files()?.len() == 1, "no other file, not even a part");
    pretend::save_in(Some(folder.0.clone()));
    walk.press("escape").await?;
    walk.hides("photo-picture").await?;

    // --- Several ----------------------------------------------------------------------------------
    walk.pause(800).await;
    walk.click("take-photo-0").await?;
    walk.shows("photo-1").await?;
    walk.shows("photo-0").await?;
    walk.are_apart("photo-0", "photo-1")?;
    walk.done("two photos").await?;
    walk.click("save-photo-0").await?;
    walk.until("a second file", |_| {
        folder.files().is_ok_and(|files| files.len() == 2)
    })
    .await?;
    walk.click("discard-photo-0").await?;
    walk.hides("photo-1").await?;
    walk.shows("photo-0").await?;

    // --- Not of somebody who does not want it, or cannot be seen --------------------------------------
    hers.call.allow_photos(false);
    walk.hides("take-photo-0").await?;
    hers.call.allow_photos(true);
    walk.shows("take-photo-0").await?;
    hers.call.set_camera(None);
    walk.hides("take-photo-0").await?;
    let camera = camera(&sarah.engine, &sarah.running);
    hers.call.set_camera(Some(camera));
    walk.shows("take-photo-0").await?;

    // They leave while it is taken: there is no photo, and nothing of one either.
    walk.click("take-photo-0").await?;
    walk.says("taking-photo-0", "Taking a photo of Sarah")
        .await?;
    hers.call.leave().await;
    walk.says("no-photo-0", "Couldn’t take a photo of Sarah")
        .await?;
    walk.rest()?;
    walk.done("no photo").await?;
    walk.hides("no-photo-0").await?;
    ensure!(folder.files()?.len() == 2, "no other file");

    // --- After the call, and after the room --------------------------------------------------------------
    walk.click("leave-call").await?;
    walk.hides("leave-call").await?;
    walk.shows("photo-0").await?;
    walk.rest()?;
    walk.done("still there after the call").await?;
    let names = pretend::asked();
    ensure!(names.len() == 4, "{names:?}: only when somebody saved one");
    walk.leave_the_room().await?;
    walk.start_a_room().await?;
    walk.stays_without("photo-tray").await?;
    walk.leave_the_room().await
}

async fn photo_by(hers: &Talking, of: &ParticipantId) -> anyhow::Result<Photo> {
    let photo = hers.call.take_photo(of).await;
    photo.map_err(|why| anyhow!("Sarah has no photo: {why:?}"))
}

fn allowed(hers: &Talking) -> bool {
    let view = hers.call.view();
    let view = view.borrow();
    view.members.iter().all(|member| member.photos)
}

fn is_a_photo(path: &Path) -> anyhow::Result<()> {
    let bytes = std::fs::read(path)?;
    ensure!(bytes.starts_with(&[0xff, 0xd8, 0xff]), "no JPEG");
    ensure!(bytes.ends_with(&[0xff, 0xd9]), "only a part of one");
    Ok(())
}
