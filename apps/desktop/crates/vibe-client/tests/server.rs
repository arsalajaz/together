//! The client against the real server (`apps/server`), started by each test.

use serde_json::json;
use std::time::Duration;
use vibe_client::{ClientEvent, ConnectionStatus, RoomClient, ServerConfig};
use vibe_protocol::invite::{invite_link, parse_invite};
use vibe_protocol::playback::PairingCode;
use vibe_protocol::room::{ParticipantStatus, ViewingMode};
use vibe_protocol::signaling::{PeerAddress, Signal, SignalBody};
use vibe_protocol::{ConnectionId, ErrorCode, RoomId};
use vibe_testkit::{Companion, TestServer, eventually, next_event};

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
async fn the_way_to_the_server_is_measured_soon_and_again_after_a_reconnect() {
    let server = TestServer::start();
    let alice = server.client();
    let mut events = alice.subscribe();
    alice.create("Alice").await.expect("creates");
    let measured = |e| matches!(e, ClientEvent::Clock).then_some(());
    next_event(&mut events, "the first answer", measured).await;
    let trip = alice.round_trip_ms().expect("measured");
    assert!((0.0..1_000.0).contains(&trip), "{trip} ms on one computer");
    let offset = alice.clock_offset_ms();
    assert!(offset.abs() < 1_000.0, "{offset} ms: it is the same clock");

    alice.interrupt();
    let resumed = |e| matches!(e, ClientEvent::Resumed).then_some(());
    next_event(&mut events, "resumed", resumed).await;
    next_event(&mut events, "another answer", measured).await;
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

#[tokio::test(flavor = "multi_thread")]
async fn the_host_decides_about_the_room_and_can_pass_that_on() {
    let server = TestServer::start();
    let (alice, bob, room) = pair(&server).await;
    let id = |client: &RoomClient| client.participant_id().expect("in the room");
    let ask = async |client: &RoomClient, event, payload| {
        client.request::<serde_json::Value>(event, payload).await
    };
    assert_eq!(alice.room().expect("room").participant_limit, 8);

    // A guest cannot, and nothing changes.
    let patch = json!({ "settings": { "autoSync": false, "maxParticipants": 3 } });
    let refused = ask(&bob, "room:settings:update", patch.clone()).await;
    assert_eq!(refused.expect_err("a guest").code, ErrorCode::Forbidden);
    assert!(alice.room().expect("room").settings.auto_sync);

    ask(&alice, "room:settings:update", patch)
        .await
        .expect("the host");
    ask(&alice, "room:lock", json!({ "locked": true }))
        .await
        .expect("the host");
    eventually("Bob sees the settings", || {
        let settings = bob.room().expect("room").settings.clone();
        settings.locked && !settings.auto_sync && settings.max_participants == 3
    })
    .await;
    assert!(
        bob.room().expect("room").settings.sync_buffering,
        "left alone"
    );
    let carol = server.client();
    let refused = carol.join(&room, "Carol").await.expect_err("locked");
    assert_eq!(refused.code, ErrorCode::RoomLocked);

    // Whoever is in the room keeps the place, locked or not.
    bob.interrupt();
    eventually("Bob is back", || {
        bob.status() == ConnectionStatus::Connected
    })
    .await;
    assert_eq!(people(&bob), 2);

    ask(
        &alice,
        "room:owner:transfer",
        json!({ "participantId": id(&bob) }),
    )
    .await
    .expect("the host");
    eventually("Bob is the host", || {
        bob.room().expect("room").owner_id == Some(id(&bob))
    })
    .await;
    let refused = ask(&alice, "room:lock", json!({ "locked": false })).await;
    assert_eq!(refused.expect_err("a guest now").code, ErrorCode::Forbidden);

    // A name is trimmed, and a bad one changes nothing.
    ask(
        &alice,
        "participant:update",
        json!({ "displayName": " \u{c9}va " }),
    )
    .await
    .expect("a name");
    let name = || {
        let room = bob.room().expect("room");
        let alice = room.participant(&id(&alice)).expect("is there");
        alice.display_name.clone()
    };
    eventually("Bob reads the name", || name() == "Éva").await;
    let long = json!({ "displayName": "x".repeat(33) });
    let refused = ask(&alice, "participant:update", long).await;
    assert_eq!(
        refused.expect_err("too long").code,
        ErrorCode::ValidationFailed
    );
    assert_eq!(name(), "Éva");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_extension_joins_as_the_person_whose_code_it_was_given() {
    let server = TestServer::start();
    let (alice, bob, _) = pair(&server).await;
    let me = alice.participant_id().expect("in the room");
    let code = |client: &RoomClient| {
        let client = client.clone();
        async move {
            client
                .request::<PairingCode>("pairing:create", json!({}))
                .await
                .expect("a code")
        }
    };
    let has_extension = |client: &RoomClient| {
        let room = client.room().expect("in a room");
        room.participant(&me).is_some_and(|me| me.has_extension())
    };

    // Not even Vibe's own website can use a code.
    let first = code(&alice).await;
    let website = Companion::from_the_website(&server.config()).await;
    let refused = website.pair(&first.in_parts()).await.expect_err("refused");
    assert_eq!(refused.code, ErrorCode::Forbidden);

    let extension = Companion::new(&server.config()).await;
    let grant = extension.pair(&first.in_parts()).await.expect("pairs");
    assert_eq!(grant.participant_id, me);
    eventually("Bob sees the extension", || has_extension(&bob)).await;
    assert_eq!(people(&bob), 2, "still two people, in a room for two");
    let again = Companion::new(&server.config()).await;
    let refused = again.pair(&first.code).await.expect_err("used already");
    assert_eq!(refused.code, ErrorCode::PairingInvalid);

    // What the player does arrives by itself.
    let mode = json!({ "mode": "netflix" });
    extension
        .ask("room:mode:change", mode)
        .await
        .expect("switches");
    extension
        .plays("A film", true, 40.0)
        .await
        .expect("reports");
    let play = json!({
        "commandId": "abcdefgh", "baseRevision": 0, "mediaId": "netflix:80000001",
        "title": "A film", "positionSeconds": 60.0, "playing": true
    });
    extension
        .ask("netflix:media:change", play)
        .await
        .expect("plays");
    eventually("the room plays it", || {
        alice.room().is_some_and(|room| {
            let position = room.playback.position(alice.server_now());
            room.playback.title.as_deref() == Some("A film")
                && room.playback.playing
                && (60.0..70.0).contains(&position)
                && room.participant(&me).is_some_and(|me| me.playback.ready)
        })
    })
    .await;

    // The app disconnects it, and can connect it again.
    let () = alice.request("pairing:end", json!({})).await.expect("ends");
    eventually("the extension is gone", || extension.is_gone()).await;
    eventually("Bob sees that", || !has_extension(&bob)).await;
    again.pair(&code(&alice).await.code).await.expect("pairs");
    eventually("Bob sees the other one", || has_extension(&bob)).await;

    // Whoever leaves takes the extension along.
    alice.leave().await;
    eventually("it is gone too", || again.is_gone()).await;
    eventually("Bob is alone", || people(&bob) == 1).await;
}
