//! Photos of the others in a call, over real connections.

mod common;

use common::{Devices, camera_as, connected, engine, join, pair};
use std::time::Duration;
use vibe_media::{Call, Photo, PhotoFailure};
use vibe_photo::Still;
use vibe_testkit::{TestServer, eventually};

/// Larger than what a call shows of a camera while it is small.
const HERS: (u32, u32, u32) = (1280, 720, 20);
const HIS: (u32, u32, u32) = (640, 480, 20);
/// Next to the top left corner of the test picture.
const PATCH: [u8; 3] = [200, 60, 40];

async fn can_take(call: &Call, wanted: bool, what: &str) {
    let view = call.view();
    eventually(what, || {
        let view = view.borrow();
        view.members.first().is_some_and(|m| m.photos == wanted)
    })
    .await;
}

fn is_like_the_camera(photo: &Photo, (width, height, _): (u32, u32, u32)) {
    assert_eq!((photo.width, photo.height), (width, height));
    let still = Still::from_jpeg(&photo.jpeg).expect("a photo that can be shown");
    assert_eq!((still.width, still.height), (width, height));
    let (x, y) = (width as usize / 16, height as usize / 16);
    let at = (y * width as usize + x) * 4;
    let seen = &still.rgba[at..at + 3];
    let near = seen.iter().zip(PATCH).all(|(a, b)| a.abs_diff(b) < 12);
    assert!(near, "{seen:?} is another colour than {PATCH:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn each_can_take_a_photo_of_the_other_at_the_size_of_their_camera() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let camera = camera_as(&hers, &devices, HERS);
    let (her_call, _) = join(&hers, &alice, None, Some(camera)).await;
    let camera = camera_as(&his, &devices, HIS);
    let (his_call, _) = join(&his, &bob, None, Some(camera)).await;
    connected(&her_call, "Alice is connected").await;
    let (her_id, his_id) = (
        alice.participant_id().unwrap(),
        bob.participant_id().unwrap(),
    );
    // Whoever offers opens the channel for both, and says hello as soon as it is open.
    can_take(&her_call, true, "Alice can take photos").await;
    can_take(&his_call, true, "Bob can take photos").await;
    // As small as they may be shown, a photo has the size of the camera.
    his_call.set_layout([(her_id.clone(), 3)].into());

    let of_her = his_call
        .take_photo(&her_id)
        .await
        .expect("a photo of Alice");
    is_like_the_camera(&of_her, HERS);
    let told = her_call.view();
    eventually("Alice is told by whom", || {
        told.borrow().photographed == Some((his_id.clone(), 1))
    })
    .await;
    assert_eq!(his_call.view().borrow().photographed, None);
    let of_him = her_call.take_photo(&his_id).await.expect("a photo of Bob");
    is_like_the_camera(&of_him, HIS);

    // One at a time, and not again at once.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let (first, second) = tokio::join!(his_call.take_photo(&her_id), his_call.take_photo(&her_id));
    let mut both = [first.is_ok(), second == Err(PhotoFailure::Failed)];
    if first.is_err() {
        both = [second.is_ok(), first == Err(PhotoFailure::Failed)];
    }
    assert_eq!(both, [true; 2]);
    eventually("she is told of that one, too", || {
        told.borrow().photographed == Some((his_id.clone(), 2))
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_is_photographed_against_their_will_or_without_a_camera() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let camera = camera_as(&hers, &devices, HERS);
    let (her_call, _) = join(&hers, &alice, None, Some(camera)).await;
    let (his_call, _) = join(&his, &bob, None, None).await;
    let (her_id, his_id) = (
        alice.participant_id().unwrap(),
        bob.participant_id().unwrap(),
    );
    can_take(&her_call, true, "Alice can ask").await;
    can_take(&his_call, true, "Bob can ask").await;
    let of_him = her_call.take_photo(&his_id).await;
    assert_eq!(of_him, Err(PhotoFailure::CameraOff));

    her_call.allow_photos(false);
    can_take(&his_call, false, "Bob knows that she does not want it").await;
    let of_her = his_call.take_photo(&her_id).await;
    assert_eq!(of_her, Err(PhotoFailure::NotAllowed));
    can_take(&her_call, true, "which says nothing about him").await;
    her_call.allow_photos(true);
    can_take(&his_call, true, "she changed her mind").await;

    // The camera goes off, or the choice changes, while the photo is taken.
    let (of_her, ()) = tokio::join!(his_call.take_photo(&her_id), async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        her_call.set_camera(None);
    });
    assert_eq!(of_her, Err(PhotoFailure::CameraOff));
    her_call.set_camera(Some(camera_as(&hers, &devices, HERS)));
    tokio::time::sleep(Duration::from_secs(1)).await;
    let (of_her, ()) = tokio::join!(his_call.take_photo(&her_id), async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        her_call.allow_photos(false);
    });
    assert_eq!(of_her, Err(PhotoFailure::NotAllowed));
    assert_eq!(her_call.view().borrow().photographed, None, "none was sent");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_interrupted_photo_never_arrives_and_a_new_connection_takes_new_ones() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his, devices) = (engine(), engine(), Devices::default());
    let camera = camera_as(&hers, &devices, HERS);
    let (her_call, _) = join(&hers, &alice, None, Some(camera)).await;
    let (his_call, _) = join(&his, &bob, None, None).await;
    let her_id = alice.participant_id().unwrap();
    can_take(&his_call, true, "Bob can take photos").await;

    let (of_her, ()) = tokio::join!(his_call.take_photo(&her_id), async {
        tokio::time::sleep(Duration::from_millis(150)).await;
        her_call.leave().await;
    });
    assert_eq!(of_her, Err(PhotoFailure::Failed));
    let view = his_call.view();
    eventually("she is gone", || view.borrow().members.is_empty()).await;
    let of_nobody = his_call.take_photo(&her_id).await;
    assert_eq!(of_nobody, Err(PhotoFailure::Unavailable));
    assert_eq!(devices.running(), 0);

    let camera = camera_as(&hers, &devices, HERS);
    let (_her_call, _) = join(&hers, &alice, None, Some(camera)).await;
    can_take(&his_call, true, "and back").await;
    let of_her = his_call.take_photo(&her_id).await.expect("another photo");
    is_like_the_camera(&of_her, HERS);
    his_call.leave().await;
    let of_her = his_call.take_photo(&her_id).await;
    assert_eq!(of_her, Err(PhotoFailure::Unavailable));
}
