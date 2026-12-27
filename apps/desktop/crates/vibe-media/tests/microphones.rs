//! Microphones that come and go, and what is left of a voice when the noise is gone.

#![allow(clippy::print_stdout)] // Measurements, shown with `--nocapture`.

mod common;

use common::{Ear, connected, engine, engine_with, join, pair};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};
use vibe_media::{AudioMode, Engine, Microphone, NoiseReduction, PretendDesk};
use vibe_testkit::{TestServer, eventually};

const LAPTOP: f32 = 500.0;
const HEADSET: f32 = 900.0;

fn desk() -> (PretendDesk, Engine) {
    let desk = PretendDesk::default();
    desk.plug_in("Laptop", LAPTOP);
    desk.plug_in("Headset", HEADSET);
    let engine = engine_with(AudioMode::Pretend(desk.clone()));
    (desk, engine)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_microphone_is_replaced_in_the_middle_of_a_call() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let ((desk, hers), his) = (desk(), engine());
    let voice = Microphone::Device(hers.record());
    let (her_call, _) = join(&hers, &alice, Some(voice), None).await;
    let (_his_call, he) = join(&his, &bob, None, None).await;
    let (_, ear) = he.of(&alice);
    let view = her_call.view();
    let used = || view.borrow().microphone.as_ref().map(|m| m.name.clone());
    connected(&her_call, "connected").await;
    ear.hears(LAPTOP, "the system's choice is heard").await;
    assert_eq!(used().as_deref(), Some("Laptop"));

    hers.choose_microphone(Some("Headset".into()));
    ear.hears(HEADSET, "the new one is heard").await;
    ear.stops_hearing(LAPTOP, "and only that").await;
    eventually("she sees which one", || {
        used().as_deref() == Some("Headset")
    })
    .await;

    // Unplugged: she goes on with the other one, and gets hers back.
    desk.unplug("Headset");
    ear.hears(LAPTOP, "the one that is left is heard").await;
    desk.plug_in("Headset", HEADSET);
    ear.hears(HEADSET, "her choice is back").await;

    // Muted, nothing that happens to the devices makes her heard.
    her_call.set_microphone_on(false);
    ear.stops_hearing(HEADSET, "she is silent").await;
    for change in 0..4 {
        match change {
            0 => desk.unplug("Headset"),
            1 => desk.plug_in("Headset", HEADSET),
            2 => hers.choose_microphone(Some("Laptop".into())),
            _ => hers.reduce_noise(true),
        }
        tokio::time::sleep(Duration::from_millis(700)).await;
        for frequency in [LAPTOP, HEADSET] {
            let heard = ear.strength(frequency);
            assert!(heard < 0.002, "change {change}: {heard} of {frequency}");
        }
        let view = view.borrow();
        assert!(!view.microphone_on, "still off after change {change}");
        assert!(view.has_microphone);
    }
    her_call.set_microphone_on(true);
    ear.hears(LAPTOP, "she turns it on herself").await;

    // Without any microphone she stays in the call, and hears the others.
    desk.unplug("Laptop");
    desk.unplug("Headset");
    eventually("none is left", || !view.borrow().has_microphone).await;
    let told = || {
        let room = bob.room().expect("in a room");
        let me = alice.participant_id().expect("in a room");
        room.call.member(&me).is_some_and(|m| m.audio)
    };
    eventually("Bob sees it", || !told()).await;
    assert!(view.borrow().ended.is_none());
    desk.plug_in("Laptop", LAPTOP);
    ear.hears(LAPTOP, "and is heard as soon as there is one")
        .await;
    eventually("Bob sees that too", told).await;

    drop(her_call);
    eventually("the microphone is released", || desk.recording() == 0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_preview_is_heard_by_nobody_and_goes_over_into_the_call() {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let ((desk, hers), his) = (desk(), engine());
    let (_his_call, he) = join(&his, &bob, None, None).await;
    let (_, ear) = he.of(&alice);

    let looking = hers.look_for_microphones();
    let names: Vec<_> = hers.microphones().into_iter().map(|m| m.name).collect();
    assert_eq!(names, ["Laptop", "Headset"]);
    assert_eq!(desk.recording(), 0, "looking does not open one");
    drop(looking);

    let preview = hers.record();
    eventually("the meter moves", || hers.microphone_level() > 0.05).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(ear.strength(LAPTOP) < 0.002, "Bob hears nothing yet");
    drop(preview);
    assert_eq!(desk.recording(), 0, "cancelled: it is released");

    let preview = hers.record();
    let voice = Microphone::Device(preview);
    let (her_call, _) = join(&hers, &alice, Some(voice), None).await;
    ear.hears(LAPTOP, "now he does").await;
    her_call.leave().await;
    assert_eq!(desk.recording(), 0);

    // One that another program holds.
    desk.refuse("Laptop");
    let other = hers.record();
    let used = other.microphone().map(|m| m.name);
    assert_eq!(used.as_deref(), Some("Headset"));
}

/// What a microphone would pick up.
#[derive(Clone, Copy)]
#[repr(u8)]
enum Heard {
    /// Something like vowels, four times a second.
    Speech,
    /// A machine that runs up and down. WebRTC's own filter is made for steady noise.
    Machine,
}

/// Records it until the test is over, through everything that WebRTC does with a real one.
fn record(engine: &Engine, what: &Arc<AtomicU8>, rate: u64) {
    let (engine, what) = (engine.clone(), Arc::downgrade(what));
    std::thread::spawn(move || {
        let started = Instant::now();
        let mut random = 1u32;
        for step in 0u64.. {
            let Some(what) = what.upgrade() else { return };
            let samples: Vec<i16> = (0..rate / 100)
                .map(|i| {
                    let t = (step * rate / 100 + i) as f32 / rate as f32;
                    let turn = |frequency: f32| (std::f32::consts::TAU * frequency * t).sin();
                    random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let noise = (random >> 16) as f32 / 32_768.0 - 1.0;
                    let sample = if what.load(Ordering::Relaxed) == Heard::Speech as u8 {
                        // Harmonics of a voice that rises and falls a little.
                        let pitch = 140.0 + 6.0 * turn(0.7);
                        let voice: f32 = (1..24u8)
                            .map(|n| {
                                let at = pitch * f32::from(n);
                                let near = |formant: f32| (-((at - formant) / 180.0).powi(2)).exp();
                                turn(at) * (near(600.0) + 0.6 * near(1_200.0) + 0.3 * near(2_500.0))
                            })
                            .sum();
                        voice * (0.5 + 0.5 * turn(4.0)) * 0.25
                    } else {
                        let motor: f32 = (1..12u8)
                            .map(|n| turn(50.0 * f32::from(n)) / f32::from(n))
                            .sum();
                        (motor * 0.1 + noise * 0.02) * (0.6 + 0.4 * turn(3.0))
                    };
                    (sample * 32_767.0) as i16
                })
                .collect();
            engine.pretend_to_record(&samples);
            let due = Duration::from_millis((step + 1) * 10);
            std::thread::sleep(due.saturating_sub(started.elapsed()));
        }
    });
}

/// The way of a real microphone: echo cancellation, automatic volume, noise reduction, mute.
/// Returns how loud the machine was before, and after.
async fn records(rate: u64, reduction: NoiseReduction) -> (f32, f32) {
    let server = TestServer::start();
    let (alice, bob) = pair(&server).await;
    let (hers, his) = (engine(), engine());
    hers.reduce_noise(false);
    let recording = hers.record();
    let voice = Microphone::Device(recording);
    let (her_call, _) = join(&hers, &alice, Some(voice), None).await;
    let (_his_call, he) = join(&his, &bob, None, None).await;
    connected(&her_call, "connected").await;
    let (_, ear) = he.of(&alice);
    let what = Arc::new(AtomicU8::new(Heard::Speech as u8));
    record(&hers, &what, rate);
    eventually("something is heard", || ear.loudness() > 0.05).await;

    let settled = async |ear: &Ear| {
        // Longer than the ear remembers, so that it has forgotten what was before.
        tokio::time::sleep(Duration::from_secs(2)).await;
        ear.power()
    };
    let speech = settled(&ear).await;
    what.store(Heard::Machine as u8, Ordering::Relaxed);
    let machine = settled(&ear).await;
    hers.reduce_noise(true);
    let machine_left = settled(&ear).await;
    what.store(Heard::Speech as u8, Ordering::Relaxed);
    let speech_left = settled(&ear).await;
    println!(
        "{rate} Hz: speech {speech:.4} -> {speech_left:.4}, machine {machine:.4} -> {machine_left:.4}"
    );
    assert_eq!(hers.noise_reduction(), reduction);
    assert!(machine > 0.01, "{machine}: there was something to filter");
    assert!(speech_left > speech / 2.0, "{speech_left} of {speech}");

    her_call.set_microphone_on(false);
    let muted = settled(&ear).await;
    assert!(muted < 0.0005, "{muted}");
    hers.reduce_noise(false);
    let muted = settled(&ear).await;
    assert!(
        muted < 0.0005,
        "still, after the track was replaced: {muted}"
    );
    (machine, machine_left)
}

#[tokio::test(flavor = "multi_thread")]
async fn noise_is_taken_out_of_what_a_microphone_records_and_the_voice_is_not() {
    let (before, after) = records(48_000, NoiseReduction::On).await;
    assert!(after < before / 10.0, "{after} of {before}");
}

/// Wireless headsets record like this while they also play. WebRTC's own filter does what it
/// can, and the voice is left alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_microphone_with_a_low_rate_keeps_the_simple_filter() {
    let (before, after) = records(16_000, NoiseReduction::Narrow).await;
    assert!(after < before * 1.2, "{after} of {before}");
}
