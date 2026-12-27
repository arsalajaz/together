//! Rooms for tests, as the server describes them.

use serde_json::json;
use vibe_protocol::room::RoomState;

fn id(index: usize) -> String {
    format!("{index:016}")
}

/// Everybody is connected through the app. The first is the host.
pub fn room(names: &[&str]) -> RoomState {
    let people = names.iter().enumerate().map(|(index, name)| {
        json!({
            "id": id(index), "displayName": name, "status": "connected", "clients": ["web"],
            "joinedAt": index, "disconnectedAt": null
        })
    });
    serde_json::from_value(json!({
        "id": "abcdefghijklmnopqrst_-",
        "ownerId": names.first().map(|_| id(0)),
        "mode": "screen",
        "participants": people.collect::<Vec<_>>(),
        "screen": {
            "status": "idle", "sessionId": null, "presenterId": null, "presenterClient": null,
            "source": null, "audio": false, "quality": null, "startedAt": null,
            "invitedPresenterId": null
        },
        "call": { "sessionId": null, "members": [], "startedAt": null, "transport": "mesh" },
        "settings": {
            "maxParticipants": 4, "locked": false, "hostOnlyControls": false,
            "syncBuffering": true, "autoSync": true
        },
        "participantLimit": 8, "revision": 1, "serverTime": 1
    }))
    .expect("a room")
}

pub mod person {
    use super::{RoomState, id, json};

    pub fn shares(room: &mut RoomState, index: usize) {
        room.screen = serde_json::from_value(json!({
            "status": "live", "sessionId": "ssssssssssssssss", "presenterId": id(index),
            "presenterClient": "web", "source": "window", "audio": true, "quality": null,
            "startedAt": 5, "invitedPresenterId": null
        }))
        .expect("a share");
    }
    /// Everybody of these is in the call, in this order.
    pub fn talk(room: &mut RoomState, people: &[usize]) {
        let members = people.iter().map(|index| {
            json!({ "participantId": id(*index), "client": "web", "audio": true, "video": false,
                "joinedAt": 6 })
        });
        room.call = serde_json::from_value(json!({
            "sessionId": "cccccccccccccccc", "members": members.collect::<Vec<_>>(),
            "startedAt": 6, "transport": "mesh"
        }))
        .expect("a call");
    }
}
