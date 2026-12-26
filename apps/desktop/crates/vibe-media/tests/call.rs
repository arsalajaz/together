//! Calls through the real server, with real connections and codecs.

#![allow(clippy::print_stdout)] // Measurements, shown with `--nocapture`.

mod common;

use common::{Devices, camera, connected, engine, join, microphone, pair, share, watch};
use std::time::Duration;
use vibe_client::ConnectionStatus;
use vibe_media::{AudioMode, Call, CallEnd, Engine, MediaError, Presenter, Timing};
use vibe_testkit::{TestServer, eventually};

#[tokio::test(flavor = "multi_thread")]
async fn two_people_hear_and_see_each_other() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());

    // She starts with a camera, he without.
    let voice = microphone(&hers, &devices, 500.0);
    let (her_call, she) = join(&hers, &alice, Some(voice), Some(camera(&hers, &devices))).await;
    let voice = microphone(&his, &devices, 900.0);
    let (his_call, he) = join(&his, &bob, Some(voice), None).await;
    connected(&her_call, "Alice is connected").await;
    connected(&his_call, "Bob is connected").await;
    assert_eq!(devices.running(), 3);

    let (his_picture, his_voice) = she.of(&bob);
    let (her_picture, her_voice) = he.of(&alice);
    her_picture.sees_motion("Bob sees Alice").await;
    her_voice.hears(500.0, "Bob hears Alice").await;
    his_voice.hears(900.0, "Alice hears Bob").await;
    assert!(
        her_voice.strength(900.0) < 0.002,
        "Bob does not hear himself"
    );
    assert_eq!(his_picture.changes(), 0, "his camera is off");

    // Camera on in the middle of the call, then off again: no new connection is needed.
    his_call.set_camera(Some(camera(&his, &devices)));
    his_picture.sees_motion("Alice sees Bob").await;
    let view = her_call.view();
    eventually("and knows it", || view.borrow().members[0].video).await;
    his_call.set_camera(None);
    eventually("his camera is released", || devices.running() == 3).await;
    eventually("Alice knows", || !view.borrow().members[0].video).await;
    assert!(!his_picture.is_showing(), "and his last picture is gone");
    let still = his_picture.changes();
    her_picture.sees_motion("hers goes on").await;
    assert!(his_picture.changes() <= still + 2, "nothing more is sent");

    // Mute.
    eventually("she is heard speaking", || {
        his_call.view().borrow().members[0].speaking
    })
    .await;
    her_call.set_microphone_on(false);
    her_voice.stops_hearing(500.0, "Alice is silent").await;
    eventually("Bob knows", || !his_call.view().borrow().members[0].audio).await;
    eventually("not speaking", || {
        !his_call.view().borrow().members[0].speaking
    })
    .await;
    her_call.set_microphone_on(true);
    her_voice.hears(500.0, "Alice is back").await;

    his_call.leave().await;
    assert_eq!(his_call.view().borrow().ended, Some(CallEnd::Left));
    eventually("Alice is alone", || {
        her_call.view().borrow().members.is_empty()
    })
    .await;
    assert!(!his_picture.is_showing());
    assert_eq!(devices.running(), 2, "his microphone is released");
    drop(her_call);
    eventually("everything is released", || devices.running() == 0).await;
    eventually("the call is over", || {
        bob.room().is_some_and(|room| room.call.members.is_empty())
    })
    .await;
}

/// The engine hands the microphone to everything that a factory sends, which would put a
/// voice into the film. And a call must not carry the film's sound.
#[tokio::test(flavor = "multi_thread")]
async fn a_share_and_a_call_keep_their_sounds_apart() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let voice = microphone(&hers, &devices, 500.0);
    let (_her_call, _) = join(&hers, &alice, Some(voice), None).await;
    let (_his_call, he) = join(&his, &bob, None, None).await;
    let film = share(&hers, &devices, Some(1_300.0));
    let _presenter = Presenter::start(&hers, &alice, film).await.expect("starts");
    let (_viewer, eye, film) = watch(&his, &bob).await;
    let (_, her_voice) = he.of(&alice);

    eye.sees_motion("the film runs").await;
    film.hears(1_300.0, "the film sounds").await;
    her_voice.hears(500.0, "her voice sounds").await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let (leaked, echoed) = (film.strength(500.0), her_voice.strength(1_300.0));
    println!("voice in the film {leaked:.5}, film in the call {echoed:.5}");
    assert!(leaked < 0.002 && echoed < 0.002);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_survives_interruptions_of_both_sides() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let voice = microphone(&hers, &devices, 500.0);
    let (her_call, she) = join(&hers, &alice, Some(voice), None).await;
    let voice = microphone(&his, &devices, 900.0);
    let (his_call, he) = join(&his, &bob, Some(voice), Some(camera(&his, &devices))).await;
    let (his_picture, his_voice) = she.of(&bob);
    let (_, her_voice) = he.of(&alice);
    his_picture.sees_motion("before").await;

    for client in [&alice, &bob, &alice] {
        client.interrupt();
        eventually("noticed", || client.status() != ConnectionStatus::Connected).await;
        eventually("back", || client.status() == ConnectionStatus::Connected).await;
        his_picture.sees_motion("Alice sees Bob").await;
        his_voice.hears(900.0, "Alice hears Bob").await;
        her_voice.hears(500.0, "Bob hears Alice").await;
    }
    connected(&her_call, "one Bob for Alice").await;
    connected(&his_call, "one Alice for Bob").await;
    let room = alice.room().expect("in a room");
    assert_eq!(room.call.members.len(), 2, "nobody is in the call twice");
    assert_eq!(devices.running(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn joining_at_the_same_moment_and_again_works() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    for round in 0..3 {
        let (her_voice, his_voice) = (
            microphone(&hers, &devices, 500.0),
            microphone(&his, &devices, 900.0),
        );
        let ((her_call, she), (his_call, he)) = tokio::join!(
            join(&hers, &alice, Some(her_voice), None),
            join(&his, &bob, Some(his_voice), None),
        );
        she.of(&bob).1.hears(900.0, "Alice hears Bob").await;
        he.of(&alice).1.hears(500.0, "Bob hears Alice").await;
        tokio::join!(her_call.leave(), his_call.leave());
        assert_eq!(devices.running(), 0, "round {round}");
        eventually("over", || {
            alice
                .room()
                .is_some_and(|room| room.call.members.is_empty())
        })
        .await;
    }
}

/// With a media server configured, a third member moves the call there. This app cannot follow.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_that_moves_to_a_media_server_ends_and_says_why() {
    let server = TestServer::with_env(&[
        ("ROOM_MAX_PARTICIPANTS", "3"),
        ("LIVEKIT_URL", "ws://127.0.0.1:9"),
        ("LIVEKIT_API_KEY", "test-key"),
        ("LIVEKIT_API_SECRET", "test-secret-test-secret-test-secret"),
    ]);
    let (alice, bob) = pair(&server).await;
    let (carol, room) = (server.client(), alice.room().expect("in a room").id.clone());
    carol.join(&room, "Carol").await.expect("joins");
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let voice = microphone(&hers, &devices, 500.0);
    let (her_call, _) = join(&hers, &alice, Some(voice), None).await;
    let (his_call, _) = join(&his, &bob, None, None).await;
    connected(&her_call, "connected").await;

    // Two web members keep the call large after both desktop apps have left it.
    let media = serde_json::json!({ "audio": false, "video": false });
    carol
        .request::<serde_json::Value>("call:join", media)
        .await
        .expect("Carol joins from the web app");
    for call in [&her_call, &his_call] {
        eventually("the call ends", || {
            call.view().borrow().ended == Some(CallEnd::Unsupported)
        })
        .await;
    }
    assert_eq!(devices.running(), 0, "her microphone is released");
    eventually("both have left", || {
        alice
            .room()
            .is_some_and(|room| room.call.members.len() == 1)
    })
    .await;

    let sinks = std::sync::Arc::new(common::Others::default());
    let again = Call::join(&hers, &alice, None, true, None, sinks).await;
    assert!(matches!(again, Err(MediaError::UnsupportedCall)));
}

#[tokio::test(flavor = "multi_thread")]
async fn leaving_the_room_ends_the_call() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let voice = microphone(&hers, &devices, 500.0);
    let (her_call, _) = join(&hers, &alice, Some(voice), Some(camera(&hers, &devices))).await;
    let (his_call, _) = join(&his, &bob, None, None).await;
    connected(&his_call, "connected").await;
    alice.leave().await;
    eventually("ended", || {
        her_call.view().borrow().ended == Some(CallEnd::Room)
    })
    .await;
    assert_eq!(devices.running(), 0);
    eventually("Bob is alone", || {
        his_call.view().borrow().members.is_empty()
    })
    .await;
}

/// Opens the speakers of this computer, silently, and no microphone.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs speakers"]
async fn sound_goes_on_through_real_speakers_when_the_devices_change() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let devices = Devices::default();
    let hers = engine();
    let his = Engine::new(AudioMode::Devices, Timing::default());
    // A tone of 0 Hz is silence.
    let _presenter = Presenter::start(&hers, &alice, share(&hers, &devices, Some(0.0)))
        .await
        .expect("starts");
    let (_viewer, eye, ear) = watch(&his, &bob).await;
    eye.sees_motion("Bob sees the film").await;
    ear.goes_on("the speakers ask for sound").await;
    let (_, speakers) = his.audio_devices();
    assert!(!speakers.is_empty(), "this computer has speakers");
    his.reopen_speakers();
    ear.goes_on("and again after they were opened again").await;
    assert!(!his.is_recording(), "no microphone was opened");
}
