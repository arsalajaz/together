//! Test sources and sinks. A source proves that it was released, a sink proves what arrived:
//! frame numbers read from the pixels, and tones found in the samples.
#![allow(dead_code)] // Each test file uses its own part.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use vibe_capture::synthetic::{
    Pattern, SyntheticScreen, SyntheticVideo, Tone, read_number, strength,
};
use vibe_capture::{CaptureError, Reshaping, Screen, VideoFrame};
use vibe_client::RoomClient;
use vibe_media::{
    AudioFeed, AudioListener, AudioMode, Call, CallPhase, CallSinks, Camera, CaptureGuard, Engine,
    Joining, Microphone, Presenter, Share, Timing, VideoFeed, VideoSink, Viewer,
};
use vibe_protocol::ParticipantId;
use vibe_protocol::quality::{PresetId, QualitySettings};
use vibe_protocol::room::CaptureSource;
use vibe_protocol::signaling::PeerAddress;
use vibe_render::{Frame, Matrix, Picture, Planes};
use vibe_testkit::{TestServer, eventually};

/// A silent engine that recovers sooner than people need it to.
pub fn engine() -> Engine {
    engine_with(AudioMode::Silent)
}

pub fn engine_with(audio: AudioMode) -> Engine {
    // `VIBE_TEST_LOG=debug` shows what happens. Never the engine's own log: it has addresses.
    if let Ok(level) = std::env::var("VIBE_TEST_LOG") {
        let filter = format!("vibe_media={level},vibe_client={level}");
        let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
    }
    Engine::new(
        audio,
        Timing {
            disconnected: Duration::from_secs(1),
            offer: Duration::from_secs(2),
            connect: Duration::from_secs(5),
            rebuild: Duration::from_secs(5),
        },
    )
}

pub async fn pair(server: &TestServer) -> (RoomClient, RoomClient) {
    let (alice, bob) = (server.client(), server.client());
    alice.create("Alice").await.expect("creates");
    let room = alice.room().expect("in a room").id.clone();
    bob.join(&room, "Bob").await.expect("joins");
    (alice, bob)
}

/// Counts devices that are running.
#[derive(Clone, Default)]
pub struct Devices(Arc<AtomicUsize>);

impl Devices {
    pub fn running(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }

    fn guard(&self, device: impl Send + 'static) -> CaptureGuard {
        Box::new(self.running_with(device))
    }

    fn running_with<D>(&self, device: D) -> Running<D> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Running(self.0.clone(), device)
    }
}

struct Running<D>(Arc<AtomicUsize>, #[allow(dead_code)] D);

impl<D> Drop for Running<D> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A test picture and its sound.
struct Film {
    /// `None`: a still one, which refuses to be reshaped.
    picture: Option<SyntheticScreen>,
    _grain: Option<SyntheticVideo>,
    _tone: Option<ToneThread>,
}

impl Screen for Running<Film> {
    fn reshape(&mut self, max_size: (u32, u32), fps: u32) -> Reshaping {
        match &mut self.1.picture {
            Some(picture) => picture.reshape(max_size, fps),
            None => {
                let refused = CaptureError::System("still".into());
                Box::pin(std::future::ready(Err(refused)))
            }
        }
    }
}

struct ToneThread(Arc<AtomicBool>);

impl Drop for ToneThread {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

fn tone(feed: AudioFeed, frequency: f32) -> ToneThread {
    let running = Arc::new(AtomicBool::new(true));
    std::thread::spawn({
        let running = running.clone();
        move || {
            let tone = Tone::new(frequency);
            let mut samples = vec![0; 480 * feed.channels()];
            let started = Instant::now();
            for step in 1u64.. {
                if !running.load(Ordering::Relaxed) {
                    return;
                }
                tone.fill(&mut samples, feed.channels());
                feed.push(&samples);
                let due = Duration::from_millis(step * 10);
                std::thread::sleep(due.saturating_sub(started.elapsed()));
            }
        }
    });
    ToneThread(running)
}

fn picture(feed: VideoFeed, format: (u32, u32, u32)) -> SyntheticVideo {
    SyntheticVideo::start(format, 0, move |_, frame| feed.push(&frame)).expect("a thread")
}

pub fn share(engine: &Engine, devices: &Devices, frequency: Option<f32>) -> Share {
    share_as(
        engine,
        devices,
        frequency,
        PresetId::P720F30,
        (1280, 720, 30),
    )
}

pub fn share_as(
    engine: &Engine,
    devices: &Devices,
    frequency: Option<f32>,
    preset: PresetId,
    format: (u32, u32, u32),
) -> Share {
    let video = engine.share_feed((format.0, format.1));
    let sound = frequency.map(|_| engine.share_sound());
    let to = video.clone();
    let picture = SyntheticScreen::start(format, 0, move |frame| to.push(&frame));
    let capture = Box::new(devices.running_with(Film {
        picture: Some(picture.expect("a thread")),
        _grain: None,
        _tone: sound.clone().zip(frequency).map(|(s, f)| tone(s, f)),
    }));
    Share {
        source: CaptureSource::Window,
        video,
        sound,
        quality: QualitySettings::preset(preset),
        capture,
    }
}

/// A film with a wide band of noise, as grainy as an old one. The other pictures are so simple
/// that they never need what they may use; this one takes all of it.
pub fn grainy_share(engine: &Engine, devices: &Devices, frequency: f32) -> Share {
    let (video, sound) = (engine.share_feed((1280, 720)), engine.share_sound());
    let to = video.clone();
    let mut seed = 1_u32;
    let mut pattern = Pattern::new(1280, 720, 0);
    let grain = SyntheticVideo::start((1280, 720, 30), 0, move |number, frame| {
        let mut planes = (*pattern.draw(number)).clone();
        let width = planes.width as usize;
        for four in planes.y[width * 200..width * 500].as_chunks_mut::<4>().0 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            four.copy_from_slice(&seed.to_ne_bytes());
        }
        to.push(&VideoFrame::from_planes(
            Arc::new(planes),
            frame.captured_at,
        ));
    });
    let capture = Box::new(devices.running_with(Film {
        picture: None,
        _grain: Some(grain.expect("a thread")),
        _tone: Some(tone(sound.clone(), frequency)),
    }));
    Share {
        source: CaptureSource::Window,
        video,
        sound: Some(sound),
        quality: QualitySettings::preset(PresetId::P720F30),
        capture,
    }
}

/// A paused film: one frame, number 7, and never another.
pub fn still_share(engine: &Engine, devices: &Devices) -> Share {
    let video = engine.share_feed((1280, 720));
    let planes = Pattern::new(1280, 720, 0).draw(7);
    video.push(&VideoFrame::from_planes(planes, Instant::now()));
    Share {
        source: CaptureSource::Window,
        video,
        sound: None,
        quality: QualitySettings::preset(PresetId::P720F30),
        capture: Box::new(devices.running_with(Film {
            picture: None,
            _grain: None,
            _tone: None,
        })),
    }
}

pub fn camera(engine: &Engine, devices: &Devices) -> Camera {
    camera_as(engine, devices, (640, 360, 20))
}

pub fn camera_as(engine: &Engine, devices: &Devices, format: (u32, u32, u32)) -> Camera {
    let feed = engine.camera_feed();
    let capture = devices.guard(picture(feed.clone(), format));
    Camera { feed, capture }
}

pub fn microphone(engine: &Engine, devices: &Devices, frequency: f32) -> Microphone {
    let feed = engine.voice_feed();
    let capture = devices.guard(tone(feed.clone(), frequency));
    Microphone::Feed(feed, capture)
}

#[derive(Default)]
struct Seen {
    /// The last number, and how often it was a new one.
    number: Option<u64>,
    changes: usize,
    unreadable: usize,
    size: (u32, u32),
    cleared: usize,
    showing: bool,
    frames: usize,
    /// Red, green and blue near the top left corner, averaged over a small square.
    colour: [f32; 3],
}

/// Looks at incoming pictures.
#[derive(Clone, Default)]
pub struct Eye(Arc<Mutex<Seen>>);

/// The colour at a sixteenth of the picture from its top left corner, as the app would show it.
fn colour_near_corner(picture: &Picture<'_>) -> [f32; 3] {
    let (x, y) = (picture.width / 16, picture.height / 16);
    let at = |data: &[u8], index: u32| data.get(index as usize).map_or(0.0, |v| f32::from(*v));
    let half = |stride: u32| y / 2 * stride + x / 2;
    let [luma, u, v] = match &picture.planes {
        Planes::I420 { y: luma, u, v } => [
            at(luma.data, y * luma.stride + x),
            at(u.data, half(u.stride)),
            at(v.data, half(v.stride)),
        ],
        Planes::Nv12 { y: luma, uv } => {
            let index = y / 2 * uv.stride + x / 2 * 2;
            [
                at(luma.data, y * luma.stride + x),
                at(uv.data, index),
                at(uv.data, index + 1),
            ]
        }
    };
    let (luma, u, v) = if picture.colour.full_range {
        (luma / 255.0, (u - 128.0) / 255.0, (v - 128.0) / 255.0)
    } else {
        (
            (luma - 16.0) / 219.0,
            (u - 128.0) / 224.0,
            (v - 128.0) / 224.0,
        )
    };
    let (kr, kb) = match picture.colour.matrix {
        Matrix::Bt601 => (0.299, 0.114),
        Matrix::Bt709 => (0.2126, 0.0722),
    };
    let red = luma + 2.0 * (1.0 - kr) * v;
    let blue = luma + 2.0 * (1.0 - kb) * u;
    let green = (luma - kr * red - kb * blue) / (1.0 - kr - kb);
    [red, green, blue].map(|c| (c * 255.0).round().clamp(0.0, 255.0))
}

impl VideoSink for Eye {
    fn frame(&self, frame: Box<dyn Frame>) {
        frame.with_picture(&mut |picture| {
            let mut seen = self.0.lock();
            seen.showing = true;
            seen.size = (picture.width, picture.height);
            seen.frames += 1;
            seen.colour = colour_near_corner(&picture);
            match read_number(&picture) {
                None => seen.unreadable += 1,
                number if number != seen.number => {
                    seen.number = number;
                    seen.changes += 1;
                }
                _ => {}
            }
        });
    }

    fn clear(&self) {
        let mut seen = self.0.lock();
        seen.showing = false;
        seen.cleared += 1;
    }
}

impl Eye {
    pub fn changes(&self) -> usize {
        self.0.lock().changes
    }

    pub fn frames(&self) -> usize {
        self.0.lock().frames
    }

    pub fn colour(&self) -> [f32; 3] {
        self.0.lock().colour
    }

    pub fn number(&self) -> Option<u64> {
        self.0.lock().number
    }

    pub fn size(&self) -> (u32, u32) {
        self.0.lock().size
    }

    pub fn is_showing(&self) -> bool {
        self.0.lock().showing
    }

    /// Waits for pictures that were captured after now, with new numbers in them.
    pub async fn sees_motion(&self, what: &str) {
        let before = self.changes();
        eventually(what, || self.changes() >= before + 10).await;
    }
}

/// Listens to incoming sound, mixed to one channel. Keeps the last half second.
#[derive(Clone, Default)]
pub struct Ear(Arc<Mutex<Vec<i16>>>);

const HEARD: usize = 24_000;

impl Ear {
    pub fn listener(&self) -> AudioListener {
        let heard = self.0.clone();
        Arc::new(move |samples, channels| {
            let mut heard = heard.lock();
            let mix = |frame: &[i16]| {
                (frame.iter().map(|s| i32::from(*s)).sum::<i32>() / frame.len() as i32) as i16
            };
            heard.extend(samples.chunks(channels.max(1) as usize).map(mix));
            let extra = heard.len().saturating_sub(HEARD);
            heard.drain(..extra);
        })
    }

    pub fn strength(&self, frequency: f32) -> f32 {
        let heard = self.0.lock();
        if heard.len() < HEARD {
            return 0.0;
        }
        strength(&heard, frequency)
    }

    /// The loudest sample, from 0 to 1.
    pub fn loudness(&self) -> f32 {
        let heard = self.0.lock();
        let peak = heard.iter().map(|s| s.unsigned_abs()).max();
        f32::from(peak.unwrap_or(0)) / 32_768.0
    }

    /// The root mean square of what was heard last, from 0 to 1.
    pub fn power(&self) -> f32 {
        let heard = self.0.lock();
        let sum: f32 = heard.iter().map(|&s| f32::from(s).powi(2)).sum();
        (sum / heard.len().max(1) as f32).sqrt() / 32_768.0
    }

    pub async fn hears(&self, frequency: f32, what: &str) {
        eventually(what, || self.strength(frequency) > 0.05).await;
    }

    /// Any sound, silence too, as long as it keeps coming.
    pub async fn goes_on(&self, what: &str) {
        self.0.lock().clear();
        eventually(what, || self.0.lock().len() > HEARD / 2).await;
    }

    /// Not even silence.
    pub async fn gets_nothing(&self, what: &str) {
        self.0.lock().clear();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(self.0.lock().len(), 0, "{what}");
    }

    pub async fn stops_hearing(&self, frequency: f32, what: &str) {
        eventually(what, || self.strength(frequency) < 0.002).await;
    }
}

/// Everybody else in a call, as one person sees and hears them.
#[derive(Clone, Default)]
pub struct Others(Arc<Mutex<HashMap<ParticipantId, (Eye, Ear)>>>);

impl Others {
    pub fn of(&self, client: &RoomClient) -> (Eye, Ear) {
        self.of_id(&client.participant_id().expect("in a room"))
    }

    pub fn of_id(&self, id: &ParticipantId) -> (Eye, Ear) {
        self.0.lock().entry(id.clone()).or_default().clone()
    }
}

impl CallSinks for Others {
    fn video(&self, member: &ParticipantId) -> Arc<dyn VideoSink> {
        Arc::new(self.0.lock().entry(member.clone()).or_default().0.clone())
    }

    fn listener(&self, member: &ParticipantId) -> Option<AudioListener> {
        let ear = self.0.lock().entry(member.clone()).or_default().1.clone();
        Some(ear.listener())
    }
}

/// Watches what is shared in the room, once it is.
pub async fn watch(engine: &Engine, client: &RoomClient) -> (Viewer, Eye, Ear) {
    let live = || {
        client.room().and_then(|room| {
            room.screen.live().map(|(s, p, c)| {
                (
                    s.clone(),
                    PeerAddress {
                        participant_id: p.clone(),
                        client: c,
                    },
                )
            })
        })
    };
    eventually("something is shared", || live().is_some()).await;
    let (session, presenter) = live().expect("just seen");
    let (eye, ear) = (Eye::default(), Ear::default());
    let (sink, listener) = (Arc::new(eye.clone()), Some(ear.listener()));
    let viewer = Viewer::start(engine, client, session, presenter, sink, listener);
    (viewer, eye, ear)
}

pub async fn ended(presenter: &Presenter) {
    let mut view = presenter.view();
    let ended = view.wait_for(|view| view.ended.is_some());
    tokio::time::timeout(Duration::from_secs(10), ended)
        .await
        .expect("the share ends")
        .expect("it says so");
}

pub async fn join(
    engine: &Engine,
    client: &RoomClient,
    microphone: Option<Microphone>,
    camera: Option<Camera>,
) -> (Call, Others) {
    let others = Others::default();
    let sinks = Arc::new(others.clone());
    let joining = Joining {
        microphone,
        microphone_on: true,
        camera,
        photos: true,
        ..Default::default()
    };
    let call = Call::join(engine, client, joining, sinks);
    (call.await.expect("joins the call"), others)
}

pub async fn connected(call: &Call, what: &str) {
    let view = call.view();
    eventually(what, || {
        let view = view.borrow();
        view.members.len() == 1 && view.members[0].phase == CallPhase::Connected
    })
    .await;
}
