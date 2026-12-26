//! The client against the real server (`apps/server`), started by each test.

use serde_json::json;
use std::time::Duration;
use vibe_client::{ClientEvent, ConnectionStatus, RoomClient, ServerConfig};
use vibe_protocol::invite::{invite_link, parse_invite};
use vibe_protocol::room::{ParticipantStatus, ViewingMode};
use vibe_protocol::signaling::{PeerAddress, Signal, SignalBody};
use vibe_protocol::{ConnectionId, ErrorCode, RoomId};
use vibe_testkit::{TestServer, eventually, next_event};

async fn pair(server: &TestServer) -> (RoomClient, RoomClient, RoomId) {
    let (alice, bob) = (server.client(), server.client());
    alice.create("Alice").await.expect("creates");
    let room = alice.room().expect("in a room").id.clone();
    bob.join(&room, "Bob").await.expect("joins");
    eventually("Alice sees Bob", || people(&alice) == 2).await;
    (alice, bob, room)
}

fn people(client: &RoomClient) -> usize {
    client.room().map_or(0, |room| room.participants.len())
}

#[tokio::test(flavor = "multi_thread")]
async fn two_people_meet_through_an_invitation_and_chat() {
    let server = TestServer::start();
    let (alice, bob) = (server.client(), server.client());
    alice.create("Alice").await.expect("creates");
    alice.send_chat("early").await.expect("sends");

    let web = &server.config().web_url;
    let link = invite_link(web, &alice.room().expect("room").id);
    let room = parse_invite(&link, web).expect("a valid invitation");
    let preview = bob.preview(&room).await.expect("previews");
    assert_eq!(preview.host_name.as_deref(), Some("Alice"));
    assert!(!preview.full);
    bob.join(&room, "Bob").await.expect("joins");

    eventually("Bob gets the history", || bob.chat().len() == 1).await;
    bob.send_chat("  hello  ").await.expect("sends");
    alice.send_chat("hi").await.expect("sends");
    for client in [&alice, &bob] {
        eventually("everyone has every message", || client.chat().len() == 3).await;
        let texts: Vec<_> = client.chat().into_iter().map(|m| m.text).collect();
        assert_eq!(texts, ["early", "hello", "hi"]);
    }
    let error = bob.send_chat(&"x".repeat(501)).await.expect_err("too long");
    assert_eq!(error.code, ErrorCode::ValidationFailed);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reconnect_resumes_the_same_person_without_duplicates() {
    let server = TestServer::start();
    let (alice, bob, _) = pair(&server).await;
    bob.send_chat("before").await.expect("sends");
    let me = bob.participant_id();
    let mut events = bob.subscribe();

    for _ in 0..3 {
        bob.interrupt();
        next_event(&mut events, "reconnecting", |e| {
            matches!(e, ClientEvent::Status(ConnectionStatus::Reconnecting)).then_some(())
        })
        .await;
        alice.send_chat("while away").await.expect("sends");
        next_event(&mut events, "resumed", |e| {
            matches!(e, ClientEvent::Resumed).then_some(())
        })
        .await;
    }
    assert_eq!(bob.participant_id(), me);
    eventually("missed messages arrive once", || bob.chat().len() == 4).await;
    for client in [&alice, &bob] {
        eventually("two connected people", || {
            client.room().is_some_and(|room| {
                room.participants.len() == 2
                    && room
                        .participants
                        .iter()
                        .all(|p| p.status == ParticipantStatus::Connected)
            })
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn leaving_clears_everything_and_frees_the_place() {
    let server = TestServer::start();
    let (alice, bob, room) = pair(&server).await;
    let mut events = bob.subscribe();
    bob.leave().await;
    next_event(&mut events, "ended", |e| {
        matches!(e, ClientEvent::Ended(None)).then_some(())
    })
    .await;
    assert!(bob.room().is_none() && bob.participant_id().is_none() && bob.chat().is_empty());
    assert_eq!(bob.status(), ConnectionStatus::Idle);
    eventually("Alice is alone", || people(&alice) == 1).await;
    // The same app can come back, as somebody new.
    bob.join(&room, "Bob again").await.expect("joins again");
    eventually("Alice sees Bob again", || people(&alice) == 2).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_restart_ends_the_session_with_a_reason() {
    let mut server = TestServer::start();
    let (alice, _bob, _) = pair(&server).await;
    let mut events = alice.subscribe();
    server.restart();
    let reason = next_event(&mut events, "the room is gone", |e| match e {
        ClientEvent::Ended(reason) => Some(reason),
        _ => None,
    })
    .await;
    // The restarted server signs tokens with a new secret, so it may reject the token first.
    assert!(
        matches!(
            reason,
            Some(ErrorCode::RoomNotFound | ErrorCode::SessionInvalid)
        ),
        "{reason:?}"
    );
    assert!(alice.room().is_none());
    alice
        .create("Alice")
        .await
        .expect("a new room works at once");
}

#[tokio::test(flavor = "multi_thread")]
async fn refusals_have_their_own_reasons() {
    let server = TestServer::start();
    let (alice, _bob, room) = pair(&server).await;
    let carol = server.client();
    let refused = |result: Result<(), vibe_protocol::AppError>| result.expect_err("refused").code;

    assert!(carol.preview(&room).await.expect("previews").full);
    assert_eq!(
        refused(carol.join(&room, "Carol").await),
        ErrorCode::RoomFull
    );
    let nowhere = RoomId::parse("AAAAAAAAAAAAAAAAAAAAAA").expect("valid");
    assert_eq!(
        refused(carol.join(&nowhere, "Carol").await),
        ErrorCode::RoomNotFound
    );
    assert_eq!(
        refused(alice.create("Alice").await),
        ErrorCode::AlreadyInRoom
    );

    alice
        .request::<()>("room:lock", json!({ "locked": true }))
        .await
        .expect("locks");
    assert_eq!(
        refused(carol.join(&room, "Carol").await),
        ErrorCode::RoomLocked
    );

    let old = RoomClient::with_protocol_version(server.config(), 999);
    assert_eq!(
        refused(old.create("Old").await),
        ErrorCode::ProtocolMismatch
    );

    let server_url = server.config().server_url;
    let other = ServerConfig::new(Some("https://evil.example"), Some(server_url.as_str()));
    let stranger = RoomClient::new(other.expect("valid"));
    let offline = ServerConfig::new(None, Some("http://127.0.0.1:9")).expect("valid");
    let offline = RoomClient::new(offline);
    let started = std::time::Instant::now();
    let (stranger, offline) = tokio::join!(stranger.create("Stranger"), offline.create("Offline"));
    assert!(stranger.is_err() && offline.is_err());
    assert!(started.elapsed() < Duration::from_secs(12));
}

#[tokio::test(flavor = "multi_thread")]
async fn being_removed_or_replaced_is_told_apart_from_a_lost_connection() {
    let server = TestServer::start();
    let (alice, bob, _) = pair(&server).await;
    let mut events = bob.subscribe();
    let id = bob.participant_id().expect("in the room");
    alice
        .request::<()>("participant:remove", json!({ "participantId": id }))
        .await
        .expect("removes");
    let reason = next_event(&mut events, "ended", |e| match e {
        ClientEvent::Ended(reason) => Some(reason),
        _ => None,
    })
    .await;
    assert_eq!(reason, Some(ErrorCode::RemovedFromRoom));
    // It does not fight its way back in.
    eventually("idle", || bob.status() == ConnectionStatus::Idle).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn state_follows_the_server_and_signals_are_relayed() {
    let server = TestServer::start();
    let (alice, bob, _) = pair(&server).await;
    let screen: vibe_protocol::room::ScreenState = alice
        .request(
            "screen:start",
            json!({
                "source": "window", "audio": false,
                "quality": vibe_protocol::quality::QualitySettings::default(),
            }),
        )
        .await
        .expect("starts");
    let session_id = screen.session_id.expect("live");
    eventually("Bob sees the share", || {
        bob.room()
            .is_some_and(|r| r.screen.session_id.as_ref() == Some(&session_id))
    })
    .await;

    let mut events = bob.subscribe();
    let to = PeerAddress::web(bob.participant_id().expect("in the room"));
    let connection_id = ConnectionId::parse("connection-1").expect("valid");
    alice.send_signal(&Signal {
        session_id: session_id.clone(),
        connection_id: connection_id.clone(),
        peer: to,
        body: SignalBody::Candidate(None),
    });
    let signal = next_event(&mut events, "a signal", |e| match e {
        ClientEvent::Signal(signal) => Some(signal),
        _ => None,
    })
    .await;
    assert_eq!(signal.connection_id, connection_id);
    assert_eq!(Some(signal.peer.participant_id), alice.participant_id());
    assert_eq!(signal.body, SignalBody::Candidate(None));

    alice
        .request::<()>("room:mode:change", json!({ "mode": "netflix" }))
        .await
        .expect("changes");
    eventually("the share ended with the mode", || {
        bob.room()
            .is_some_and(|r| r.mode == ViewingMode::Netflix && r.screen.live().is_none())
    })
    .await;
}
