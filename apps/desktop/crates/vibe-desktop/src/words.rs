//! What the app says when something is not as hoped. Plain words, and what to do next.

use vibe_capture::{CaptureEnd, CaptureError, Device, SoundScope, SourceKind};
use vibe_client::ConnectionStatus;
use vibe_media::MediaError;
use vibe_protocol::room::{Participant, RoomState};
use vibe_protocol::{ErrorCode, ParticipantId};

/// "Arsal & Sarah’s room"
pub fn room_title(room: &RoomState) -> String {
    let names: Vec<&str> = room
        .participants
        .iter()
        .map(|p| p.display_name.as_str())
        .collect();
    match names.as_slice() {
        [] => "Your room".into(),
        [one] => format!("{one}’s room"),
        [one, two] => format!("{one} & {two}’s room"),
        [one, two, others @ ..] => format!("{one}, {two} & {} more", others.len()),
    }
}

pub fn name_of<'a>(room: &'a RoomState, id: &ParticipantId) -> &'a str {
    room.participant(id).map_or("Someone", |p| &p.display_name)
}

/// Next to somebody's name.
pub fn presence(person: &Participant, room: &RoomState, me: Option<&ParticipantId>) -> String {
    let mut words = Vec::new();
    if Some(&person.id) == me {
        words.push("You");
    }
    if room.owner_id.as_ref() == Some(&person.id) {
        words.push("Host");
    }
    if !person.is_reachable() {
        words.push("Reconnecting…");
    } else if room.screen.presenter_id.as_ref() == Some(&person.id) {
        words.push("Sharing");
    } else if room.call.member(&person.id).is_some() {
        words.push("In the call");
    }
    words.join(" · ")
}

pub fn connection(status: ConnectionStatus) -> Option<&'static str> {
    match status {
        ConnectionStatus::Connected => None,
        ConnectionStatus::Reconnecting => Some("Reconnecting…"),
        _ => Some("Connecting…"),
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
        MediaError::Rtc(_) | MediaError::Ended => {
            "That didn’t work. Check your connection and try again.".into()
        }
    }
}

pub const NO_MICROPHONE: &str = "No microphone is connected. Others can’t hear you until you \
    connect one.";

pub const MICROPHONE_GONE: &str = "Your microphone was disconnected. Others can’t hear you until \
    you connect one.";

pub const UNSUPPORTED_CALL: &str = "With three or more people, calls here use a call server, which \
    the desktop app doesn’t support yet. You can keep watching here and join the call in your \
    browser.";

pub const UNSUPPORTED_MODE: &str = "This room is watching Netflix together, which works in the \
    browser with the Vibe extension. The desktop app can show shared screens again once the room \
    switches back.";

#[cfg(test)]
mod tests {
    use super::*;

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
}
