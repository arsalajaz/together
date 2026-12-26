use crate::ids::{ParticipantId, RoomId, SessionId, SessionToken};
use crate::quality::QualitySettings;
use serde::{Deserialize, Serialize};

/// This client always takes part as a `web` client: the server reserves calls for that role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClientKind {
    Web,
    Extension,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewingMode {
    Screen,
    Netflix,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParticipantStatus {
    Connected,
    Disconnected,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    pub id: ParticipantId,
    pub display_name: String,
    pub status: ParticipantStatus,
    pub clients: Vec<ClientKind>,
    pub joined_at: u64,
}

impl Participant {
    /// Can receive media: connected through a client that watches and calls.
    pub fn is_reachable(&self) -> bool {
        self.status == ParticipantStatus::Connected && self.clients.contains(&ClientKind::Web)
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomSettings {
    pub max_participants: u32,
    pub locked: bool,
    pub host_only_controls: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptureSource {
    Tab,
    Window,
    Screen,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenStatus {
    #[default]
    Idle,
    Live,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenState {
    pub status: ScreenStatus,
    pub session_id: Option<SessionId>,
    pub presenter_id: Option<ParticipantId>,
    pub presenter_client: Option<ClientKind>,
    pub source: Option<CaptureSource>,
    pub audio: bool,
    pub quality: Option<QualitySettings>,
    pub started_at: Option<u64>,
    pub invited_presenter_id: Option<ParticipantId>,
}

impl ScreenState {
    /// The running share: its session and who presents it, from which client.
    pub fn live(&self) -> Option<(&SessionId, &ParticipantId, ClientKind)> {
        if self.status != ScreenStatus::Live {
            return None;
        }
        Some((
            self.session_id.as_ref()?,
            self.presenter_id.as_ref()?,
            self.presenter_client?,
        ))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallMember {
    pub participant_id: ParticipantId,
    pub audio: bool,
    pub video: bool,
    pub joined_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CallTransport {
    #[default]
    Mesh,
    Livekit,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallState {
    pub session_id: Option<SessionId>,
    pub members: Vec<CallMember>,
    pub started_at: Option<u64>,
    pub transport: CallTransport,
}

impl CallState {
    pub fn member(&self, id: &ParticipantId) -> Option<&CallMember> {
        self.members.iter().find(|m| &m.participant_id == id)
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomState {
    pub id: RoomId,
    pub owner_id: Option<ParticipantId>,
    pub mode: ViewingMode,
    pub participants: Vec<Participant>,
    pub screen: ScreenState,
    pub call: CallState,
    pub settings: RoomSettings,
    /// Grows with every change. An older snapshot never replaces a newer one.
    pub revision: u64,
    /// Server clock when this snapshot was made, in milliseconds.
    pub server_time: u64,
}

impl RoomState {
    pub fn participant(&self, id: &ParticipantId) -> Option<&Participant> {
        self.participants.iter().find(|p| &p.id == id)
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionGrant {
    pub room_id: RoomId,
    pub participant_id: ParticipantId,
    pub session_token: SessionToken,
    pub session_expires_at: u64,
    pub state: RoomState,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRefresh {
    pub session_token: SessionToken,
    pub session_expires_at: u64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomPreview {
    pub host_name: Option<String>,
    pub participant_count: u32,
    pub max_participants: u32,
    pub mode: ViewingMode,
    pub locked: bool,
    pub full: bool,
    pub sharing: bool,
    pub in_call: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScreenStartRequest {
    pub source: CaptureSource,
    pub audio: bool,
    pub quality: QualitySettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CallMedia {
    pub audio: bool,
    pub video: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    pub(crate) fn sample() -> serde_json::Value {
        json!({
            "id": "abcdefghijklmnopqrst_-",
            "ownerId": "aaaaaaaaaaaaaaaa",
            "mode": "screen",
            "participants": [{
                "id": "aaaaaaaaaaaaaaaa", "displayName": "Alice", "status": "connected",
                "clients": ["web"], "joinedAt": 1, "disconnectedAt": null,
                "playback": { "available": false }
            }],
            "screen": {
                "status": "live", "sessionId": "ssssssssssssssss",
                "presenterId": "aaaaaaaaaaaaaaaa", "presenterClient": "web", "source": "window",
                "audio": true,
                "quality": { "presetId": "720p30", "priority": "motion", "maxBitrateKbps": null, "codec": "auto" },
                "startedAt": 5, "invitedPresenterId": null
            },
            "call": { "sessionId": null, "members": [], "startedAt": null, "transport": "mesh" },
            "playback": { "revision": 0 },
            "settings": {
                "maxParticipants": 2, "locked": false, "hostOnlyControls": false,
                "syncBuffering": true, "autoSync": true
            },
            "participantLimit": 8, "createdAt": 1, "expiresAt": null, "revision": 7, "serverTime": 9
        })
    }

    #[test]
    fn reads_a_room_state_and_ignores_what_it_does_not_use() {
        let room: RoomState = serde_json::from_value(sample()).expect("parses");
        let (_, presenter, client) = room.screen.live().expect("live");
        assert_eq!(client, ClientKind::Web);
        assert!(
            room.participant(presenter)
                .expect("in the room")
                .is_reachable()
        );
        assert_eq!(room.call.transport, CallTransport::Mesh);
    }

    #[test]
    fn unknown_modes_and_transports_are_kept_apart_rather_than_failing() {
        let mut value = sample();
        value["mode"] = json!("hologram");
        value["call"]["transport"] = json!("carrier-pigeon");
        let room: RoomState = serde_json::from_value(value).expect("parses");
        assert_eq!(room.mode, ViewingMode::Unknown);
        assert_eq!(room.call.transport, CallTransport::Unknown);
    }
}
