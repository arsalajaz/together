//! From this computer's cameras, screens and microphone to the media engine.

use parking_lot::Mutex;
use std::sync::Arc;
use vibe_capture::{
    Access, CameraCapture, CameraHandlers, CameraInfo, CaptureEnd, CaptureError, Device, Screen,
    ScreenCapture, ScreenHandlers, ScreenOptions, ScreenPick, SoundScope, SourceKind, VideoFrame,
};
use vibe_media::{Camera, CaptureGuard, Engine, MicrophoneInfo, Share, SpeakerInfo};
use vibe_protocol::quality::QualitySettings;
use vibe_protocol::room::CaptureSource;
use vibe_render::Broadcast;

/// Called when a device stops by itself: unplugged, closed, or stopped from the system's menu.
pub type Ended = Arc<dyn Fn(CaptureEnd) + Send + Sync>;

/// What a call could use now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub microphones: Vec<MicrophoneInfo>,
    /// The one that the system prefers.
    pub default_microphone: Option<MicrophoneInfo>,
    pub microphone_in_use: Option<MicrophoneInfo>,
    pub speakers: Vec<SpeakerInfo>,
    /// Those that the system prefers.
    pub default_speaker: Option<SpeakerInfo>,
    pub speaker_in_use: Option<SpeakerInfo>,
    /// The system's choice comes first.
    pub cameras: Vec<CameraInfo>,
}

/// What is shared, in words for the person who shares it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shared {
    pub kind: SourceKind,
    pub app: Option<String>,
    pub sound: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Devices {
    Real,
    /// Test pictures and tones. Exists only in development builds.
    #[cfg(feature = "synthetic")]
    Synthetic {
        /// Tells the test pictures of two people apart.
        seed: u32,
    },
}

/// Shows a person their own share, without its sound, or their own camera. Hidden, it costs
/// nothing.
pub struct Preview {
    picture: Arc<Broadcast>,
    state: Mutex<PreviewState>,
}

struct PreviewState {
    shown: bool,
    /// A screen can stand still for long. This is what to show when it is wanted again.
    last: Option<VideoFrame>,
}

impl Preview {
    pub fn new(picture: Arc<Broadcast>, shown: bool) -> Self {
        let state = PreviewState { shown, last: None };
        Self {
            picture,
            state: Mutex::new(state),
        }
    }

    fn push(&self, frame: VideoFrame) {
        let mut state = self.state.lock();
        if state.shown {
            self.picture.push(Box::new(frame.clone()));
        }
        state.last = Some(frame);
    }

    pub fn is_shown(&self) -> bool {
        self.state.lock().shown
    }

    pub fn show(&self, shown: bool) {
        let mut state = self.state.lock();
        state.shown = shown;
        match &state.last {
            Some(frame) if shown => self.picture.push(Box::new(frame.clone())),
            _ => self.picture.clear(),
        }
    }
}

/// The person's choice of a source, still without a capture. The same one can be captured again.
#[derive(Clone)]
pub enum Choice {
    Real(ScreenPick),
    #[cfg(feature = "synthetic")]
    Synthetic(SourceKind),
}

impl Choice {
    pub fn kind(&self) -> SourceKind {
        match self {
            Self::Real(pick) => pick.kind(),
            #[cfg(feature = "synthetic")]
            Self::Synthetic(kind) => *kind,
        }
    }

    fn app(&self) -> Option<String> {
        match self {
            Self::Real(pick) => pick.app_name(),
            #[cfg(feature = "synthetic")]
            Self::Synthetic(_) => Some("a test picture".into()),
        }
    }
}

impl Devices {
    pub fn is_real(self) -> bool {
        matches!(self, Self::Real)
    }

    /// Lets the person choose. Runs on the main thread. On Windows the app lists the windows
    /// and displays itself (`vibe_capture::sources`).
    pub async fn choose(self, kind: SourceKind) -> Result<Choice, CaptureError> {
        match self {
            #[cfg(target_os = "macos")]
            Self::Real => Ok(Choice::Real(vibe_capture::pick(kind)?.await?)),
            #[cfg(not(target_os = "macos"))]
            Self::Real => {
                let _ = kind;
                Err(CaptureError::Unsupported)
            }
            #[cfg(feature = "synthetic")]
            Self::Synthetic { .. } => {
                synthetic::choosing().await?;
                Ok(Choice::Synthetic(kind))
            }
        }
    }

    /// Makes the system ask, if it has not yet.
    pub async fn request_access(self, device: Device) -> Access {
        match self {
            Self::Real => device.request_access().await,
            #[cfg(feature = "synthetic")]
            Self::Synthetic { .. } => synthetic::access(device),
        }
    }

    /// What is connected. Nothing is turned on, and nobody is asked. Blocks for a moment. The
    /// microphones and speakers are known while the engine looks for them.
    pub fn look(self, engine: &Engine) -> Found {
        Found {
            microphones: engine.microphones(),
            default_microphone: engine.default_microphone(),
            microphone_in_use: engine.microphone_in_use(),
            speakers: engine.speakers(),
            default_speaker: engine.default_speaker(),
            speaker_in_use: engine.speaker_in_use(),
            cameras: self.cameras(),
        }
    }

    fn cameras(self) -> Vec<CameraInfo> {
        match self {
            Self::Real => vibe_capture::cameras(),
            #[cfg(feature = "synthetic")]
            Self::Synthetic { .. } => synthetic::cameras(),
        }
    }

    /// This one, or the system's choice when it is away or there is no wish.
    pub fn find_camera(self, id: Option<&str>) -> Option<CameraInfo> {
        let mut cameras = self.cameras();
        let place = cameras
            .iter()
            .position(|camera| Some(camera.id.as_str()) == id);
        (!cameras.is_empty()).then(|| cameras.swap_remove(place.unwrap_or(0)))
    }

    /// Turns on this camera, and shows it in `preview` too. Blocks for a moment.
    pub fn camera(
        self,
        engine: &Engine,
        camera: &CameraInfo,
        preview: Arc<Preview>,
        ended: Ended,
    ) -> Result<Camera, CaptureError> {
        let feed = engine.camera_feed();
        let to = feed.clone();
        let show = move |frame: VideoFrame| {
            to.push(&frame);
            preview.push(frame);
        };
        let capture: CaptureGuard = match self {
            Self::Real => Box::new(CameraCapture::start(
                Some(&camera.id),
                CameraHandlers {
                    picture: Box::new(show),
                    ended: Box::new(move |reason| ended(reason)),
                },
            )?),
            #[cfg(feature = "synthetic")]
            Self::Synthetic { seed } => synthetic::camera(camera, seed, ended, show)?,
        };
        Ok(Camera { feed, capture })
    }

    /// Starts to capture what was chosen. Nobody gets it yet.
    pub async fn share(
        self,
        engine: Engine,
        choice: Choice,
        sound: bool,
        quality: QualitySettings,
        preview: Arc<Preview>,
        ended: Ended,
    ) -> Result<(Share, Shared), CaptureError> {
        let kind = choice.kind();
        let sound = sound && self.sound_of(kind) != SoundScope::Unavailable;
        let shared = Shared {
            kind,
            app: choice.app(),
            sound,
        };
        let preset = quality.preset_id.preset();
        let max_size = (preset.width, preset.height);
        let video = engine.share_feed(max_size);
        let sound = sound.then(|| engine.share_sound());
        let to_video = video.clone();
        let show = move |frame: VideoFrame| {
            to_video.push(&frame);
            preview.push(frame);
        };
        let capture: Box<dyn Screen> = match choice {
            Choice::Real(pick) => {
                let to_sound = sound.clone();
                let handlers = ScreenHandlers {
                    picture: Box::new(show),
                    sound: Box::new(move |samples| {
                        if let Some(feed) = &to_sound {
                            feed.push(samples);
                        }
                    }),
                    ended: Box::new(move |reason| ended(reason)),
                };
                let options = ScreenOptions {
                    sound: sound.is_some(),
                    max_size,
                    fps: preset.frame_rate,
                };
                Box::new(ScreenCapture::start(pick, options, handlers).await?)
            }
            #[cfg(feature = "synthetic")]
            Choice::Synthetic(_) => {
                let format = (preset.width, preset.height, preset.frame_rate);
                synthetic::film(format, kind, sound.clone(), show)?
            }
        };
        let source = match kind {
            SourceKind::Window => CaptureSource::Window,
            SourceKind::Display => CaptureSource::Screen,
        };
        Ok((
            Share {
                source,
                video,
                sound,
                quality,
                capture,
            },
            shared,
        ))
    }

    pub fn sound_of(self, kind: SourceKind) -> SoundScope {
        match self {
            Self::Real => kind.sound(),
            #[cfg(feature = "synthetic")]
            Self::Synthetic { .. } => match kind {
                SourceKind::Window => SoundScope::App,
                SourceKind::Display => SoundScope::EverythingElse,
            },
        }
    }
}

/// Test pictures and tones, and what the walkthrough asks of them.
#[cfg(feature = "synthetic")]
pub mod synthetic {
    use super::{Access, CaptureError, CaptureGuard, Device, Ended, SourceKind};
    use futures_channel::oneshot;
    use parking_lot::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Arc, LazyLock};
    use std::time::{Duration, Instant};
    use vibe_capture::synthetic::{SyntheticScreen, SyntheticVideo, Tone};
    use vibe_capture::{CameraInfo, CaptureEnd, Reshaping, Screen, VideoFrame};
    use vibe_media::{AudioFeed, PretendDesk};

    static RUNNING: AtomicUsize = AtomicUsize::new(0);
    static CHOOSING_MS: AtomicU64 = AtomicU64::new(0);
    static NEXT: AtomicU8 = AtomicU8::new(0);

    /// How many test devices of this program run now.
    pub fn running() -> usize {
        RUNNING.load(Ordering::SeqCst) + desk().recording()
    }

    /// The microphones, by name.
    pub const MICROPHONES: [&str; 2] = ["Desk microphone", "Headset"];
    /// The tones that stand for this person's voice, one for each microphone.
    pub const VOICES: [f32; 2] = [960.0, 1_180.0];
    /// The speakers. The first ones are the system's choice.
    pub const SPEAKERS: [&str; 2] = ["Desk speakers", "Headphones"];
    /// The cameras. The first one is the system's choice.
    pub const CAMERAS: [&str; 2] = ["Front camera", "Side camera"];

    /// Where the test microphones and speakers are plugged in and out.
    pub fn desk() -> &'static PretendDesk {
        static DESK: LazyLock<PretendDesk> = LazyLock::new(|| {
            let desk = PretendDesk::default();
            for (name, voice) in MICROPHONES.into_iter().zip(VOICES) {
                desk.plug_in(name, voice);
            }
            for name in SPEAKERS {
                desk.plug_in_speakers(name);
            }
            desk
        });
        &DESK
    }

    struct Shelf {
        connected: Vec<&'static str>,
        /// Who wants to know when a running camera is unplugged.
        running: Vec<(u64, &'static str, Ended)>,
        next: u64,
        denied: Vec<Device>,
    }

    static SHELF: Mutex<Shelf> = Mutex::new(Shelf {
        connected: Vec::new(),
        running: Vec::new(),
        next: 0,
        denied: Vec::new(),
    });
    static FILLED: AtomicBool = AtomicBool::new(false);
    static BUSY: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

    fn shelf() -> parking_lot::MutexGuard<'static, Shelf> {
        let mut shelf = SHELF.lock();
        if !FILLED.swap(true, Ordering::SeqCst) {
            shelf.connected = CAMERAS.to_vec();
        }
        shelf
    }

    pub fn plug_in_camera(name: &'static str) {
        shelf().connected.push(name);
    }

    pub fn unplug_camera(name: &str) {
        let mut shelf = shelf();
        shelf.connected.retain(|known| *known != name);
        let gone: Vec<_> = shelf
            .running
            .extract_if(.., |(_, n, _)| *n == name)
            .collect();
        drop(shelf);
        for (_, _, ended) in gone {
            ended(CaptureEnd::SourceGone);
        }
    }

    /// As if another program had it for itself.
    pub fn occupy_camera(name: &'static str, busy: bool) {
        let mut all = BUSY.lock();
        all.retain(|known| *known != name);
        if busy {
            all.push(name);
        }
    }

    /// What the person tells the system when it asks.
    pub fn allow(device: Device, allowed: bool) {
        let mut shelf = shelf();
        shelf.denied.retain(|denied| *denied != device);
        if !allowed {
            shelf.denied.push(device);
        }
    }

    pub(super) fn access(device: Device) -> Access {
        if shelf().denied.contains(&device) {
            Access::Denied
        } else {
            Access::Granted
        }
    }

    pub(super) fn cameras() -> Vec<CameraInfo> {
        let shelf = shelf();
        let info = |name: &&str| CameraInfo {
            id: format!("test:{name}"),
            name: (*name).into(),
        };
        shelf.connected.iter().map(info).collect()
    }

    struct Filming(u64, #[allow(dead_code)] SyntheticVideo);

    impl Drop for Filming {
        fn drop(&mut self) {
            shelf().running.retain(|(number, ..)| *number != self.0);
        }
    }

    pub(super) fn camera(
        camera: &CameraInfo,
        hue: u32,
        ended: Ended,
        show: impl Fn(VideoFrame) + Send + 'static,
    ) -> Result<CaptureGuard, CaptureError> {
        let name = CAMERAS.into_iter().find(|name| *name == camera.name);
        let name = name.ok_or(CaptureError::NotFound)?;
        if BUSY.lock().contains(&name) {
            return Err(CaptureError::System("busy".into()));
        }
        // The two look different.
        let hue = if name == CAMERAS[0] { hue } else { hue + 2 };
        let video = SyntheticVideo::start((1280, 720, 30), hue, move |_, frame| show(frame))
            .map_err(|error| CaptureError::System(error.kind().to_string()))?;
        let mut shelf = shelf();
        shelf.next += 1;
        let number = shelf.next;
        shelf.running.push((number, name, ended));
        drop(shelf);
        Ok(Box::new(Counted::new(Filming(number, video))))
    }

    static FULL: AtomicBool = AtomicBool::new(false);

    /// Draws the room as on a full screen, also where the system does not give one to a program
    /// that nobody has clicked.
    pub fn pretend_to_be_full(full: bool) {
        FULL.store(full, Ordering::SeqCst);
    }

    pub fn is_full() -> bool {
        FULL.load(Ordering::SeqCst)
    }

    /// 0: as it is, 1: seen, 2: not seen.
    static SIGHT: AtomicU8 = AtomicU8::new(0);

    /// Whether the window counts as seen, whatever else is on the screen. `None`: as it is.
    pub fn pretend_to_be_seen(seen: Option<bool>) {
        let sight = seen.map_or(0, |seen| if seen { 1 } else { 2 });
        SIGHT.store(sight, Ordering::SeqCst);
    }

    pub fn sight() -> Option<bool> {
        match SIGHT.load(Ordering::SeqCst) {
            0 => None,
            sight => Some(sight == 1),
        }
    }

    /// From now on the chooser takes this long to answer, like a person who looks around.
    pub fn choose_slowly(time: Duration) {
        CHOOSING_MS.store(time.as_millis() as u64, Ordering::SeqCst);
    }

    /// What becomes of the next choice, when it is not simply made.
    #[derive(Clone, Copy, PartialEq, Eq)]
    #[repr(u8)]
    pub enum Mishap {
        None,
        /// The person closes the chooser.
        Cancelled,
        /// What they chose is gone when it should be captured.
        Gone,
    }

    pub fn next_choice(mishap: Mishap) {
        NEXT.store(mishap as u8, Ordering::SeqCst);
    }

    fn happens(mishap: Mishap) -> bool {
        let (is, none) = (mishap as u8, Mishap::None as u8);
        let taken = NEXT.compare_exchange(is, none, Ordering::SeqCst, Ordering::SeqCst);
        taken.is_ok()
    }

    pub(super) async fn choosing() -> Result<(), CaptureError> {
        if happens(Mishap::Cancelled) {
            return Err(CaptureError::Cancelled);
        }
        let time = Duration::from_millis(CHOOSING_MS.load(Ordering::SeqCst));
        if !time.is_zero() {
            let (answer, answered) = oneshot::channel();
            std::thread::spawn(move || {
                std::thread::sleep(time);
                let _ = answer.send(());
            });
            let _ = answered.await;
        }
        Ok(())
    }

    /// Counts a device for as long as it runs.
    struct Counted<D>(#[allow(dead_code)] D);

    impl<D> Counted<D> {
        fn new(device: D) -> Self {
            RUNNING.fetch_add(1, Ordering::SeqCst);
            Self(device)
        }
    }

    impl<D> Drop for Counted<D> {
        fn drop(&mut self) {
            RUNNING.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// The sound of a test window, and of a whole test display.
    pub const FILM: f32 = 440.0;
    pub const EVERYTHING: f32 = 520.0;

    struct Film(SyntheticScreen, #[allow(dead_code)] Option<CaptureGuard>);

    impl Screen for Counted<Film> {
        fn reshape(&mut self, max_size: (u32, u32), fps: u32) -> Reshaping {
            self.0.0.reshape(max_size, fps)
        }
    }

    pub(super) fn film(
        format: (u32, u32, u32),
        kind: SourceKind,
        sound: Option<AudioFeed>,
        show: impl Fn(VideoFrame) + Send + Sync + 'static,
    ) -> Result<Box<dyn Screen>, CaptureError> {
        if happens(Mishap::Gone) {
            return Err(CaptureError::NotFound);
        }
        // Different colours, so that people can tell them apart too.
        let (hue, frequency) = match kind {
            SourceKind::Window => (0, FILM),
            SourceKind::Display => (3, EVERYTHING),
        };
        let picture = SyntheticScreen::start(format, hue, show)?;
        let sound = sound.map(|feed| tone(feed, frequency));
        Ok(Box::new(Counted::new(Film(picture, sound))))
    }

    struct Playing(Arc<AtomicBool>);

    impl Drop for Playing {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Relaxed);
        }
    }

    pub(super) fn tone(feed: AudioFeed, frequency: f32) -> CaptureGuard {
        let playing = Arc::new(AtomicBool::new(true));
        std::thread::spawn({
            let playing = playing.clone();
            move || {
                let tone = Tone::new(frequency);
                let mut samples = vec![0; 480 * feed.channels()];
                let started = Instant::now();
                for step in 1u64.. {
                    if !playing.load(Ordering::Relaxed) {
                        return;
                    }
                    tone.fill(&mut samples, feed.channels());
                    feed.push(&samples);
                    let due = Duration::from_millis(step * 10);
                    std::thread::sleep(due.saturating_sub(started.elapsed()));
                }
            }
        });
        Box::new(Counted::new(Playing(playing)))
    }
}
