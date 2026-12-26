//! The WebRTC engine: one per app.

use crate::feed::{AudioFeed, VideoFeed};
use crate::following::{Following, SoundSystem};
use libwebrtc::peer_connection_factory::PeerConnectionFactory;
use libwebrtc::peer_connection_factory::native::PeerConnectionFactoryExt;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioMode {
    /// The system's microphone and speakers.
    Devices,
    /// No devices: incoming sound only goes to listeners. For tests.
    Silent,
}

/// How long to wait before recovering. The values of `packages/webrtc`; tests shorten some.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// A connection may be interrupted this long before its addresses are negotiated again.
    pub disconnected: Duration,
    /// Watching: no offer came, ask for one.
    pub offer: Duration,
    /// Watching, or answering in a call: the connection does not come up, ask for a new one.
    pub connect: Duration,
    /// Offering in a call: the connection does not come up, build a new one.
    pub rebuild: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            disconnected: Duration::from_secs(4),
            offer: Duration::from_secs(3),
            connect: Duration::from_secs(10),
            rebuild: Duration::from_secs(15),
        }
    }
}

struct Inner {
    /// Watching and calling. Everything that is heard passes through this one, so that it
    /// reaches the speakers once and echo cancellation knows all of it.
    main: PeerConnectionFactory,
    /// Sending a shared screen. The engine hands the microphone to every sound track that a
    /// factory sends, so a share must never use the factory that has the microphone.
    share: PeerConnectionFactory,
    audio: AudioMode,
    timing: Timing,
    relay_only: bool,
    /// Shared by everything that has the sound devices open.
    following: Mutex<Weak<Following>>,
    has_microphone: AtomicBool,
}

/// Cheap to clone. Create sessions from within a Tokio runtime.
#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

impl Engine {
    pub fn new(audio: AudioMode, timing: Timing) -> Self {
        Self::build(audio, timing, false)
    }

    /// The same, but never connecting directly: what a strict network allows. For tests.
    #[must_use]
    pub fn relay_only(&self) -> Self {
        Self::build(self.inner.audio, self.inner.timing, true)
    }

    fn build(audio: AudioMode, timing: Timing, relay_only: bool) -> Self {
        Self {
            inner: Arc::new(Inner {
                main: PeerConnectionFactory::default(),
                share: PeerConnectionFactory::default(),
                audio,
                timing,
                relay_only,
                following: Mutex::default(),
                has_microphone: AtomicBool::new(true),
            }),
        }
    }

    pub(crate) fn main(&self) -> &PeerConnectionFactory {
        &self.inner.main
    }

    pub(crate) fn share(&self) -> &PeerConnectionFactory {
        &self.inner.share
    }

    pub(crate) fn is_relay_only(&self) -> bool {
        self.inner.relay_only
    }

    pub(crate) fn timing(&self) -> Timing {
        self.inner.timing
    }

    /// Where to put the camera's frames.
    pub fn camera_feed(&self) -> VideoFeed {
        VideoFeed::new(&self.inner.main, "camera", (1280, 720))
    }

    /// Where to put a shared screen's frames.
    pub fn share_feed(&self, size: (u32, u32)) -> VideoFeed {
        VideoFeed::new(&self.inner.share, "screen", size)
    }

    /// Where to put a shared screen's sound: stereo, untouched by voice processing.
    pub fn share_sound(&self) -> AudioFeed {
        AudioFeed::new(&self.inner.share, "screen-audio", 2)
    }

    /// A microphone that is not a device, for tests.
    pub fn voice_feed(&self) -> AudioFeed {
        AudioFeed::new(&self.inner.main, "microphone", 1)
    }

    /// Opens the speakers (and lets a call open the microphone) while the guard lives.
    pub(crate) fn open_audio(&self) -> AudioGuard {
        let main = &self.inner.main;
        let open = self.inner.audio == AudioMode::Devices && main.acquire_platform_adm();
        if open {
            main.set_adm_playout_enabled(true);
        } else if self.inner.audio == AudioMode::Devices {
            tracing::warn!("no sound device could be opened");
        }
        AudioGuard {
            following: open.then(|| self.follow_devices()),
            engine: self.clone(),
        }
    }

    fn follow_devices(&self) -> Arc<Following> {
        let mut running = self.inner.following.lock();
        running.upgrade().unwrap_or_else(|| {
            let following = Arc::new(Following::start(Arc::downgrade(&self.inner)));
            *running = Arc::downgrade(&following);
            following
        })
    }

    /// Opens the system's default speakers again, as after a change.
    pub fn reopen_speakers(&self) {
        Arc::downgrade(&self.inner).reopen_speakers();
    }

    /// Whether a microphone is connected. Known while the sound devices are open.
    pub fn has_microphone(&self) -> bool {
        self.inner.has_microphone.load(Ordering::Relaxed)
    }

    /// Whether the engine is recording from the microphone.
    pub fn is_recording(&self) -> bool {
        let main = &self.inner.main;
        main.is_platform_adm_active() && main.recording_is_initialized()
    }

    /// The system's microphones and speakers, by name. Empty while no sound device is open.
    pub fn audio_devices(&self) -> (Vec<String>, Vec<String>) {
        let main = &self.inner.main;
        let _open = self.open_audio();
        (microphones(main), speakers(main))
    }
}

fn microphones(main: &PeerConnectionFactory) -> Vec<String> {
    (0..u16::try_from(main.recording_devices()).unwrap_or(0))
        .map(|index| main.recording_device_name(index))
        .collect()
}

fn speakers(main: &PeerConnectionFactory) -> Vec<String> {
    (0..u16::try_from(main.playout_devices()).unwrap_or(0))
        .map(|index| main.playout_device_name(index))
        .collect()
}

/// Asks Windows for its default device. On macOS the first name in the list is the default's.
const DEFAULT: u16 = u16::MAX;

impl SoundSystem for Weak<Inner> {
    fn connected(&self) -> Vec<String> {
        let Some(inner) = self.upgrade() else {
            return Vec::new();
        };
        let (main, mut names) = (&inner.main, microphones(&inner.main));
        inner
            .has_microphone
            .store(!names.is_empty(), Ordering::Relaxed);
        // Between the two lists, so that something that moves from one to the other is noticed.
        names.push(String::new());
        names.extend(speakers(main));
        if cfg!(target_os = "windows") {
            names.push(main.recording_device_name(DEFAULT));
            names.push(main.playout_device_name(DEFAULT));
        }
        names
    }

    fn is_recording(&self) -> bool {
        self.upgrade()
            .is_some_and(|inner| inner.main.recording_is_initialized())
    }

    fn may_record(&self) -> bool {
        self.upgrade()
            .is_some_and(|inner| inner.main.adm_recording_enabled())
    }

    fn reopen_speakers(&self) {
        if let Some(inner) = self.upgrade() {
            // Off and on: the engine looks for the default device when it opens one.
            inner.main.set_adm_playout_enabled(false);
            inner.main.set_adm_playout_enabled(true);
        }
    }

    fn reopen_microphone(&self) {
        if let Some(inner) = self.upgrade() {
            inner.main.stop_recording();
            inner.main.init_recording();
            inner.main.start_recording();
        }
    }
}

/// Keeps the system's sound devices available. They are released with the last one.
pub(crate) struct AudioGuard {
    engine: Engine,
    /// There while the devices are open.
    following: Option<Arc<Following>>,
}

impl AudioGuard {
    /// Without this the engine would open the microphone by itself, and the system would ask
    /// for permission, as soon as a call starts.
    pub fn allow_recording(&self, allow: bool) {
        if self.following.is_some() {
            self.engine.main().set_adm_recording_enabled(allow);
        }
    }
}

impl Drop for AudioGuard {
    fn drop(&mut self) {
        if self.following.take().is_some() {
            self.engine.main().release_platform_adm();
        }
    }
}
