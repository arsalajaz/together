use crate::ids::{ConnectionId, ParticipantId, SessionId};
use crate::room::ClientKind;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerAddress {
    pub participant_id: ParticipantId,
    pub client: ClientKind,
}

impl PeerAddress {
    pub fn web(participant_id: ParticipantId) -> Self {
        Self {
            participant_id,
            client: ClientKind::Web,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SdpKind {
    Offer,
    Answer,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Description {
    #[serde(rename = "type")]
    pub kind: SdpKind,
    pub sdp: String,
}

/// SDP holds addresses and fingerprints: only its kind and size are printed.
impl fmt::Debug for Description {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}({} bytes)", self.kind, self.sdp.len())
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub candidate: String,
    #[serde(default)]
    pub sdp_mid: Option<String>,
    #[serde(default)]
    pub sdp_m_line_index: Option<u32>,
    #[serde(default)]
    pub username_fragment: Option<String>,
}

/// Candidates are network addresses.
impl fmt::Debug for Candidate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Candidate(redacted)")
    }
}

/// One signaling message, in either direction. `peer` is `to` when sent and `from` when received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signal {
    pub session_id: SessionId,
    pub connection_id: ConnectionId,
    pub peer: PeerAddress,
    pub body: SignalBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignalBody {
    Description(Description),
    /// `None` is end-of-candidates.
    Candidate(Option<Candidate>),
    /// "Send me a new offer": restart ICE, or start over when the connection id is unknown.
    Restart,
    /// The other side closed this connection.
    Disconnect,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Outgoing<'a> {
    session_id: &'a SessionId,
    connection_id: &'a ConnectionId,
    to: &'a PeerAddress,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<&'a Description>,
    /// Present-and-null means end-of-candidates, so absent and null must differ.
    #[serde(skip_serializing_if = "Option::is_none")]
    candidate: Option<Option<&'a Candidate>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Incoming {
    session_id: SessionId,
    connection_id: ConnectionId,
    from: PeerAddress,
    description: Option<Description>,
    #[serde(default)]
    candidate: Option<Candidate>,
}

/// How large a camera's picture a member of a call sends and wants, from 0, as large as it gets,
/// to 5, none at all. Not kept by the server, which only passes it on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallQuality {
    pub send: u8,
    pub receive: u8,
    /// How badly the other side's voice and picture arrive.
    pub congestion: u8,
    /// The same in more detail, 5 to 7, when the network is the reason. Older apps leave them out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send_network: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receive_network: Option<u8>,
}

/// `call:quality`, as it is sent.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallQualityRequest<'a> {
    pub session_id: &'a SessionId,
    pub to: PeerAddress,
    #[serde(flatten)]
    pub quality: CallQuality,
}

/// `call:quality`, as it arrives.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallQualityMessage {
    pub session_id: SessionId,
    pub from: PeerAddress,
    #[serde(flatten)]
    pub quality: CallQuality,
}

pub const SIGNAL_EVENTS: [&str; 5] = [
    "webrtc:offer",
    "webrtc:answer",
    "webrtc:ice-candidate",
    "webrtc:restart",
    "webrtc:disconnect",
];

impl Signal {
    pub fn event(&self) -> &'static str {
        match &self.body {
            SignalBody::Description(d) if d.kind == SdpKind::Offer => "webrtc:offer",
            SignalBody::Description(_) => "webrtc:answer",
            SignalBody::Candidate(_) => "webrtc:ice-candidate",
            SignalBody::Restart => "webrtc:restart",
            SignalBody::Disconnect => "webrtc:disconnect",
        }
    }

    pub fn to_payload(&self) -> serde_json::Value {
        let (description, candidate) = match &self.body {
            SignalBody::Description(d) => (Some(d), None),
            SignalBody::Candidate(c) => (None, Some(c.as_ref())),
            SignalBody::Restart | SignalBody::Disconnect => (None, None),
        };
        serde_json::to_value(Outgoing {
            session_id: &self.session_id,
            connection_id: &self.connection_id,
            to: &self.peer,
            description,
            candidate,
        })
        .unwrap_or_default()
    }

    /// Reads a relayed message. `None` when it is malformed or not a signaling event.
    pub fn from_event(event: &str, payload: &serde_json::Value) -> Option<Self> {
        if !SIGNAL_EVENTS.contains(&event) {
            return None;
        }
        let message = Incoming::deserialize(payload).ok()?;
        let body = match event {
            "webrtc:offer" | "webrtc:answer" => {
                let description = message.description?;
                let expected = if event == "webrtc:offer" {
                    SdpKind::Offer
                } else {
                    SdpKind::Answer
                };
                if description.kind != expected {
                    return None;
                }
                SignalBody::Description(description)
            }
            "webrtc:ice-candidate" => SignalBody::Candidate(message.candidate),
            "webrtc:restart" => SignalBody::Restart,
            _ => SignalBody::Disconnect,
        };
        Some(Self {
            session_id: message.session_id,
            connection_id: message.connection_id,
            peer: message.from,
            body,
        })
    }
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct IceServer {
    pub urls: Vec<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub credential: Option<String>,
}

impl fmt::Debug for IceServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "IceServer({} urls)", self.urls.len())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IceServers {
    pub ice_servers: Vec<IceServer>,
    /// When the TURN credentials stop working (ms since the epoch); `None` without TURN.
    pub expires_at: Option<u64>,
}

/// What a member needs to reach the call server (`call:livekit:token`). Good for two minutes.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallServerAccess {
    pub url: String,
    pub token: String,
    /// Everything has to be encrypted with this. The call server never sees it.
    #[serde(default)]
    pub e2ee_key: Option<String>,
}

impl fmt::Debug for CallServerAccess {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let encrypted = self.e2ee_key.is_some();
        write!(f, "CallServerAccess(encrypted: {encrypted})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn access_to_the_call_server_shows_nothing_secret() {
        let access: CallServerAccess = serde_json::from_value(json!({
            "url": "wss://calls.example", "token": "a.secret.token", "e2eeKey": "a-secret-key",
        }))
        .expect("as the server sends it");
        assert_eq!(access.e2ee_key.as_deref(), Some("a-secret-key"));
        assert_eq!(format!("{access:?}"), "CallServerAccess(encrypted: true)");
        let open = json!({ "url": "wss://calls.example", "token": "t", "e2eeKey": null });
        let open: CallServerAccess = serde_json::from_value(open).expect("without encryption");
        assert_eq!(open.e2ee_key, None);
    }

    fn signal(body: SignalBody) -> Signal {
        Signal {
            session_id: SessionId::parse("ssssssssssssssss").expect("valid"),
            connection_id: ConnectionId::parse("connection-1").expect("valid"),
            peer: PeerAddress::web(ParticipantId::parse("bbbbbbbbbbbbbbbb").expect("valid")),
            body,
        }
    }

    #[test]
    fn writes_the_schemas_shapes() {
        let candidate = Candidate {
            candidate: "candidate:1 1 udp 1 192.0.2.1 9 typ host".into(),
            sdp_mid: Some("0".into()),
            sdp_m_line_index: Some(0),
            username_fragment: None,
        };
        let sent = signal(SignalBody::Candidate(Some(candidate)));
        assert_eq!(sent.event(), "webrtc:ice-candidate");
        assert_eq!(
            sent.to_payload(),
            json!({
                "sessionId": "ssssssssssssssss", "connectionId": "connection-1",
                "to": { "participantId": "bbbbbbbbbbbbbbbb", "client": "web" },
                "candidate": {
                    "candidate": "candidate:1 1 udp 1 192.0.2.1 9 typ host",
                    "sdpMid": "0", "sdpMLineIndex": 0, "usernameFragment": null
                }
            })
        );
        let end = signal(SignalBody::Candidate(None)).to_payload();
        assert!(end.as_object().expect("object").contains_key("candidate"));
        let restart = signal(SignalBody::Restart).to_payload();
        assert!(
            !restart
                .as_object()
                .expect("object")
                .contains_key("candidate")
        );
    }

    #[test]
    fn reads_relayed_messages_and_drops_malformed_ones() {
        let base = json!({
            "sessionId": "ssssssssssssssss", "connectionId": "connection-1",
            "from": { "participantId": "bbbbbbbbbbbbbbbb", "client": "web" }
        });
        let mut offer = base.clone();
        offer["description"] = json!({ "type": "offer", "sdp": "v=0" });
        let read = Signal::from_event("webrtc:offer", &offer).expect("valid");
        assert!(matches!(read.body, SignalBody::Description(d) if d.kind == SdpKind::Offer));
        // An answer sent as an offer, a missing body, an unrelated event.
        assert!(Signal::from_event("webrtc:answer", &offer).is_none());
        assert!(Signal::from_event("webrtc:offer", &base).is_none());
        assert!(Signal::from_event("room:state", &base).is_none());
        let end = Signal::from_event("webrtc:ice-candidate", &base).expect("valid");
        assert_eq!(end.body, SignalBody::Candidate(None));
    }

    #[test]
    fn nothing_sensitive_is_printed() {
        let sent = signal(SignalBody::Description(Description {
            kind: SdpKind::Offer,
            sdp: "c=IN IP4 192.0.2.1".into(),
        }));
        assert!(!format!("{sent:?}").contains("192.0.2.1"));
    }
}
