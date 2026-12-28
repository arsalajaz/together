//! The microphone, the speakers and the camera: chosen, denied, unplugged and plugged in again,
//! before a call and during one.

use crate::common::{Ear, Eye};
use crate::walk::{Friend, Walk};
use anyhow::{Context as _, ensure};
use vibe_capture::Device;
use vibe_desktop::devices::synthetic::{
    CAMERAS, MICROPHONES, SPEAKERS, VOICES, allow, desk, occupy_camera, plug_in_camera, running,
    unplug_camera,
};
use vibe_media::CallMember;

const DESK: &str = MICROPHONES[0];
const HEADSET: &str = MICROPHONES[1];
const FRONT: &str = CAMERAS[0];
const SIDE: &str = CAMERAS[1];
const LOUD: &str = SPEAKERS[0];
const HEADPHONES: &str = SPEAKERS[1];

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let sarah = &walk.friend();
    walk.start_a_room().await?;
    walk.is_joined_by(sarah, "Sarah").await?;

    // --- The lobby --------------------------------------------------------------------------------
    // Without a call, the shortcuts turn nothing on.
    walk.press("secondary-e").await?;
    walk.press("secondary-d").await?;
    walk.click("open-call").await?;
    walk.shows("microphone-level").await?;
    let mut loudest = 0.0_f64;
    walk.until("the bar follows the voice", |walk| {
        loudest = loudest.max(walk.number("microphone-level"));
        loudest > 0.3
    })
    .await?;
    runs(walk, 1, "only the microphone").await?;
    ensure!(!walk.has("camera-preview"), "the camera is off at first");
    walk.says("pick-microphone", DESK).await?;
    walk.says("pick-camera", FRONT).await?;
    walk.says("pick-speakers", LOUD).await?;
    walk.rest()?;
    // Nobody has to scroll to find the way into the call.
    walk.are_apart("pick-microphone", "join-call")?;
    walk.done("lobby").await?;
    walk.click("toggle-camera").await?;
    walk.shows("camera-preview").await?;
    runs(walk, 2, "both").await?;
    // Another one, seen before anybody else sees it.
    walk.click("pick-camera").await?;
    walk.says("cameras-0", "Same as the system").await?;
    walk.done("list of cameras").await?;
    walk.click("cameras-2").await?;
    walk.hides("cameras-2").await?;
    walk.says("pick-camera", SIDE).await?;
    runs(walk, 2, "the first camera is closed").await?;
    walk.shows("camera-preview").await?;
    walk.done("lobby with camera").await?;
    // Off releases it, and so does closing the lobby.
    walk.press("secondary-e").await?;
    runs(walk, 1, "the camera is off").await?;
    walk.press("secondary-e").await?;
    runs(walk, 2, "the camera is back").await?;
    walk.press("escape").await?;
    walk.hides("join-call").await?;
    runs(walk, 0, "nothing after closing the lobby").await?;
    let room = walk.room().context("in a room")?;
    ensure!(room.call.members.is_empty(), "nobody has called");

    // --- Not allowed ------------------------------------------------------------------------------
    allow(Device::Microphone, false);
    allow(Device::Camera, false);
    walk.click("open-video-call").await?;
    walk.says("microphone-trouble", "isn’t allowed").await?;
    walk.says("camera-trouble", "isn’t allowed").await?;
    walk.shows("allow-camera").await?;
    walk.rest()?;
    walk.done("not allowed").await?;
    walk.click("join-call").await?;
    walk.shows("leave-call").await?;
    runs(walk, 0, "a call without devices").await?;
    walk.click("toggle-microphone").await?;
    walk.says("notice", "isn’t allowed").await?;
    walk.shows("open-settings").await?;
    // Allowed now: the same button works, without a new call.
    allow(Device::Microphone, true);
    allow(Device::Camera, true);
    walk.click("toggle-microphone").await?;
    runs(walk, 1, "the microphone").await?;
    walk.click("toggle-camera").await?;
    runs(walk, 2, "the camera too").await?;

    // --- Another one during the call ----------------------------------------------------------------
    let me = walk.core.client.participant_id().context("in the room")?;
    let talking = sarah.talk(700.0).await?;
    let (face, voice) = talking.others.of_id(&me);
    let mut hers = talking.call.view();
    hears(sarah, &voice, VOICES[0], "the desk microphone").await?;
    sees(sarah, &face, "the side camera").await?;
    walk.click("open-devices").await?;
    walk.says("pick-microphone", DESK).await?;
    walk.says("pick-camera", SIDE).await?;
    walk.click("pick-microphone").await?;
    walk.rest()?;
    walk.done("devices during a call").await?;
    walk.click("microphones-2").await?;
    walk.says("pick-microphone", HEADSET).await?;
    hears(sarah, &voice, VOICES[1], "the headset").await?;
    walk.click("pick-camera").await?;
    walk.click("cameras-1").await?;
    walk.says("pick-camera", FRONT).await?;
    sees(sarah, &face, "the front camera").await?;
    runs(walk, 2, "one of each").await?;
    // What is heard goes elsewhere, without anybody noticing.
    walk.says("pick-speakers", LOUD).await?;
    walk.click("pick-speakers").await?;
    walk.says("speakers-0", "Same as the system").await?;
    walk.rest()?;
    walk.done("list of speakers").await?;
    walk.click("speakers-2").await?;
    walk.says("pick-speakers", HEADPHONES).await?;
    ensure!(!walk.has("speakers-trouble"), "they work");
    // Taken away, the system's take over until they are back.
    desk().unplug_speakers(HEADPHONES);
    walk.says("pick-speakers", LOUD).await?;
    desk().plug_in_speakers(HEADPHONES);
    walk.says("pick-speakers", HEADPHONES).await?;
    // Some that another program holds: it says so, and choosing them again tries again.
    desk().refuse(HEADPHONES);
    walk.click("pick-speakers").await?;
    walk.click("speakers-1").await?;
    walk.says("pick-speakers", LOUD).await?;
    walk.click("pick-speakers").await?;
    walk.click("speakers-2").await?;
    walk.says("speakers-trouble", "Those speakers didn’t start")
        .await?;
    walk.says("pick-speakers", LOUD).await?;
    walk.done("speakers that do not work").await?;
    desk().allow(HEADPHONES);
    walk.click("pick-speakers").await?;
    walk.click("speakers-2").await?;
    walk.says("pick-speakers", HEADPHONES).await?;
    walk.hides("speakers-trouble").await?;
    // None at all.
    desk().unplug_speakers(HEADPHONES);
    desk().unplug_speakers(LOUD);
    walk.says("speakers-trouble", "No speakers or headphones")
        .await?;
    walk.says("pick-speakers", "No speakers found").await?;
    desk().plug_in_speakers(LOUD);
    desk().plug_in_speakers(HEADPHONES);
    walk.says("pick-speakers", HEADPHONES).await?;
    hears(sarah, &voice, VOICES[1], "the headset all the while").await?;
    // One that does not work leaves the other one on.
    occupy_camera(SIDE, true);
    walk.click("pick-camera").await?;
    walk.click("cameras-2").await?;
    walk.says("camera-trouble", "That camera didn’t start")
        .await?;
    walk.says("pick-camera", FRONT).await?;
    sees(sarah, &face, "the front camera still").await?;
    occupy_camera(SIDE, false);
    walk.click("reduce-noise").await?;
    walk.click("reduce-noise").await?;
    walk.done("a camera that does not work").await?;
    walk.press("escape").await?;
    walk.hides("pick-camera").await?;
    // They did this themselves.
    walk.stays_without("notice").await?;

    // --- Muted stays muted ----------------------------------------------------------------------------
    walk.press("secondary-d").await?;
    walk.until("Sarah sees that Arsal is muted", |_| {
        !hers.borrow_and_update().members.iter().any(|m| m.audio)
    })
    .await?;
    falls_silent(sarah, &voice, VOICES[1]).await?;
    desk().unplug(HEADSET);
    walk.says("notice", &format!("“{HEADSET}” was disconnected"))
        .await?;
    walk.says("notice", DESK).await?;
    walk.done("headset unplugged").await?;
    stays_silent(walk, sarah, &voice).await?;
    ensure!(!is_audible(&hers.borrow().members), "still muted");
    // It was chosen, so it is used again. Still muted.
    desk().plug_in(HEADSET, VOICES[1]);
    walk.says("notice", &format!("Your microphone is now “{HEADSET}”"))
        .await?;
    stays_silent(walk, sarah, &voice).await?;
    walk.press("secondary-d").await?;
    hears(sarah, &voice, VOICES[1], "the headset again").await?;

    // --- Nothing left to speak into, or to look into ----------------------------------------------------
    desk().unplug(HEADSET);
    desk().unplug(DESK);
    walk.says("notice", "Your microphone was disconnected")
        .await?;
    walk.click("toggle-microphone").await?;
    walk.says("notice", "No microphone is connected").await?;
    unplug_camera(FRONT);
    walk.says("notice", &format!("“{FRONT}” was disconnected"))
        .await?;
    walk.until("Sarah sees no camera", |_| !face.is_showing())
        .await?;
    runs(walk, 0, "there is nothing left").await?;
    walk.rest()?;
    walk.done("everything unplugged").await?;
    // The call and its controls are still there, and take what comes.
    desk().plug_in(DESK, VOICES[0]);
    walk.says("notice", &format!("Your microphone is now “{DESK}”"))
        .await?;
    hears(sarah, &voice, VOICES[0], "the desk microphone again").await?;
    walk.click("toggle-camera").await?;
    sees(sarah, &face, "the camera that is left").await?;
    runs(walk, 2, "one of each again").await?;
    desk().plug_in(HEADSET, VOICES[1]);
    unplug_camera(SIDE);
    plug_in_camera(FRONT);
    plug_in_camera(SIDE);

    // --- Leaving, and the next time ----------------------------------------------------------------------
    walk.click("leave-call").await?;
    walk.shows("open-call").await?;
    runs(walk, 0, "nothing after the call").await?;
    walk.says("open-call", "Join Sarah").await?;
    walk.click("open-call").await?;
    walk.says("pick-microphone", HEADSET).await?;
    walk.says("pick-speakers", HEADPHONES).await?;
    // Turned on in the last call, so it is on again. The one that was chosen is back too.
    walk.shows("camera-preview").await?;
    walk.says("pick-camera", FRONT).await?;
    runs(walk, 2, "as the last time").await?;
    // An interruption leaves the lobby as it is.
    walk.core.client.interrupt();
    walk.until("back in the room", |walk| {
        walk.core.client.status() == vibe_client::ConnectionStatus::Connected
    })
    .await?;
    ensure!(walk.has("camera-preview") && running() == 2, "as before");
    walk.click("toggle-camera").await?;
    runs(walk, 1, "without the camera").await?;
    walk.press("escape").await?;
    runs(walk, 0, "nothing at the end").await?;

    let call = talking.call;
    sarah.run(async move { call.leave().await }).await?;
    walk.leave_the_room().await?;
    sarah.leave().await
}

/// Neither more nor less, a moment later.
async fn runs(walk: &mut Walk<'_>, count: usize, what: &str) -> anyhow::Result<()> {
    let waited = walk.until(what, |_| running() == count).await;
    waited.with_context(|| format!("{} devices run", running()))
}

async fn hears(friend: &Friend, ear: &Ear, tone: f32, what: &'static str) -> anyhow::Result<()> {
    let ear = ear.clone();
    friend.run(async move { ear.hears(tone, what).await }).await
}

async fn sees(friend: &Friend, eye: &Eye, what: &'static str) -> anyhow::Result<()> {
    let eye = eye.clone();
    friend.run(async move { eye.sees_motion(what).await }).await
}

async fn falls_silent(friend: &Friend, ear: &Ear, tone: f32) -> anyhow::Result<()> {
    let ear = ear.clone();
    friend
        .run(async move { ear.stops_hearing(tone, "muted").await })
        .await
}

/// For longer than a new microphone needs to be heard.
async fn stays_silent(walk: &mut Walk<'_>, friend: &Friend, ear: &Ear) -> anyhow::Result<()> {
    walk.pause(800).await;
    for tone in VOICES {
        falls_silent(friend, ear, tone).await?;
    }
    Ok(())
}

fn is_audible(members: &[CallMember]) -> bool {
    members.iter().any(|member| member.audio)
}
