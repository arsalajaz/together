//! Calls of three or more, with and without a call server. Everybody uses the real app's code;
//! the servers are the real ones.

#![allow(clippy::print_stdout)] // Measurements, shown with `--nocapture`.

mod common;

use common::{Devices, Others, camera, camera_as, engine, join, microphone};
use libwebrtc::audio_frame::AudioFrame;
use libwebrtc::audio_source::native::NativeAudioSource;
use libwebrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use livekit::options::TrackPublishOptions;
use livekit::prelude::{LocalAudioTrack, LocalTrack, TrackSource};
use std::time::Duration;
use vibe_capture::synthetic::Tone;
use vibe_client::{ConnectionStatus, RoomClient};
use vibe_media::{Call, CallEnd, CallMode, CallPhase, CallView, Engine, Joining, MediaError};
use vibe_protocol::ErrorCode;
use vibe_protocol::room::CallTransport;
use vibe_protocol::signaling::CallServerAccess;
use vibe_testkit::{CallServer, TestServer, eventually, eventually_within};

/// The engine's meter takes the peak of a tenth of a second and shows it for the next one, so it
/// still counts what has just stopped for four looks, or five. If both ways played for as long as
/// both are open, it would be forty. A voice adds eight times this between two looks.
const QUIET: f64 = 0.000_5;

/// The server waits this long before it moves a small call back.
const SHRINKING: Duration = Duration::from_secs(15);

struct Person {
    name: &'static str,
    client: RoomClient,
    engine: Engine,
    tone: f32,
    call: Call,
    others: Others,
}

impl Person {
    /// Joins the call with a camera and a microphone.
    async fn new(
        (name, tone): (&'static str, f32),
        client: RoomClient,
        engine: Engine,
        devices: &Devices,
    ) -> Self {
        let voice = microphone(&engine, devices, tone);
        let camera = camera(&engine, devices);
        let (call, others) = join(&engine, &client, Some(voice), Some(camera)).await;
        Self {
            name,
            client,
            engine,
            tone,
            call,
            others,
        }
    }

    fn view(&self) -> CallView {
        self.call.view().borrow().clone()
    }

    /// Reaches this many others, all of them this way.
    fn reaches(&self, others: usize, by_server: bool) -> bool {
        let view = self.view();
        view.members.len() == others
            && view
                .members
                .iter()
                .all(|m| m.phase == CallPhase::Connected && m.by_server == by_server)
    }
}

const PEOPLE: [(&str, f32); 3] = [("Alice", 500.0), ("Bob", 900.0), ("Carol", 1_700.0)];

/// Everybody in one room, nobody in a call yet.
async fn room(server: &TestServer) -> Vec<RoomClient> {
    let clients: Vec<_> = PEOPLE.iter().map(|_| server.client()).collect();
    clients[0].create("Alice").await.expect("creates");
    let room = clients[0].room().expect("in a room").id.clone();
    for (client, (name, _)) in clients.iter().zip(PEOPLE).skip(1) {
        client.join(&room, name).await.expect("joins");
    }
    clients
}

fn three(clients: Vec<RoomClient>) -> [RoomClient; 3] {
    <[RoomClient; 3]>::try_from(clients).ok().expect("three")
}

async fn everybody_reaches(people: &[&Person], by_server: bool) {
    let others = people.len() - 1;
    for person in people {
        let what = format!("{} reaches {others}, by server: {by_server}", person.name);
        eventually_within(Duration::from_secs(20), &what, || {
            person.reaches(others, by_server)
        })
        .await;
    }
}

/// Everybody sees everybody else move, and hears their voice and not their own.
async fn everybody_meets(people: &[&Person]) {
    for person in people {
        for other in people.iter().filter(|other| other.name != person.name) {
            let (eye, ear) = person.others.of(&other.client);
            eye.sees_motion(&format!("{} sees {}", person.name, other.name))
                .await;
            ear.hears(other.tone, &format!("{} hears {}", person.name, other.name))
                .await;
            assert!(ear.strength(person.tone) < 0.002, "an echo");
        }
    }
}

fn transport(client: &RoomClient) -> CallTransport {
    client.room().expect("in a room").call.transport
}

#[tokio::test(flavor = "multi_thread")]
async fn three_people_without_a_call_server() {
    let server = TestServer::with_env(&[("ROOM_MAX_PARTICIPANTS", "4")]);
    let devices = Devices::default();
    let mut people = Vec::new();
    for (who, client) in PEOPLE.into_iter().zip(room(&server).await) {
        people.push(Person::new(who, client, engine(), &devices).await);
    }
    let [alice, bob, carol] = &people[..] else {
        unreachable!("three")
    };
    everybody_reaches(&[alice, bob, carol], false).await;
    everybody_meets(&[alice, bob, carol]).await;
    assert_eq!(transport(&alice.client), CallTransport::Mesh);

    // One leaves: the other two go on.
    bob.call.leave().await;
    everybody_reaches(&[alice, carol], false).await;
    everybody_meets(&[alice, carol]).await;
    assert_eq!(devices.running(), 4, "a camera and a microphone each");

    // And comes back.
    let who = (bob.name, bob.tone);
    let bob = Person::new(who, bob.client.clone(), bob.engine.clone(), &devices).await;
    everybody_reaches(&[alice, &bob, carol], false).await;
    everybody_meets(&[alice, &bob, carol]).await;
}

/// From two to three and back, over the two ways. Nobody is cut off, and nobody is heard twice.
async fn grows_and_shrinks(encrypted: bool) {
    let Some(calls) = CallServer::start() else {
        return;
    };
    let mut env = vec![("ROOM_MAX_PARTICIPANTS", "4")];
    env.extend(calls.env());
    if encrypted {
        env.push(("LIVEKIT_E2EE", "true"));
    }
    let server = TestServer::with_env(&env);
    let devices = Devices::default();
    let [a, b, c] = three(room(&server).await);
    let alice = Person::new(PEOPLE[0], a, engine(), &devices).await;
    let bob = Person::new(PEOPLE[1], b, engine(), &devices).await;
    everybody_reaches(&[&alice, &bob], false).await;
    everybody_meets(&[&alice, &bob]).await;

    // Bob is muted while the call moves, and must stay so.
    bob.call.set_microphone_on(false);
    let (_, his_voice) = alice.others.of(&bob.client);
    his_voice.stops_hearing(bob.tone, "Bob is muted").await;

    let carol = Person::new(PEOPLE[2], c, engine(), &devices).await;
    let everybody = [&alice, &bob, &carol];
    let heard_by_carol = carol.others.of(&bob.client).1;
    let mut twice = 0;
    let mut last = [0.0; 2];
    let alice_id = alice.client.participant_id().expect("in a room");
    for _ in 0..150 {
        let now = bob.call.played(&alice_id).await;
        // Closed ways count from nothing again.
        let grows = [0, 1].map(|way| now[way] > last[way] + QUIET);
        twice += usize::from(grows == [true, true]);
        last = now;
        assert!(his_voice.strength(bob.tone) < 0.002, "Bob is heard");
        assert!(heard_by_carol.strength(bob.tone) < 0.002, "Bob is heard");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    println!("heard both ways in {twice} of 150 looks");
    assert!(twice <= 5, "Alice was played twice for a while: {twice}");
    everybody_reaches(&everybody, true).await;
    assert_eq!(transport(&alice.client), CallTransport::Livekit);
    bob.call.set_microphone_on(true);
    everybody_meets(&everybody).await;
    let bob_id = bob.client.participant_id().expect("in a room");
    let (received, sent) = alice.call.stats(&bob_id).await;
    println!("over the server: {received:?}\n{sent:?}");
    assert!(received.video_bytes > 0 && received.audio_bytes > 0);
    assert_eq!(
        alice.call.played(&bob_id).await[0],
        0.0,
        "the direct way is closed"
    );

    // Another camera, and none, go on over the same way.
    alice.call.set_camera(None);
    let (her_picture, _) = bob.others.of(&alice.client);
    eventually("her picture is gone", || !her_picture.is_showing()).await;
    let hd = camera_as(&alice.engine, &devices, (1_280, 720, 30));
    alice.call.set_camera(Some(hd));
    for person in [&bob, &carol, &bob] {
        let (her_picture, _) = person.others.of(&alice.client);
        let what = format!("{} sees her again", person.name);
        her_picture.sees_motion(&what).await;
        println!("{what} in {:?}", her_picture.size());
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    alice
        .call
        .set_microphone(Some(microphone(&alice.engine, &devices, 1_100.0)));
    let (_, her_voice) = carol.others.of(&alice.client);
    her_voice
        .hears(1_100.0, "Carol hears another microphone")
        .await;
    eventually("released", || devices.running() == 6).await;

    // Muted on the way back as well.
    alice.call.set_microphone_on(false);
    her_voice.stops_hearing(1_100.0, "Alice is muted").await;
    carol.call.leave().await;
    assert_eq!(carol.view().ended, Some(CallEnd::Left));
    let (_, her_voice) = bob.others.of(&alice.client);
    let (his_picture, his_voice) = alice.others.of(&bob.client);
    let limit = SHRINKING + Duration::from_secs(20);
    let two = [&alice, &bob];
    eventually_within(limit, "back to direct connections", || {
        assert!(her_voice.strength(1_100.0) < 0.002, "Alice is heard");
        two.iter().all(|person| person.reaches(1, false))
    })
    .await;
    assert_eq!(transport(&alice.client), CallTransport::Mesh);
    alice.call.set_microphone_on(true);
    her_voice.hears(1_100.0, "Bob hears Alice").await;
    his_voice.hears(bob.tone, "Alice hears Bob").await;
    his_picture.sees_motion("Alice sees Bob").await;
    her_picture.sees_motion("Bob sees Alice").await;
    eventually("nothing over the server any more", || {
        let views = two.map(Person::view);
        views.iter().all(|view| !view.members[0].by_server)
    })
    .await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(
        alice.call.played(&bob_id).await[1],
        0.0,
        "the server was left"
    );
    drop((alice, bob));
    eventually("everything is released", || devices.running() == 0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_moves_to_the_call_server_and_back() {
    grows_and_shrinks(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_moves_to_the_call_server_and_back_encrypted() {
    grows_and_shrinks(true).await;
}

/// The call server is down when a third member comes. The first two go on as they were, and the
/// call moves as soon as the server is back, also after it crashed.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_goes_on_while_its_server_is_away() {
    let Some(mut calls) = CallServer::start() else {
        return;
    };
    let mut env = vec![("ROOM_MAX_PARTICIPANTS", "4")];
    env.extend(calls.env());
    let server = TestServer::with_env(&env);
    calls.kill();
    let devices = Devices::default();
    let [a, b, c] = three(room(&server).await);
    let alice = Person::new(PEOPLE[0], a, engine(), &devices).await;
    let bob = Person::new(PEOPLE[1], b, engine(), &devices).await;
    everybody_reaches(&[&alice, &bob], false).await;
    let carol = Person::new(PEOPLE[2], c, engine(), &devices).await;
    let everybody = [&alice, &bob, &carol];
    for person in everybody {
        eventually("they are told", || person.view().unreachable).await;
    }
    tokio::time::sleep(Duration::from_secs(4)).await;
    everybody_meets(&[&alice, &bob]).await;
    assert!(
        carol
            .view()
            .members
            .iter()
            .all(|m| m.phase != CallPhase::Connected),
        "nobody can reach her yet"
    );
    assert!(!alice.others.of(&carol.client).0.is_showing());

    calls.restart();
    everybody_reaches(&everybody, true).await;
    everybody_meets(&everybody).await;
    assert!(everybody.iter().all(|person| !person.view().unreachable));

    // It crashes in the middle of the call: there is nothing to go back to, so everybody waits.
    calls.kill();
    let away = Duration::from_secs(40);
    eventually_within(away, "noticed", || {
        let views = everybody.map(Person::view);
        let mut members = views.iter().flat_map(|view| &view.members);
        members.all(|m| m.phase == CallPhase::Reconnecting)
    })
    .await;
    assert_eq!(devices.running(), 6, "the devices stay on");
    calls.restart();
    for person in everybody {
        eventually_within(away, "connected again", || person.reaches(2, true)).await;
    }
    everybody_meets(&everybody).await;
    assert!(everybody.iter().all(|person| person.view().ended.is_none()));
}

/// Interruptions, somebody who is removed, and a new call afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn people_come_and_go_on_the_call_server() {
    let Some(calls) = CallServer::start() else {
        return;
    };
    let mut env = vec![("ROOM_MAX_PARTICIPANTS", "4")];
    env.extend(calls.env());
    let server = TestServer::with_env(&env);
    let devices = Devices::default();
    let [a, b, c] = three(room(&server).await);
    let bob = Person::new(PEOPLE[1], b, engine(), &devices).await;
    let alice = Person::new(PEOPLE[0], a, engine(), &devices).await;
    let carol = Person::new(PEOPLE[2], c, engine(), &devices).await;
    let everybody = [&alice, &bob, &carol];
    everybody_reaches(&everybody, true).await;

    // The connection to the room is not the one that the voices take.
    bob.client.interrupt();
    eventually("noticed", || {
        bob.client.status() != ConnectionStatus::Connected
    })
    .await;
    eventually("back", || {
        bob.client.status() == ConnectionStatus::Connected
    })
    .await;
    everybody_meets(&everybody).await;
    assert_eq!(alice.view().members.len(), 2, "nobody is there twice");

    // Pictures that nobody sees are not sent; voices are.
    let ids = [&alice, &bob].map(|p| p.client.participant_id().expect("in a room"));
    alice.call.set_mode(CallMode::Audio);
    let (his_picture, his_voice) = alice.others.of(&bob.client);
    eventually("paused", || alice.view().members.iter().all(|m| m.paused)).await;
    eventually("her own camera is off", || {
        !bob.view().members.iter().any(|m| m.id == ids[0] && m.video)
    })
    .await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let still = his_picture.frames();
    his_voice.hears(bob.tone, "Alice hears Bob").await;
    carol
        .others
        .of(&bob.client)
        .0
        .sees_motion("Carol sees Bob")
        .await;
    assert_eq!(his_picture.frames(), still);
    alice.call.set_mode(CallMode::Auto);
    his_picture.sees_motion("Alice sees Bob again").await;
    alice.call.set_camera(Some(camera(&alice.engine, &devices)));
    everybody_meets(&everybody).await;

    // Alice, who made the room, removes Bob from it.
    let request = serde_json::json!({ "participantId": ids[1].as_str() });
    alice
        .client
        .request::<serde_json::Value>("participant:remove", request)
        .await
        .expect("removes him");
    eventually("his call ends", || bob.view().ended == Some(CallEnd::Room)).await;
    eventually("his devices are off", || devices.running() == 4).await;
    everybody_reaches(&[&alice, &carol], true).await;
    everybody_meets(&[&alice, &carol]).await;
    assert!(!his_picture.is_showing());

    // The next call has nothing to do with this one.
    alice.call.leave().await;
    carol.call.leave().await;
    eventually("over", || {
        let room = alice.client.room();
        room.is_some_and(|room| room.call.members.is_empty())
    })
    .await;
    let [a, c] = [&alice, &carol].map(|p| (p.client.clone(), p.engine.clone()));
    let alice = Person::new(PEOPLE[0], a.0, a.1, &devices).await;
    let carol = Person::new(PEOPLE[2], c.0, c.1, &devices).await;
    everybody_reaches(&[&alice, &carol], false).await;
    everybody_meets(&[&alice, &carol]).await;
}

/// In an encrypted call, somebody who sends openly is not played, and what the server gets is
/// of no use without the key.
#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_call_refuses_everything_else() {
    let Some(calls) = CallServer::start() else {
        return;
    };
    let mut env = vec![("ROOM_MAX_PARTICIPANTS", "4"), ("LIVEKIT_E2EE", "true")];
    env.extend(calls.env());
    let server = TestServer::with_env(&env);
    let devices = Devices::default();
    let [a, b, c] = three(room(&server).await);
    let alice = Person::new(PEOPLE[0], a, engine(), &devices).await;
    let bob = Person::new(PEOPLE[1], b, engine(), &devices).await;

    // Carol joins as an app would that knows nothing about the encryption.
    let media = serde_json::json!({ "audio": true, "video": false });
    c.request::<serde_json::Value>("call:join", media)
        .await
        .expect("joins");
    let access: CallServerAccess = c
        .request("call:livekit:token", serde_json::json!({}))
        .await
        .expect("a token");
    assert!(access.e2ee_key.is_some());
    let mut options = livekit::RoomOptions::default();
    options.join_retries = 0;
    let (room, _events) = livekit::Room::connect(&access.url, &access.token, options)
        .await
        .expect("connects");
    let source = NativeAudioSource::new(AudioSourceOptions::default(), 48_000, 1, 0);
    let track =
        LocalAudioTrack::create_audio_track("microphone", RtcAudioSource::Native(source.clone()));
    let options = TrackPublishOptions {
        source: TrackSource::Microphone,
        ..Default::default()
    };
    room.local_participant()
        .publish_track(LocalTrack::Audio(track), options)
        .await
        .expect("the server takes it");
    let speaking = tokio::spawn(async move {
        let mut data = vec![0; 480];
        let tone = Tone::new(PEOPLE[2].1);
        let mut step = tokio::time::interval(Duration::from_millis(10));
        loop {
            step.tick().await;
            tone.fill(&mut data, 1);
            let frame = AudioFrame {
                data: (&data[..]).into(),
                sample_rate: 48_000,
                num_channels: 1,
                samples_per_channel: 480,
            };
            let _ = source.capture_frame(&frame).await;
        }
    });
    for person in [&alice, &bob] {
        eventually("on the server", || {
            let view = person.view();
            view.members.iter().filter(|m| m.by_server).count() == 2
        })
        .await;
    }
    let (_, open) = alice.others.of(&c);
    for _ in 0..60 {
        assert!(open.strength(PEOPLE[2].1) < 0.002, "Carol is played");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    everybody_meets(&[&alice, &bob]).await;
    speaking.abort();
}

/// Eight can call each other, however many the room takes.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_takes_eight() {
    let server = TestServer::with_env(&[
        ("ROOM_MAX_PARTICIPANTS", "10"),
        ("ROOM_PARTICIPANT_LIMIT", "10"),
    ]);
    let first = server.client();
    first.create("One").await.expect("creates");
    let room = first.room().expect("in a room").id.clone();
    let mut clients = vec![first];
    for _ in 1..9 {
        let client = server.client();
        client
            .join(&room, "Somebody")
            .await
            .expect("the room has space");
        clients.push(client);
    }
    let media = serde_json::json!({ "audio": false, "video": false });
    for client in &clients[..7] {
        client
            .request::<serde_json::Value>("call:join", media.clone())
            .await
            .expect("joins");
    }
    let (engine, devices) = (engine(), Devices::default());
    let (eighth, _) = join(&engine, &clients[7], None, None).await;
    let voice = microphone(&engine, &devices, 500.0);
    let sinks = std::sync::Arc::new(Others::default());
    let joining = Joining {
        microphone: Some(voice),
        ..Default::default()
    };
    let ninth = Call::join(&engine, &clients[8], joining, sinks);
    let refused = ninth.await.err().expect("no more space");
    assert!(matches!(refused, MediaError::Refused(e) if e.code == ErrorCode::CallFull));
    assert_eq!(devices.running(), 0, "and lets go of the microphone");
    let view = eighth.view();
    eventually("the eighth is in", || view.borrow().members.len() == 7).await;
}

/// The servers of these tests are not encrypted; real ones are. At least the beginning of that
/// is tested: the client has what it needs for TLS, and sends nothing before it.
#[tokio::test(flavor = "multi_thread")]
async fn real_call_servers_are_talked_to_securely() {
    // As in the app: the connection to the room comes first, and chooses the cryptography.
    let server = TestServer::start();
    server.client().create("Alice").await.expect("creates");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a port");
    let port = listener.local_addr().expect("bound").port();
    let first = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("somebody comes");
        let mut start = [0; 3];
        tokio::io::AsyncReadExt::read_exact(&mut stream, &mut start)
            .await
            .expect("and says something");
        start
    });
    let mut options = livekit::RoomOptions::default();
    options.join_retries = 0;
    let address = format!("wss://localhost:{port}");
    let refused = livekit::Room::connect(&address, "a-token", options).await;
    assert!(refused.is_err(), "nobody answers");
    let start = first.await.expect("no panic");
    assert_eq!(start[..2], [0x16, 0x03], "a TLS handshake");
}
