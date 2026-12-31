//! Speakers that WebRTC cannot open, and that the app plays through by itself. The device is
//! Windows' business; here is what it is given.

mod common;

use common::{Devices, connected, engine, join, microphone, pair};
use std::time::{Duration, Instant};
use vibe_capture::synthetic::strength;
use vibe_testkit::TestServer;

const VOICE: f32 = 500.0;
/// Ten milliseconds of two channels.
const PART: usize = 960;

/// One second as the speakers would play it, one channel of it. They ask when they need more.
async fn plays(next: &mut impl FnMut(&mut [i16]) -> bool) -> Vec<i16> {
    let (mut heard, started) = (Vec::new(), Instant::now());
    for step in 1..=100 {
        let mut part = [0; PART];
        assert!(next(&mut part), "there is something to play");
        heard.extend(part.iter().step_by(2));
        let due = Duration::from_millis(step * 10);
        tokio::time::sleep(due.saturating_sub(started.elapsed())).await;
    }
    heard
}

#[tokio::test(flavor = "multi_thread")]
async fn speakers_that_ask_for_the_sound_get_all_of_it_and_nobody_else_does() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let ((hers, his), devices) = ((engine(), engine()), Devices::default());
    let voice = microphone(&hers, &devices, VOICE);
    let (_her_call, _) = join(&hers, &alice, Some(voice), None).await;
    let (his_call, he) = join(&his, &bob, None, None).await;
    let (_, ear) = he.of(&alice);
    connected(&his_call, "connected").await;
    ear.hears(VOICE, "her voice arrives").await;

    let mut next = his.pretend_to_play(true).expect("they are open");
    ear.gets_nothing("it waits until the speakers want it")
        .await;
    plays(&mut next).await; // What had to wait.
    let heard = plays(&mut next).await;
    let strength = strength(&heard, VOICE);
    assert!(strength > 0.05, "{strength}: they play her voice");
    assert!(!next(&mut [0; 100]), "only whole parts");

    assert!(his.pretend_to_play(false).is_none());
    assert!(!next(&mut [0; PART]), "closed, they get nothing");
    ear.goes_on("and it is taken as before").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_anything_to_hear_the_speakers_are_told_so() {
    let engine = engine();
    let mut next = engine.pretend_to_play(true).expect("they are open");
    assert!(!next(&mut [0; PART]));
}
