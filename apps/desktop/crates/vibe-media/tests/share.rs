//! Sharing and watching through the real server, with real connections and codecs.

#![allow(clippy::print_stdout)] // Measurements, shown with `--nocapture`.

mod common;

use common::{Devices, ended, engine, pair, share, share_as, still_share, watch};
use std::time::Duration;
use vibe_media::{MediaError, Presenter, ShareEnd, ViewerPhase};
use vibe_protocol::ErrorCode;
use vibe_protocol::quality::{Codec, PresetId, Priority, QualitySettings};
use vibe_protocol::room::CaptureSource;
use vibe_testkit::{TestServer, eventually};

#[tokio::test(flavor = "multi_thread")]
async fn a_share_moves_and_sounds_and_leaves_nothing_behind() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());

    let share_ = share(&hers, &devices, Some(440.0));
    let presenter = Presenter::start(&hers, &alice, share_)
        .await
        .expect("starts");
    let (viewer, eye, ear) = watch(&his, &bob).await;
    eye.sees_motion("Bob sees new frames").await;
    ear.hears(440.0, "Bob hears the film").await;
    assert_eq!(viewer.view().borrow().phase, ViewerPhase::Connected);
    eventually("full size", || eye.size() == (1280, 720)).await;

    let received = viewer.stats().await;
    assert!(
        received.frames > 0 && received.audio_bytes > 0,
        "{received:?}"
    );
    let sent = presenter.stats().await;
    assert!(sent.len() == 1 && sent[0].1.frames > 0, "{sent:?}");
    println!("sent {sent:?}\nreceived {received:?}");

    presenter.set_sound(false);
    ear.stops_hearing(440.0, "silence").await;
    eye.sees_motion("the picture goes on").await;
    presenter.set_sound(true);
    ear.hears(440.0, "sound again").await;

    presenter.stop(ShareEnd::Stopped);
    ended(&presenter).await;
    assert_eq!(devices.running(), 0, "the capture has stopped");
    eventually("the room knows", || {
        bob.room().is_some_and(|room| room.screen.live().is_none())
    })
    .await;
    eventually("no frozen picture stays", || !eye.is_showing()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn presenters_take_turns_but_never_two_at_once() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());

    let first = Presenter::start(&hers, &alice, share(&hers, &devices, None))
        .await
        .expect("starts");
    let (watching, eye, _) = watch(&his, &bob).await;
    eye.sees_motion("Bob watches Alice").await;

    let refused = Presenter::start(&his, &bob, share(&his, &devices, None)).await;
    let Err(MediaError::Refused(error)) = refused else {
        panic!("Bob must not present over Alice");
    };
    assert_eq!(error.code, ErrorCode::PresenterActive);
    eventually("the refused capture is gone", || devices.running() == 1).await;

    first.stop(ShareEnd::Stopped);
    ended(&first).await;
    drop(watching);
    let second = Presenter::start(&his, &bob, share(&his, &devices, Some(880.0)))
        .await
        .expect("now he may");
    eventually("Alice hears about it", || {
        alice
            .room()
            .and_then(|room| room.screen.live().map(|(_, who, _)| who.clone()))
            == bob.participant_id()
    })
    .await;
    let (_watching, eye, ear) = watch(&hers, &alice).await;
    eye.sees_motion("Alice watches Bob").await;
    ear.hears(880.0, "and hears him").await;

    // The owner ends it: his capture must stop although he did not ask.
    let session = second_session(&alice);
    let stopped = alice
        .request::<serde_json::Value>("screen:stop", session)
        .await;
    stopped.expect("the owner may stop a share");
    ended(&second).await;
    assert_eq!(second.view().borrow().ended, Some(ShareEnd::Room));
    assert_eq!(devices.running(), 0);
}

fn second_session(client: &vibe_client::RoomClient) -> serde_json::Value {
    let room = client.room().expect("in a room");
    serde_json::json!({ "sessionId": room.screen.session_id })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_share_survives_interruptions_of_both_sides() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let presenter = Presenter::start(&hers, &alice, share(&hers, &devices, Some(440.0)))
        .await
        .expect("starts");
    let (viewer, eye, ear) = watch(&his, &bob).await;
    eye.sees_motion("before").await;

    for client in [&bob, &alice, &bob] {
        client.interrupt();
        eventually("noticed", || {
            client.status() != vibe_client::ConnectionStatus::Connected
        })
        .await;
        eventually("back", || {
            client.status() == vibe_client::ConnectionStatus::Connected
        })
        .await;
        eye.sees_motion("the picture goes on").await;
        ear.hears(440.0, "the sound goes on").await;
    }
    assert_eq!(devices.running(), 1, "one capture throughout");
    assert_eq!(
        presenter.view().borrow().audience.len(),
        1,
        "one connection to Bob"
    );
    assert_eq!(viewer.view().borrow().phase, ViewerPhase::Connected);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_who_comes_late_or_again_is_served() {
    let server = TestServer::start();
    let alice = server.client();
    alice.create("Alice").await.expect("creates");
    let (hers, devices) = (engine(), Devices::default());
    let presenter = Presenter::start(&hers, &alice, share(&hers, &devices, None))
        .await
        .expect("starts");
    let room = alice.room().expect("in a room").id.clone();
    for name in ["Bob", "Bob again"] {
        let (bob, his) = (server.client(), engine());
        bob.join(&room, name).await.expect("joins");
        let (_viewer, eye, _) = watch(&his, &bob).await;
        eye.sees_motion("a late viewer sees it").await;
        bob.leave().await;
        eventually("Alice lets go of him", || {
            presenter.view().borrow().audience.is_empty()
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paused_film_is_shown_to_somebody_who_comes_late() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let _presenter = Presenter::start(&hers, &alice, still_share(&hers, &devices))
        .await
        .expect("starts");
    tokio::time::sleep(Duration::from_secs(1)).await;
    let (_viewer, eye, _) = watch(&his, &bob).await;
    eventually("the still picture arrives", || eye.number() == Some(7)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn leaving_the_room_or_dropping_the_share_stops_the_capture() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let presenter = Presenter::start(&hers, &alice, share(&hers, &devices, None))
        .await
        .expect("starts");
    drop(presenter);
    eventually("dropped", || devices.running() == 0).await;
    eventually("the room knows", || {
        bob.room().is_some_and(|room| room.screen.live().is_none())
    })
    .await;

    let presenter = Presenter::start(&his, &bob, share(&his, &devices, None))
        .await
        .expect("starts");
    bob.leave().await;
    ended(&presenter).await;
    assert_eq!(devices.running(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_server_ends_the_share() {
    let mut server = TestServer::start();
    let (alice, _bob) = pair(&server).await;
    let (hers, devices) = (engine(), Devices::default());
    let presenter = Presenter::start(&hers, &alice, share(&hers, &devices, None))
        .await
        .expect("starts");
    server.restart(); // Its rooms are gone.
    tokio::time::timeout(Duration::from_secs(20), ended(&presenter))
        .await
        .expect("in time");
    assert_eq!(devices.running(), 0);
}

fn screen_of(client: &vibe_client::RoomClient) -> vibe_protocol::room::ScreenState {
    client.room().expect("in a room").screen.clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn quality_changes_while_everybody_goes_on_watching() {
    let server = TestServer::with_env(&[("ROOM_MAX_PARTICIPANTS", "3")]);
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let presenter = Presenter::start(&hers, &alice, share(&hers, &devices, Some(440.0)))
        .await
        .expect("starts");
    let (viewer, eye, ear) = watch(&his, &bob).await;
    eventually("full size", || eye.size() == (1280, 720)).await;
    let session = screen_of(&bob).session_id;

    let smaller = QualitySettings {
        max_bitrate_kbps: Some(600),
        priority: Priority::Clarity,
        ..QualitySettings::preset(PresetId::P480F30)
    };
    presenter.set_quality(smaller).await.expect("changes");
    eventually("the smaller size", || eye.size().1 == 480).await;
    eye.sees_motion("the picture goes on").await;
    eventually("the room knows", || {
        screen_of(&bob).quality == Some(smaller)
    })
    .await;
    assert_eq!(presenter.view().borrow().quality, smaller);

    // Somebody who comes now gets the same.
    let (carol, hers_too) = (server.client(), engine());
    let room = bob.room().expect("in a room").id.clone();
    carol.join(&room, "Carol").await.expect("joins");
    let (_late, late_eye, _) = watch(&hers_too, &carol).await;
    eventually("the late viewer too", || late_eye.size().1 == 480).await;

    presenter
        .set_quality(QualitySettings::preset(PresetId::P720F30))
        .await
        .expect("changes back");
    for eye in [&eye, &late_eye] {
        eventually("full size again", || eye.size() == (1280, 720)).await;
    }
    ear.hears(440.0, "the sound went on").await;
    assert_eq!(viewer.view().borrow().phase, ViewerPhase::Connected);
    assert_eq!(screen_of(&bob).session_id, session, "the same share");
    assert_eq!(devices.running(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn another_codec_needs_no_new_connection() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let presenter = Presenter::start(&hers, &alice, share(&hers, &devices, None))
        .await
        .expect("starts");
    let (viewer, eye, _) = watch(&his, &bob).await;
    eye.sees_motion("before").await;
    let offered = hers.codecs();
    assert!(offered.contains(&Codec::H264) && offered.contains(&Codec::Vp8));
    for (codec, name) in [
        (Codec::Vp8, "VP8"),
        (Codec::Vp9, "VP9"),
        (Codec::Auto, "H264"),
    ] {
        let quality = QualitySettings {
            codec,
            ..QualitySettings::preset(PresetId::P720F30)
        };
        presenter.set_quality(quality).await.expect("changes");
        let patience = std::time::Instant::now();
        while viewer.stats().await.video_codec.as_deref() != Some(name) {
            assert!(patience.elapsed() < Duration::from_secs(15), "no {name}");
            assert_eq!(viewer.view().borrow().phase, ViewerPhase::Connected);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        eye.sees_motion("the picture goes on").await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_that_the_source_refuses_change_nothing() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let presenter = Presenter::start(&hers, &alice, still_share(&hers, &devices))
        .await
        .expect("starts");
    let (_viewer, eye, _) = watch(&his, &bob).await;
    eventually("the picture arrives", || eye.number() == Some(7)).await;
    let before = QualitySettings::preset(PresetId::P720F30);
    let refused = presenter
        .set_quality(QualitySettings::preset(PresetId::P1440F60))
        .await;
    assert!(
        matches!(refused, Err(MediaError::Capture(_))),
        "{refused:?}"
    );
    assert_eq!(presenter.view().borrow().quality, before);
    assert_eq!(screen_of(&bob).quality, Some(before));
    // What the source has no part in still works.
    let limited = QualitySettings {
        max_bitrate_kbps: Some(1_000),
        ..before
    };
    presenter.set_quality(limited).await.expect("changes");
    let frames = eye.frames();
    eventually("the picture goes on", || eye.frames() > frames + 5).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_source_takes_over_without_a_new_connection() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let presenter = Presenter::start(&hers, &alice, share(&hers, &devices, Some(440.0)))
        .await
        .expect("starts");
    let (viewer, eye, ear) = watch(&his, &bob).await;
    eye.sees_motion("the first source").await;
    ear.hears(440.0, "and its sound").await;

    // Nothing comes from this one: a window that is gone already. The old one stays.
    let mut empty = still_share(&hers, &devices);
    empty.video = hers.share_feed((640, 360));
    let refused = presenter.replace(empty).await;
    assert!(
        matches!(refused, Err(MediaError::Capture(_))),
        "{refused:?}"
    );
    eye.sees_motion("the first source goes on").await;
    assert_eq!(devices.running(), 1, "the failed capture was released");

    // Another size and sound, chosen while the settings were others.
    let mut next = share_as(
        &hers,
        &devices,
        Some(880.0),
        PresetId::P1080F30,
        (640, 480, 30),
    );
    next.source = CaptureSource::Screen;
    presenter.replace(next).await.expect("replaces");
    assert_eq!(devices.running(), 1, "the old capture was released");
    ear.hears(880.0, "the new sound").await;
    ear.stops_hearing(440.0, "the old sound is gone").await;
    eye.sees_motion("the new picture").await;
    eventually("the room knows what it is", || {
        screen_of(&bob).source == Some(CaptureSource::Screen)
    })
    .await;
    assert_eq!(
        presenter.view().borrow().quality.preset_id,
        PresetId::P720F30,
        "the settings in force stay"
    );

    // Without sound, and with it again.
    presenter
        .replace(share(&hers, &devices, None))
        .await
        .expect("replaces");
    ear.stops_hearing(880.0, "silence").await;
    eventually("the room knows", || !screen_of(&bob).audio).await;
    assert!(!presenter.view().borrow().sound);
    presenter
        .replace(share(&hers, &devices, Some(440.0)))
        .await
        .expect("replaces");
    ear.hears(440.0, "sound again").await;
    eventually("the room knows", || screen_of(&bob).audio).await;
    assert_eq!(viewer.view().borrow().phase, ViewerPhase::Connected);
    assert_eq!(devices.running(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_room_learns_later_what_changed_during_an_interruption() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, devices) = (engine(), Devices::default());
    let presenter = Presenter::start(&hers, &alice, share(&hers, &devices, Some(440.0)))
        .await
        .expect("starts");
    alice.interrupt();
    let quality = QualitySettings::preset(PresetId::P480F30);
    presenter.set_quality(quality).await.expect("changes here");
    presenter.set_sound(false);
    eventually("the room knows both", || {
        let screen = screen_of(&bob);
        screen.quality == Some(quality) && !screen.audio
    })
    .await;
}

/// How size and speed develop. Prints numbers for people; run it by name with `--ignored`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn how_quality_develops() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    for (preset, format) in [
        (PresetId::P720F30, (1280, 720, 30)),
        (PresetId::P1080F60, (1920, 1080, 60)),
    ] {
        let film = share_as(&hers, &devices, Some(440.0), preset, format);
        let presenter = Presenter::start(&hers, &alice, film).await.expect("starts");
        let (viewer, eye, _) = watch(&his, &bob).await;
        let (mut seen, mut decoded) = (0, 0);
        for second in 1..=8 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let (sent, received) = (presenter.stats().await, viewer.stats().await);
            println!(
                "{format:?} {second} s: {} {}x{} by {} at {:.0} fps; decoded {} by {}, {} new pictures, {} dropped",
                sent[0].1.video_codec.as_deref().unwrap_or("-"),
                received.width,
                received.height,
                sent[0].1.implementation,
                sent[0].1.frames_per_second,
                received.frames - decoded,
                received.implementation,
                eye.changes() - seen,
                received.frames_dropped,
            );
            (seen, decoded) = (eye.changes(), received.frames);
        }
        presenter.stop(ShareEnd::Stopped);
        ended(&presenter).await;
        eventually("over", || {
            bob.room().is_some_and(|r| r.screen.live().is_none())
        })
        .await;
    }
}
