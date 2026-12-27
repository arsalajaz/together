//! What connections say about themselves, and how loud a film is played beside a call.

#![allow(clippy::print_stdout)] // Measurements, shown with `--nocapture`.

mod common;

use common::{Devices, connected, engine, join, microphone, pair, share, watch};
use vibe_media::{Path, Presenter, Quality, StreamStats};
use vibe_protocol::ParticipantId;
use vibe_testkit::{Relay, TestServer, eventually};

/// How loud something is played, after its volume.
fn loudness(stats: Option<&StreamStats>) -> f64 {
    let sound = stats.and_then(|stats| stats.audio.as_ref());
    sound.map_or(0.0, |sound| sound.level)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_silent_film_leaves_the_voices_alone() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let _presenter = Presenter::start(&hers, &alice, share(&hers, &devices, Some(440.0)))
        .await
        .expect("starts");
    let (viewer, eye, ear) = watch(&his, &bob).await;
    let voice = microphone(&hers, &devices, 500.0);
    let (her_call, _) = join(&hers, &alice, Some(voice), None).await;
    let (his_call, he) = join(&his, &bob, None, None).await;
    connected(&her_call, "the call connects").await;
    he.of(&alice).1.hears(500.0, "Bob hears Alice").await;

    let (film, voice) = (viewer.readings(), his_call.readings());
    let film = || loudness(film.borrow().as_ref());
    let voice = || {
        let voice = voice.borrow();
        loudness(voice.first().map(|(_, link)| &link.received))
    };
    eventually("both are played", || film() > 0.05 && voice() > 0.05).await;
    let (loud, speech) = (film(), voice());

    viewer.set_volume(0.0);
    eventually("the film is silent", || film() == 0.0).await;
    eye.sees_motion("and goes on").await;
    assert!(
        (voice() - speech).abs() < speech * 0.1,
        "{} {speech}",
        voice()
    );
    ear.hears(440.0, "listeners hear it as it was sent").await;

    // Measured once a second, so the first look may still have some of the old volume in it.
    viewer.set_volume(0.5);
    eventually("half as loud", || (film() - loud / 2.0).abs() < loud * 0.05).await;
    assert!(
        (voice() - speech).abs() < speech * 0.1,
        "{} {speech}",
        voice()
    );

    println!("film {loud:.3}, voice {speech:.3}");
}

#[tokio::test(flavor = "multi_thread")]
async fn readings_belong_to_the_right_person_and_begin_anew() {
    let relay = Relay::start().await;
    let mut env = relay.env().to_vec();
    env.push(("ROOM_MAX_PARTICIPANTS", "3"));
    let server = TestServer::with_env(&env);
    let (alice, bob) = pair(&server).await;
    let cara = server.client();
    let room = alice.room().expect("in a room").id.clone();
    cara.join(&room, "Cara").await.expect("joins");
    let devices = Devices::default();
    // Bob's network only lets the relay through. Cara is reached directly.
    let (hers, his, caras) = (engine(), engine().relay_only(), engine());

    let presenter = Presenter::start(&hers, &alice, share(&hers, &devices, Some(440.0)))
        .await
        .expect("starts");
    let (_his_view, his_eye, _) = watch(&his, &bob).await;
    let (cara_view, cara_eye, _) = watch(&caras, &cara).await;
    his_eye.sees_motion("Bob watches").await;
    cara_eye.sees_motion("Cara watches").await;

    let sent = presenter.readings();
    let to = |id: &Option<ParticipantId>| {
        let sent = sent.borrow();
        let of = sent.iter().find(|(who, _)| Some(who) == id.as_ref());
        of.map(|(_, stats)| stats.clone())
    };
    let (bob_id, cara_id) = (bob.participant_id(), cara.participant_id());
    let kbps = |stats: &StreamStats| stats.video.as_ref().and_then(|video| video.kbps);
    eventually("both are measured", || {
        [&bob_id, &cara_id]
            .iter()
            .all(|id| to(id).is_some_and(|stats| stats.path.is_some() && kbps(&stats).is_some()))
    })
    .await;
    let (bobs, caras_) = (to(&bob_id).expect("one"), to(&cara_id).expect("one"));
    println!("to Bob {bobs:?}\nto Cara {caras_:?}");
    assert_eq!(bobs.path, Some(Path::Relay));
    assert_eq!(caras_.path, Some(Path::Direct));
    for stats in [&bobs, &caras_] {
        let video = stats.video.as_ref().expect("a picture");
        assert_eq!(video.size, Some((1280, 720)), "{video:?}");
        assert!(video.codec.is_some(), "{video:?}");
        assert!(stats.quality >= Quality::Fair, "{stats:?}");
    }

    let received = cara_view.readings();
    eventually("Cara measures what arrives", || {
        let now = received.borrow();
        now.as_ref().is_some_and(|now| kbps(now).is_some())
    })
    .await;
    let before = received.borrow().clone().expect("measured");
    let video = before.video.as_ref().expect("a picture");
    assert!(video.frames_per_second > Some(10.0), "{video:?}");
    assert!(
        before.round_trip_ms.is_some() && before.audio.is_some(),
        "{before:?}"
    );

    // She starts over. The new connection counts from its own beginning.
    drop(cara_view);
    eventually("Alice has let go of her", || to(&cara_id).is_none()).await;
    let (again, eye, _) = watch(&caras, &cara).await;
    let mut readings = again.readings();
    let mut first = None;
    let mut highest = 0.0_f64;
    for _ in 0..6 {
        readings.changed().await.expect("goes on");
        let Some(now) = readings.borrow_and_update().clone() else {
            continue;
        };
        if now.video.is_some() && first.is_none() {
            first = Some(kbps(&now));
        }
        highest = highest.max(kbps(&now).unwrap_or(0.0));
    }
    eye.sees_motion("Cara watches again").await;
    assert_eq!(first, Some(None), "nothing to compare the first look with");
    let limit = 2_500.0 * 2.0;
    assert!(highest > 0.0 && highest < limit, "{highest} kbit/s at most");
    assert_eq!(to(&bob_id).expect("still there").path, Some(Path::Relay));
}
