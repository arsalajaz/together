//! What the app says when something is not as hoped. Plain words, and what to do next.

use crate::room::{Level, Obstacle, Quick};
use crate::updates::State as Update;
use vibe_capture::{CaptureEnd, CaptureError, Device, SoundScope, SourceKind};
use vibe_client::ConnectionStatus;
use vibe_media::{
    CallMode, CallPhase, Limit, MediaError, MicrophoneInfo, NoiseReduction, PhotoFailure,
    Reception, Strain, VideoStats, ViewerPhase,
};
use vibe_protocol::quality::{Codec, Priority, QualitySettings};
use vibe_protocol::room::{
    ClientKind, Participant, ParticipantStatus, PlaybackStatus, RoomState, ViewingMode,
};
use vibe_protocol::{ErrorCode, ParticipantId};
use vibe_render::{Mode, Purpose};
use vibe_update::Obstacle as UpdateObstacle;

/// "Arsal & Sarah’s room". The host comes first, whoever joined first.
pub fn room_title(room: &RoomState) -> String {
    let owner = room.owner_id.as_ref().and_then(|id| room.participant(id));
    let Some(owner) = owner else {
        return "Watch room".into();
    };
    let mut others = room.participants.iter().filter(|p| p.id != owner.id);
    let owner = &owner.display_name;
    match (others.next(), others.next()) {
        (Some(other), None) => format!("{owner} & {}’s room", other.display_name),
        _ => format!("{owner}’s room"),
    }
}

/// While nothing is on. Names are written the way people write them.
pub fn company(room: &RoomState, me: &ParticipantId) -> String {
    let mut others = room.participants.iter().filter(|p| &p.id != me);
    match (others.next(), others.next()) {
        (None, _) => "Invite someone, then pick something to watch.".into(),
        (Some(one), None) => format!("{} is here. Let’s watch something.", one.display_name),
        _ => "The others are here. Let’s watch something.".into(),
    }
}

/// On the first screen: which version this is, and what is going on with a newer one.
pub fn update(state: &Update) -> String {
    let system = if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Windows"
    };
    match state {
        Update::Quiet => concat!("Vibe ", env!("CARGO_PKG_VERSION")).into(),
        Update::Asking => "Looking for a newer version…".into(),
        Update::Newest => concat!(
            "Vibe ",
            env!("CARGO_PKG_VERSION"),
            " is the newest version."
        )
        .into(),
        Update::Getting(version) => format!("Getting Vibe {version}…"),
        Update::Ready(ready) => format!("Vibe {} is ready.", ready.version()),
        Update::NeedsNewerSystem(version) => {
            format!("Vibe {version} needs a newer version of {system}.")
        }
        Update::Failed => "The update didn’t work. Check your connection.".into(),
        Update::ByHand { version, why, .. } => match why {
            UpdateObstacle::Misplaced if cfg!(target_os = "macos") => format!(
                "Vibe {version} is out. Once Vibe is in your Applications folder, it updates \
                 itself."
            ),
            UpdateObstacle::Misplaced => {
                format!("Vibe {version} is out. Once Vibe is installed, it updates itself.")
            }
            UpdateObstacle::NotAllowed => {
                format!("Vibe {version} is out, but this account can’t replace the app.")
            }
            UpdateObstacle::Failed => format!("Vibe {version} couldn’t be installed by itself."),
        },
    }
}

pub fn name_of<'a>(room: &'a RoomState, id: &ParticipantId) -> &'a str {
    room.participant(id).map_or("Someone", |p| &p.display_name)
}

/// More than this away from the room's place in the film is "catching up", in milliseconds.
const IN_SYNC: f64 = 1_000.0;

/// What somebody is doing now, under their name.
pub fn presence(person: &Participant, room: &RoomState, me: &ParticipantId) -> String {
    let own = &person.id == me;
    let live = room.screen.live().map(|(_, presenter, _)| presenter);
    let tab = room.screen.presenter_client == Some(ClientKind::Extension);
    let state = if person.status != ParticipantStatus::Connected {
        Some("Reconnecting…".to_owned())
    } else if live == Some(&person.id) {
        Some(
            match (tab, own) {
                (true, _) => "Sharing a browser tab",
                (false, true) => "Sharing your screen",
                (false, false) => "Sharing their screen",
            }
            .into(),
        )
    } else if live.is_none() && room.screen.invited_presenter_id.as_ref() == Some(&person.id) {
        Some(
            if own {
                "You’re invited to share"
            } else {
                "Invited to share"
            }
            .into(),
        )
    } else if room.mode == ViewingMode::Netflix {
        Some(playback(&person.playback).0.into())
    } else {
        None
    };
    match (room.owner_id.as_ref() == Some(&person.id), state) {
        (true, Some(state)) => format!("Host · {state}"),
        (true, None) => "Host".into(),
        (false, Some(state)) => state,
        (false, None) => "Connected".into(),
    }
}

/// How somebody's player is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Player {
    /// Not there yet, which is nobody's fault.
    Away,
    /// The others may notice.
    Behind,
    InStep,
}

fn playback(status: &PlaybackStatus) -> (&'static str, Player) {
    if !status.available {
        ("Hasn’t opened Netflix yet", Player::Away)
    } else if status.buffering {
        ("Loading video…", Player::Behind)
    } else if !status.ready {
        ("Getting ready…", Player::Away)
    } else if status.drift_ms.is_some_and(|drift| drift.abs() > IN_SYNC) {
        ("Catching up", Player::Behind)
    } else {
        ("In sync", Player::InStep)
    }
}

/// Whether somebody can watch now. `details`: also how far they are from the others.
pub fn readiness(person: &Participant, details: bool) -> (String, Player) {
    if person.status != ParticipantStatus::Connected {
        return ("Reconnecting…".into(), Player::Away);
    }
    let (text, player) = playback(&person.playback);
    match person.playback.drift_ms {
        Some(drift) if details && person.playback.ready => {
            (format!("{text} · {drift:+.0} ms"), player)
        }
        _ => (text.into(), player),
    }
}

/// "1:02:03" or "4:05", as Netflix shows it.
pub fn timecode(seconds: f64) -> String {
    let all = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (all / 3_600, all / 60 % 60, all % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Whom the film waits for. Nobody when it does not.
pub fn waiting_for(room: &RoomState) -> Option<String> {
    let hold = room.playback.hold.as_ref()?;
    let names: Vec<_> = hold
        .participant_ids
        .iter()
        .map(|id| name_of(room, id))
        .collect();
    let names = match names.as_slice() {
        [] => "everyone".to_owned(),
        [one] => (*one).to_owned(),
        [others @ .., last] => format!("{} and {last}", others.join(", ")),
    };
    Some(format!("Waiting for {names} to catch up…"))
}

/// Everything about somebody in one sentence, for screen readers.
pub fn describe_person(person: &Participant, room: &RoomState, me: &ParticipantId) -> String {
    let mut words = vec![person.display_name.clone()];
    if &person.id == me {
        words.push("you".into());
    }
    words.push(presence(person, room, me));
    match room.call.member(&person.id) {
        Some(member) if member.audio => words.push("in the call".into()),
        Some(_) => words.push("in the call, microphone off".into()),
        None => {}
    }
    if person.has_extension() {
        words.push("has the Vibe extension".into());
    }
    words.join(", ")
}

pub fn connection(level: Level) -> &'static str {
    match level {
        Level::Offline => "Offline",
        Level::Connecting => "Connecting…",
        Level::Disconnected => "Disconnected",
        Level::Reconnecting => "Reconnecting…",
        Level::Weak => "Weak connection",
        Level::Okay => "Okay connection",
        Level::Good => "Good connection",
        Level::Great => "Great connection",
    }
}

// The next three are for the technical details only.

pub fn status(status: ConnectionStatus) -> &'static str {
    match status {
        ConnectionStatus::Idle => "not connected",
        ConnectionStatus::Connecting => "connecting",
        ConnectionStatus::Connected => "connected",
        ConnectionStatus::Reconnecting => "reconnecting",
    }
}

pub fn call_phase(phase: CallPhase) -> &'static str {
    match phase {
        CallPhase::Connecting => "connecting",
        CallPhase::Connected => "connected",
        CallPhase::Reconnecting => "reconnecting",
        CallPhase::Failed => "failed",
    }
}

pub fn film_phase(phase: ViewerPhase) -> &'static str {
    match phase {
        ViewerPhase::Waiting => "waiting",
        ViewerPhase::Connecting => "connecting",
        ViewerPhase::Connected => "connected",
        ViewerPhase::Reconnecting => "reconnecting",
        ViewerPhase::Failed => "failed",
    }
}

/// What this computer does to a video before it is shown, for the technical details.
pub fn enhancement(mode: Mode, purpose: Purpose) -> String {
    let filters = match purpose {
        Purpose::Share => "GPU filters",
        Purpose::Camera | Purpose::SmallCamera => "noise reduction and low-light boost",
    };
    let network = match mode {
        Mode::Off => return "off".into(),
        Mode::Starting => return "starting".into(),
        Mode::Original => return "not possible now, showing the original".into(),
        Mode::Filters => return filters.into(),
        Mode::Small => "WebSR Small",
        Mode::Medium => "WebSR Medium",
        Mode::Large => "WebSR Large",
    };
    format!("{network} + {filters}")
}

/// What the button does that enhances the film, and how things are now.
pub fn enhance_film(on: bool, mode: Mode) -> &'static str {
    match mode {
        _ if !on => "Enhance the film, just for you",
        Mode::Off | Mode::Starting => "Enhancing the film… Show the original",
        Mode::Original => "This computer can’t enhance the film right now. Stop trying",
        _ => "The film is enhanced. Show the original",
    }
}

/// The same for the cameras of the others, next to one of them.
pub fn enhance_cameras(on: bool, mode: Mode) -> &'static str {
    match mode {
        _ if !on => "Enhance the others’ cameras, just for you",
        Mode::Off | Mode::Starting => "Enhancing the cameras… Show the originals",
        Mode::Original => "This computer can’t enhance this camera right now. Stop trying",
        _ => "The cameras are enhanced. Show the originals",
    }
}

/// Why the person is back on the first screen. `None`: they left.
pub fn ended(code: Option<ErrorCode>) -> Option<String> {
    code.map(|code| match code {
        ErrorCode::RoomNotFound => {
            "The room has closed. If the server was restarted, start a new one.".into()
        }
        other => other.message().to_owned(),
    })
}

/// Which sound goes out with a source. Shown before anything is chosen.
pub fn sound(kind: SourceKind, scope: SoundScope) -> &'static str {
    match (kind, scope) {
        (_, SoundScope::Unavailable) => {
            "Sound can’t be shared on this version of the system, because it can’t be told apart \
             from the voices in your call. Only the picture is shared."
        }
        (SourceKind::Window, _) => {
            "The sound of that app, from its other windows too. Not your microphone, and nothing \
             from other apps."
        }
        (SourceKind::Display, _) => {
            "Every sound this computer plays, notifications too. Not Vibe’s own, so nobody hears \
             themselves, and not your microphone."
        }
    }
}

/// What a simple choice of quality is called, and what it is for.
pub fn quick(quick: Quick) -> (&'static str, &'static str) {
    match quick {
        Quick::Saver => ("Data saver", "Easy on slower internet."),
        Quick::Sharp => ("Sharp", "Recommended for most things."),
        Quick::Best => ("Best", "For fast internet and big screens."),
    }
}

/// How much of the connection a call may use, and what that means.
pub fn call_mode(mode: CallMode) -> (&'static str, &'static str) {
    match mode {
        CallMode::Auto => (
            "Automatic",
            "Camera quality adjusts to your connection. You can switch either device off at any \
             time.",
        ),
        CallMode::Saver => (
            "Data saver",
            "Limits camera quality in both directions to save data.",
        ),
        CallMode::Audio => (
            "Audio only",
            "You won’t send or receive camera video. Shared screens still play.",
        ),
    }
}

/// What the network does to the cameras.
pub fn strain(strain: Strain) -> Option<&'static str> {
    match strain {
        Strain::None => None,
        Strain::Reduced => Some("Weak connection. Reducing video quality to keep audio clear."),
        Strain::Paused => Some("Weak connection. Video paused to keep audio clear."),
    }
}

pub fn priority(priority: Priority) -> (&'static str, &'static str) {
    match priority {
        Priority::Balanced => ("A bit of both", "Gives up a little of each."),
        Priority::Motion => ("Smooth motion", "For films and games."),
        Priority::Clarity => ("Sharp detail", "For text and slides."),
    }
}

pub fn codec(codec: Codec) -> &'static str {
    match codec {
        Codec::Auto => "Automatic",
        Codec::H264 => "H.264",
        Codec::Vp8 => "VP8",
        Codec::Vp9 => "VP9",
        Codec::Av1 => "AV1",
    }
}

/// "600 kbps", "2.5 Mbps", "16 Mbps".
pub fn bitrate(kbps: u32) -> String {
    if kbps < 1_000 {
        return format!("{kbps} kbps");
    }
    let tenths = (kbps + 50) / 100;
    match tenths % 10 {
        0 => format!("{} Mbps", tenths / 10),
        rest => format!("{}.{rest} Mbps", tenths / 10),
    }
}

/// What the settings may take at most.
pub fn upload(quality: &QualitySettings, viewers: u32) -> String {
    let together = if viewers > 1 {
        let all = bitrate(quality.upload_kbps(viewers));
        format!(", about {all} of upload for {viewers} viewers")
    } else {
        String::new()
    };
    format!(
        "Up to {} per viewer{together}. These are upper limits: quality drops by itself when the \
         connection or computer can’t keep up.",
        bitrate(quality.max_kbps())
    )
}

/// What goes out to somebody now, as opposed to what the settings allow. `None` before anything
/// has been measured.
pub fn measured(now: &VideoStats) -> Option<String> {
    let (width, height) = now.size?;
    let mut words = format!("Now {width} × {height}");
    if let Some(rate) = now.frames_per_second {
        words += &format!(", {rate:.0} FPS");
    }
    if let Some(kbps) = now.kbps {
        words += &format!(", {}", bitrate(kbps.round() as u32));
    }
    if let Some(limit) = now.limit {
        words += &format!(", {}", limited(limit));
    }
    Some(words)
}

pub fn limited(limit: Limit) -> &'static str {
    match limit {
        Limit::Computer => "limited by this computer",
        Limit::Network => "limited by the network",
        Limit::Other => "limited",
    }
}

pub fn reception(reception: Reception) -> &'static str {
    match reception {
        Reception::Connecting => "Connecting…",
        Reception::Watching => "Watching",
        Reception::Reconnecting => "Reconnecting…",
        Reception::Failed => "Can’t connect",
    }
}

pub const QUALITY_STAYS: &str = "That quality didn’t work here. Your share goes on as before.";

pub fn capture_error(error: &CaptureError, what: &str) -> Option<String> {
    Some(match error {
        CaptureError::Cancelled => return None,
        CaptureError::Denied => format!("{what} isn’t allowed. {}", allow_in_settings(None)),
        CaptureError::NotFound => format!("{what} isn’t there any more. Try again."),
        CaptureError::Unsupported => {
            format!("{what} needs a newer version of {}.", system())
        }
        CaptureError::System(_) => {
            format!("{what} didn’t start. Close other apps that use it, then try again.")
        }
    })
}

pub fn denied(device: Device) -> String {
    let (name, without) = match device {
        Device::Microphone => ("microphone", "Others can’t hear you."),
        Device::Camera => ("camera", "Others can’t see you."),
    };
    format!(
        "Vibe isn’t allowed to use your {name}. {without} {}",
        allow_in_settings(Some(name))
    )
}

/// The page of the system's settings where a device can be allowed.
pub fn settings_page(device: Device) -> &'static str {
    match (cfg!(target_os = "macos"), device) {
        (true, Device::Camera) => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Camera"
        }
        (true, Device::Microphone) => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
        }
        (false, Device::Camera) => "ms-settings:privacy-webcam",
        (false, Device::Microphone) => "ms-settings:privacy-microphone",
    }
}

/// "Sarah is already talking." Nobody: what a call is for.
pub fn call_invitation(names: &[&str]) -> String {
    let who = match names {
        [] => return "Talk and see each other while you watch.".into(),
        [one] => return format!("{one} is already talking."),
        [one, other] => format!("{one} and {other}"),
        [one, other, more @ ..] => format!("{one}, {other} and {} more", more.len()),
    };
    format!("{who} are already talking.")
}

fn allow_in_settings(device: Option<&str>) -> String {
    let place = if cfg!(target_os = "macos") {
        "System Settings, under Privacy & Security"
    } else {
        "Settings, under Privacy & security"
    };
    match device {
        Some(device) => format!("You can allow the {device} in {place}."),
        None => format!("You can allow it in {place}."),
    }
}

fn system() -> &'static str {
    if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Windows"
    }
}

pub fn share_ended(reason: CaptureEnd) -> &'static str {
    match reason {
        CaptureEnd::StoppedBySystemMenu => "You stopped sharing.",
        CaptureEnd::SourceGone => "Sharing ended, because the window or screen is gone.",
        CaptureEnd::Failed => "Sharing stopped unexpectedly. You can start it again.",
    }
}

pub fn media_error(error: &MediaError) -> String {
    match error {
        MediaError::Refused(error) => error.code.message().to_owned(),
        MediaError::UnsupportedCall => UNSUPPORTED_CALL.into(),
        MediaError::Rtc(_) | MediaError::Ended | MediaError::Capture(_) => {
            "That didn’t work. Check your connection and try again.".into()
        }
    }
}

/// `others`: there are some, but none of them works.
pub fn no_microphone(others: bool) -> &'static str {
    if others {
        "Your microphone didn’t start. Close other apps that use it, then turn it on again."
    } else {
        "No microphone is connected. Others can’t hear you until you connect one."
    }
}

/// The chosen ones are connected, and the system's are used all the same.
pub const SPEAKERS_REFUSED: &str = "Those speakers didn’t start, so you hear everything through \
    the system’s. Close other apps that use them, then choose them again.";

/// `others`: there are some, but neither the chosen ones nor the system's work.
pub fn no_speakers(others: bool) -> &'static str {
    if others {
        "Your speakers didn’t start, so you can’t hear anything. Choose others, or close apps that \
         use them and choose them again."
    } else {
        "No speakers or headphones are connected. You can’t hear anything until you connect some."
    }
}

pub const NO_CAMERA: &str = "No camera is connected. Others can’t see you until you connect one.";

pub fn camera_gone(name: &str) -> String {
    format!("“{name}” was disconnected, so your camera is off.")
}

/// `gone`: the one that was used before, if it is not there any more.
pub fn microphone_changed(gone: Option<&MicrophoneInfo>, now: &MicrophoneInfo) -> String {
    let now = format!("Your microphone is now “{}”.", now.name);
    match gone {
        Some(gone) => format!("“{}” was disconnected. {now}", gone.name),
        None => now,
    }
}

/// Why the noise is not filtered out although the person wants it.
pub fn no_noise_reduction(why: NoiseReduction) -> Option<&'static str> {
    match why {
        NoiseReduction::Off | NoiseReduction::On => None,
        NoiseReduction::TooSlow => {
            Some("This computer is too busy for it now, so only steady noise is filtered out.")
        }
        NoiseReduction::Narrow => {
            Some("This microphone doesn’t support it, so only steady noise is filtered out.")
        }
    }
}

pub const MICROPHONE_GONE: &str = "Your microphone was disconnected. Others can’t hear you until \
    you connect one.";

pub const UNSUPPORTED_CALL: &str = "This app is too old for the calls of this room. Update it, or \
    keep watching here and join the call in your browser.";

/// Why there is no photo of somebody.
pub fn no_photo(why: PhotoFailure, name: &str) -> String {
    match why {
        PhotoFailure::NotAllowed => format!("{name} turned off photos of themselves."),
        PhotoFailure::CameraOff => format!("{name}’s camera is off."),
        PhotoFailure::Unavailable => {
            format!("Can’t take a photo of {name} right now. You need a direct connection to them.")
        }
        PhotoFailure::Failed => format!("Couldn’t take a photo of {name}. Try again."),
    }
}

pub const PHOTO_NOT_SAVED: &str = "The photo couldn’t be saved there. Try another folder.";

pub const NO_CALL_SERVER: &str = "Can’t reach the call server. Trying again…";

pub const NO_SHARING_HERE: &str = "This room is watching Netflix. You can share your screen once \
    it is back to screen sharing.";

/// The room moved on before anything was shared.
pub const SHARING_ENDED_BY_MODE: &str = "The room is watching something else now, so nothing was \
    shared.";

pub const TAB_IS_SHARED: &str = "You’re sharing a browser tab. Stop that first.";

pub const NOBODY_WATCHES_YET: &str = "Nobody else is here yet. Whoever joins sees it right away.";

/// Why a share is over that this person did not end here. `what`: their "screen" or their "tab".
pub fn share_over(room: &RoomState, me: &ParticipantId, what: &str) -> String {
    let next = room.screen.invited_presenter_id.as_ref();
    let why = if room.mode != ViewingMode::Screen {
        "The room is watching something else now. ".to_owned()
    } else if let Some(next) = next.filter(|next| *next != me) {
        format!("It’s {}’s turn to share. ", name_of(room, next))
    } else {
        String::new()
    };
    format!("{why}Your {what} is no longer shared.")
}

/// What a mode is called in a sentence.
pub fn mode(mode: ViewingMode) -> &'static str {
    match mode {
        ViewingMode::Screen => "screen sharing",
        ViewingMode::Netflix => "Netflix",
        ViewingMode::Unknown => "something else",
    }
}

/// Why the stage shows no film although one is on.
pub fn other_mode(mode: ViewingMode) -> (&'static str, &'static str) {
    match mode {
        ViewingMode::Unknown => (
            "Something new is on",
            "This version of the app can’t show it yet. An update may help.",
        ),
        _ => (
            "Watching Netflix",
            "It plays in everyone’s own browser. You can talk and chat here.",
        ),
    }
}

/// Why the invitation is of no use now.
pub fn obstacle(obstacle: Obstacle, room: &RoomState, is_host: bool) -> String {
    let host = room.owner_id.as_ref().map(|id| name_of(room, id));
    let host = host.unwrap_or("the host");
    match (obstacle, is_host) {
        (Obstacle::Locked, true) => "The room is locked, so nobody new can come in.".into(),
        (Obstacle::Locked, false) => {
            format!("The room is locked, so nobody new can come in. Only {host} can unlock it.")
        }
        (Obstacle::Full, _) => format!(
            "The room is full: {} of {} are here. Nobody else can come in.",
            room.participants.len(),
            room.settings.max_participants
        ),
    }
}

pub const NOT_COPIED: &str = "The link wasn’t copied, because the clipboard is busy. It is \
    selected, so you can copy it yourself, or try again.";

pub fn only_host_switches(room: &RoomState) -> String {
    format!("Only {} can switch what the room watches.", host(room))
}

pub fn only_host_plays(room: &RoomState) -> String {
    format!("Only {} can play and pause here.", host(room))
}

fn host(room: &RoomState) -> &str {
    let host = room.owner_id.as_ref().map(|id| name_of(room, id));
    host.unwrap_or("the host")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buttons_say_what_a_click_does_and_what_works() {
        use Mode::{Filters, Large, Medium, Off, Original, Small, Starting};
        for text in [enhance_film, enhance_cameras] {
            assert!(text(false, Off).starts_with("Enhance the"));
            assert!(text(true, Starting).contains("Show the original"));
            assert!(text(true, Original).contains("can’t"));
            for mode in [Filters, Small, Medium, Large] {
                assert!(text(true, mode).contains("enhanced"), "{mode:?}");
            }
        }
        assert_eq!(enhancement(Filters, Purpose::Share), "GPU filters");
        assert_eq!(
            enhancement(Medium, Purpose::Camera),
            "WebSR Medium + noise reduction and low-light boost"
        );
        assert!(enhancement(Original, Purpose::Share).contains("original"));
    }

    #[test]
    fn every_refusal_says_what_to_do_and_a_closed_chooser_says_nothing() {
        assert_eq!(capture_error(&CaptureError::Cancelled, "Sharing"), None);
        for error in [
            CaptureError::Denied,
            CaptureError::NotFound,
            CaptureError::Unsupported,
            CaptureError::System("domain 5".into()),
        ] {
            let text = capture_error(&error, "Sharing").expect("has words");
            assert!(text.ends_with('.') && !text.contains("domain"), "{text}");
        }
    }

    #[test]
    fn sound_is_explained_for_every_source() {
        assert!(sound(SourceKind::Window, SoundScope::App).contains("that app"));
        let display = sound(SourceKind::Display, SoundScope::EverythingElse);
        assert!(display.contains("Every sound") && display.contains("not your microphone"));
        let none = sound(SourceKind::Display, SoundScope::Unavailable);
        assert!(none.contains("Only the picture"));
    }

    #[test]
    fn everybody_is_told_how_the_others_are_doing() {
        let mut room = crate::room::tests::room(&["Arsal", "Sarah", "李"]);
        room.mode = ViewingMode::Netflix;
        let person = &mut room.participants[1];
        person.playback.available = true;
        assert_eq!(
            readiness(person, true),
            ("Getting ready…".into(), Player::Away)
        );
        person.playback.ready = true;
        person.playback.drift_ms = Some(-1_240.4);
        assert_eq!(
            readiness(person, false),
            ("Catching up".into(), Player::Behind)
        );
        assert_eq!(readiness(person, true).0, "Catching up · -1240 ms");
        person.playback.drift_ms = Some(60.0);
        assert_eq!(
            readiness(person, true),
            ("In sync · +60 ms".into(), Player::InStep)
        );
        person.playback.buffering = true;
        assert_eq!(readiness(person, false).1, Player::Behind);
        person.status = ParticipantStatus::Disconnected;
        assert_eq!(
            readiness(person, true),
            ("Reconnecting…".into(), Player::Away)
        );

        assert_eq!(waiting_for(&room), None);
        for (count, names) in [
            (1, "Arsal"),
            (2, "Arsal and Sarah"),
            (3, "Arsal, Sarah and 李"),
        ] {
            let whom = room.participants.iter().take(count).map(|p| p.id.clone());
            let participant_ids = whom.collect();
            room.playback.hold = Some(vibe_protocol::playback::Hold { participant_ids });
            assert_eq!(
                waiting_for(&room),
                Some(format!("Waiting for {names} to catch up…"))
            );
        }
    }

    #[test]
    fn times_are_written_as_on_netflix() {
        let times = [0.0, 65.9, 3_600.0, 7_384.2, -3.0].map(timecode);
        assert_eq!(times, ["0:00", "1:05", "1:00:00", "2:03:04", "0:00"]);
    }

    #[test]
    fn bitrates_are_short_and_the_sum_is_only_told_for_several() {
        let texts = [600, 1_000, 2_500, 8_192, 16_384, 20_000].map(bitrate);
        let expected = [
            "600 kbps",
            "1 Mbps",
            "2.5 Mbps",
            "8.2 Mbps",
            "16.4 Mbps",
            "20 Mbps",
        ];
        assert_eq!(texts, expected);
        let quality = Quick::Sharp.settings();
        assert!(upload(&quality, 1).starts_with("Up to 8 Mbps per viewer. "));
        assert!(upload(&quality, 2).contains("about 16.4 Mbps of upload for 2 viewers"));
    }
}
