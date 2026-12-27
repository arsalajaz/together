//! How large pictures are, through the real server with real codecs: because somebody wants less
//! of them, because nobody looks, and because the network does not carry more.

mod common;

use common::{Devices, camera_as, connected, engine, grainy_share, join, microphone, pair, watch};
use std::collections::HashMap;
use std::time::Duration;
use vibe_media::{CallMode, Presenter, Strain};
use vibe_testkit::{TestServer, eventually, eventually_within};

const HD: (u32, u32, u32) = (1280, 720, 30);

#[tokio::test(flavor = "multi_thread")]
async fn each_mode_uses_as_much_as_it_says() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let voice = microphone(&hers, &devices, 500.0);
    let (her_call, she) = join(
        &hers,
        &alice,
        Some(voice),
        Some(camera_as(&hers, &devices, HD)),
    )
    .await;
    let voice = microphone(&his, &devices, 900.0);
    let (his_call, he) = join(&his, &bob, Some(voice), Some(camera_as(&his, &devices, HD))).await;
    let ((his_picture, his_voice), (her_picture, her_voice)) = (she.of(&bob), he.of(&alice));
    let patience = Duration::from_secs(25);
    for (picture, whose) in [(&his_picture, "his"), (&her_picture, "hers")] {
        eventually_within(patience, &format!("{whose} is 720p"), || {
            picture.size() == (1280, 720)
        })
        .await;
    }

    // One of them saves data: that counts in both directions.
    her_call.set_mode(CallMode::Saver);
    for (picture, whose) in [(&his_picture, "his"), (&her_picture, "hers")] {
        eventually(&format!("{whose} is 360p at most"), || {
            let (_, height) = picture.size();
            picture.is_showing() && height <= 360
        })
        .await;
        picture.sees_motion("and moves").await;
    }
    assert_eq!(
        her_call.view().borrow().strain,
        Strain::None,
        "a wish is no trouble"
    );

    // No cameras at all. Hers is released, his is not sent to her, and both are still heard.
    assert_eq!(devices.running(), 4);
    her_call.set_mode(CallMode::Audio);
    eventually("her camera is released", || devices.running() == 3).await;
    let view = his_call.view();
    eventually("Bob knows", || !view.borrow().members[0].video).await;
    eventually("no pictures", || !his_picture.is_showing()).await;
    let view = her_call.view();
    assert!(
        view.borrow().members[0].video,
        "his camera is on all the same"
    );
    eventually("she knows why", || view.borrow().members[0].paused).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    let sent = his_call
        .stats(&alice.participant_id().expect("in the room"))
        .await;
    her_voice.goes_on("Bob hears Alice").await;
    his_voice.goes_on("Alice hears Bob").await;
    his_voice.hears(900.0, "as before").await;
    let later = his_call
        .stats(&alice.participant_id().expect("in the room"))
        .await;
    assert_eq!(sent.1.frames, later.1.frames, "his computer sends nothing");
    // A camera that was still being opened does not come on now.
    her_call.set_camera(Some(camera_as(&hers, &devices, HD)));
    eventually("it is refused", || devices.running() == 3).await;

    // Back again: his picture comes, hers waits until she turns it on.
    her_call.set_mode(CallMode::Auto);
    his_picture.sees_motion("Alice sees Bob again").await;
    eventually_within(patience, "all of him", || his_picture.size().1 == 720).await;
    assert!(!her_call.view().borrow().camera_on);
    assert_eq!(devices.running(), 3);
    her_call.set_camera(Some(camera_as(&hers, &devices, HD)));
    her_picture.sees_motion("Bob sees Alice again").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_sends_what_nobody_sees() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let (her_call, she) = join(&hers, &alice, None, None).await;
    let voice = microphone(&his, &devices, 900.0);
    let (his_call, _) = join(&his, &bob, Some(voice), Some(camera_as(&his, &devices, HD))).await;
    connected(&her_call, "Alice is connected").await;
    let (his_picture, his_voice) = she.of(&bob);
    his_picture.sees_motion("Alice sees Bob").await;
    let (alices, bobs) = (alice.participant_id(), bob.participant_id());
    let (alices, bobs) = (alices.expect("in the room"), bobs.expect("in the room"));

    // A small tile.
    her_call.set_layout(HashMap::from([(bobs.clone(), 3)]));
    eventually("a small picture", || {
        let (_, height) = his_picture.size();
        his_picture.is_showing() && height <= 240
    })
    .await;
    // One that moves to another place is gone for a moment.
    her_call.set_layout(HashMap::new());
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(his_picture.is_showing(), "it does not flicker");
    her_call.set_layout(HashMap::from([(bobs.clone(), 3)]));
    his_picture.sees_motion("it goes on").await;

    // Not shown at all.
    her_call.set_layout(HashMap::new());
    eventually("nothing is asked for", || {
        her_call.view().borrow().members[0].paused
    })
    .await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    let (_, before) = his_call.stats(&alices).await;
    his_voice.goes_on("he is heard").await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    let (_, after) = his_call.stats(&alices).await;
    assert_eq!(before.frames, after.frames, "nothing is sent");
    assert_eq!(her_call.view().borrow().strain, Strain::None);

    her_call.set_layout(HashMap::from([(bobs, 0)]));
    his_picture.sees_motion("he is back").await;
}

/// Only what is measured is made worse. Everything that follows from it is real.
#[tokio::test(flavor = "multi_thread")]
async fn voices_come_first_and_everything_comes_back() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let voice = microphone(&hers, &devices, 500.0);
    let (her_call, _she) = join(
        &hers,
        &alice,
        Some(voice),
        Some(camera_as(&hers, &devices, HD)),
    )
    .await;
    let (_his_call, he) = join(&his, &bob, None, Some(camera_as(&his, &devices, HD))).await;
    connected(&her_call, "Alice is connected").await;
    let film = grainy_share(&hers, &devices, 440.0);
    let film = Presenter::start(&hers, &alice, film).await.expect("shares");
    let (_viewer, screen, _sound) = watch(&his, &bob).await;
    screen.sees_motion("Bob sees the film").await;
    let (her_picture, her_voice) = he.of(&alice);
    her_picture.sees_motion("Bob sees Alice").await;
    let film_kbps = || {
        let readings = film.readings();
        let readings = readings.borrow();
        readings
            .first()
            .and_then(|(_, sent)| sent.video.as_ref()?.kbps)
    };
    eventually_within(Duration::from_secs(20), "the film gets a lot", || {
        film_kbps().is_some_and(|kbps| kbps > 1_500.0)
    })
    .await;
    let chosen = film.view().borrow().quality;

    hers.weather().set_loss(Some(22.0));
    let view = her_call.view();
    eventually("a smaller camera", || {
        view.borrow().strain == Strain::Reduced
    })
    .await;
    eventually("the film gives way", || {
        film_kbps().is_some_and(|kbps| kbps < 600.0)
    })
    .await;
    eventually_within(Duration::from_secs(12), "no camera", || {
        view.borrow().strain == Strain::Paused && !her_picture.is_showing()
    })
    .await;
    her_voice.hears(500.0, "Bob hears Alice").await;
    screen.sees_motion("the film goes on").await;
    assert_eq!(film.view().borrow().quality, chosen, "nobody chose less");

    hers.weather().set_loss(None);
    eventually_within(Duration::from_secs(8), "the camera is back", || {
        her_picture.is_showing()
    })
    .await;
    assert!(her_picture.size().1 <= 180, "a small one first");
    let patience = Duration::from_secs(40);
    eventually_within(patience, "nothing is wrong any more", || {
        view.borrow().strain == Strain::None
    })
    .await;
    eventually_within(patience, "all of her", || her_picture.size().1 == 720).await;
    eventually_within(patience, "and all of the film", || {
        film_kbps().is_some_and(|kbps| kbps > 1_500.0)
    })
    .await;

    // A share does not stay small because of a call that is over.
    hers.weather().set_loss(Some(22.0));
    eventually("the film gives way", || {
        film_kbps().is_some_and(|kbps| kbps < 600.0)
    })
    .await;
    her_call.leave().await;
    eventually_within(patience, "the film has everything again", || {
        film_kbps().is_some_and(|kbps| kbps > 1_500.0)
    })
    .await;
}
