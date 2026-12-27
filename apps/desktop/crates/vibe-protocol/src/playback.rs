//! What the room watches on Netflix, which everybody plays in a browser of their own.

use crate::ids::ParticipantId;
use serde::{Deserialize, Serialize};
use std::fmt;

/// `PlaybackState`: where the room is. The server owns it, and the players follow.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlaybackState {
    pub media_id: Option<String>,
    pub title: Option<String>,
    /// Where it was at `updated_at`, in seconds. See [`PlaybackState::position`].
    pub position_seconds: f64,
    pub playing: bool,
    pub playback_rate: f64,
    /// On the server's clock, in milliseconds.
    pub updated_at: u64,
    /// Every command names the one that it was meant for.
    pub revision: u64,
    pub hold: Option<Hold>,
}

/// The room waits for these to catch up.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hold {
    pub participant_ids: Vec<ParticipantId>,
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self {
            media_id: None,
            title: None,
            position_seconds: 0.0,
            playing: false,
            playback_rate: 1.0,
            updated_at: 0,
            revision: 0,
            hold: None,
        }
    }
}

impl PlaybackState {
    /// Where the room is when the server's clock shows `server_now`, in seconds.
    pub fn position(&self, server_now: u64) -> f64 {
        if !self.playing {
            return self.position_seconds;
        }
        let elapsed = server_now.saturating_sub(self.updated_at) as f64 / 1_000.0;
        (self.position_seconds + elapsed * self.playback_rate).max(0.0)
    }

    /// Its page on Netflix. Made from the number alone, so that nothing a server says can open
    /// another website.
    pub fn watch_page(&self) -> Option<String> {
        let number = self.media_id.as_deref()?.strip_prefix("netflix:")?;
        let is_number =
            (1..=16).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit());
        is_number.then(|| format!("https://www.netflix.com/watch/{number}"))
    }
}

/// Connects one browser extension to this person, once. Never printed.
#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingCode {
    pub code: String,
    /// On the server's clock, in milliseconds.
    pub expires_at: u64,
}

impl PairingCode {
    /// "7Q4M-01KX", which is easier to read than eight letters in a row.
    pub fn in_parts(&self) -> String {
        match self.code.split_at_checked(self.code.len() / 2) {
            Some((first, second)) if !first.is_empty() => format!("{first}-{second}"),
            _ => self.code.clone(),
        }
    }
}

impl fmt::Debug for PairingCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PairingCode(…)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_position_moves_only_while_it_plays() {
        let mut playback: PlaybackState = serde_json::from_value(json!({
            "mediaId": "netflix:81234567", "mediaUrl": "https://www.netflix.com/watch/81234567",
            "title": "A film", "positionSeconds": 100.0, "playing": false, "playbackRate": 1.5,
            "updatedAt": 10_000, "revision": 4, "updatedBy": "system", "commandId": null,
            "hold": { "participantIds": ["aaaaaaaaaaaaaaaa"], "resumePlaying": true, "startedAt": 1 }
        }))
        .expect("parses");
        assert_eq!(playback.position(14_000), 100.0);
        playback.playing = true;
        assert_eq!(playback.position(14_000), 106.0);
        // A clock that is behind does not play it backwards.
        assert_eq!(playback.position(9_000), 100.0);
        assert_eq!(playback.hold.expect("waiting").participant_ids.len(), 1);
    }

    #[test]
    fn only_a_number_becomes_a_page_on_netflix() {
        let page = |id: &str| {
            let media_id = Some(id.to_owned());
            PlaybackState {
                media_id,
                ..Default::default()
            }
            .watch_page()
        };
        assert_eq!(
            page("netflix:80000001").as_deref(),
            Some("https://www.netflix.com/watch/80000001")
        );
        for id in [
            "netflix:",
            "netflix:12/../../x",
            "netflix:1?a=b",
            "html5:demo",
            "80000001",
            "netflix:12345678901234567",
        ] {
            assert_eq!(page(id), None, "{id}");
        }
        assert_eq!(PlaybackState::default().watch_page(), None);
    }

    #[test]
    fn a_code_is_shown_to_the_person_and_to_nobody_else() {
        let code = PairingCode {
            code: "7Q4M01KX".into(),
            expires_at: 5,
        };
        assert_eq!(code.in_parts(), "7Q4M-01KX");
        assert!(!format!("{code:?}").contains("7Q4M"));
        assert_eq!(
            PairingCode {
                code: String::new(),
                expires_at: 0
            }
            .in_parts(),
            ""
        );
    }
}
