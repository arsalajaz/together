//! Networks that let nothing through but a relay: the film and the call go over TURN, with the
//! passwords that the real server issues.

mod common;

use common::{Devices, connected, engine, join, microphone, pair, share, watch};
use vibe_media::{Presenter, ViewerPhase};
use vibe_testkit::{Relay, TestServer};

#[tokio::test(flavor = "multi_thread")]
async fn film_and_call_go_through_a_relay_when_nothing_else_works() {
    let relay = Relay::start().await;
    let server = TestServer::with_env(&relay.env());
    let (alice, bob) = pair(&server).await;
    let devices = Devices::default();
    let (hers, his) = (engine().relay_only(), engine().relay_only());

    let _presenter = Presenter::start(&hers, &alice, share(&hers, &devices, Some(440.0)))
        .await
        .expect("starts");
    let (viewer, eye, ear) = watch(&his, &bob).await;
    eye.sees_motion("Bob sees the film").await;
    ear.hears(440.0, "Bob hears the film").await;
    assert_eq!(viewer.view().borrow().phase, ViewerPhase::Connected);
    let received = viewer.stats().await;
    let (places, relayed) = relay.traffic().await;
    assert!(places >= 2, "both sides reserved a place: {places}");
    let film = usize::try_from(received.video_bytes + received.audio_bytes).expect("a size");
    assert!(
        film > 0 && relayed >= film,
        "{film} bytes, {relayed} relayed"
    );

    let voice = microphone(&hers, &devices, 500.0);
    let (her_call, she) = join(&hers, &alice, Some(voice), None).await;
    let voice = microphone(&his, &devices, 900.0);
    let (_his_call, he) = join(&his, &bob, Some(voice), None).await;
    connected(&her_call, "the call connects").await;
    he.of(&alice).1.hears(500.0, "Bob hears Alice").await;
    she.of(&bob).1.hears(900.0, "Alice hears Bob").await;
    let (places, _) = relay.traffic().await;
    assert!(places >= 4, "the call has places of its own: {places}");
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_relay_such_a_network_connects_nobody() {
    // Proves that the test above cannot pass over a direct connection.
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let devices = Devices::default();
    let (hers, his) = (engine().relay_only(), engine().relay_only());
    let _presenter = Presenter::start(&hers, &alice, share(&hers, &devices, None))
        .await
        .expect("starts");
    let (viewer, eye, _) = watch(&his, &bob).await;
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    assert_eq!(eye.changes(), 0);
    assert_ne!(viewer.view().borrow().phase, ViewerPhase::Connected);
}
