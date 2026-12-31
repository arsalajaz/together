//! The WebRTC engine: one per app.

use crate::codecs;
use crate::feed::{AudioFeed, VideoFeed};
use crate::network::Balance;
#[cfg(feature = "synthetic")]
use crate::pretend::{PretendDesk, Pretended, Weather};
use crate::sound::{
    Connected, MicrophoneInfo, Nothing, RecordingGuard, Sound, SoundGuard, SoundSystem, SpeakerInfo,
};
use crate::voice::{Filter, NoiseReduction, Voice};
use libwebrtc::audio_track::RtcAudioTrack;
use libwebrtc::peer_connection_factory::PeerConnectionFactory;
use libwebrtc::peer_connection_factory::native::PeerConnectionFactoryExt;
use livekit::rtc_engine::lk_runtime::LkRuntime;
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::Duration;
#[cfg(target_os = "windows")]
use vibe_capture::Speaker;
use vibe_protocol::quality::Codec;

#[derive(Clone)]
pub enum AudioMode {
    /// The system's microphone and speakers.
    Devices,
    /// No devices: incoming sound only goes to listeners. For tests.
    Silent,
    /// The same, with microphones that are not real. For tests.
    #[cfg(feature = "synthetic")]
    Pretend(PretendDesk),
}

/// How often to look whether a sound device came or went.
const LOOKING: Duration = Duration::from_secs(2);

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
    /// `main` again, as the call server's client wants to have it.
    calls: Arc<LkRuntime>,
    audio: AudioMode,
    timing: Timing,
    relay_only: bool,
    sound: Arc<Sound>,
    voice: Arc<Voice>,
    /// What stands for the microphone when it is not a real one.
    pretended: Option<AudioFeed>,
    balance: Balance,
    #[cfg(feature = "synthetic")]
    weather: Weather,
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
        Self::build(self.inner.audio.clone(), self.inner.timing, true)
    }

    fn build(audio: AudioMode, timing: Timing, relay_only: bool) -> Self {
        let voice = Arc::<Voice>::default();
        let filter = Box::new(Filter::new(voice.clone()));
        let main = PeerConnectionFactory::with_voice_filter(filter);
        let (sound, pretended) = match &audio {
            AudioMode::Devices => {
                let system = System {
                    main: main.clone(),
                    voice: voice.clone(),
                    recorded: Mutex::default(),
                    #[cfg(target_os = "windows")]
                    speaker: Mutex::default(),
                };
                (Sound::new(system, LOOKING), None)
            }
            AudioMode::Silent => (Sound::new(Nothing, LOOKING), None),
            #[cfg(feature = "synthetic")]
            AudioMode::Pretend(desk) => {
                let feed = AudioFeed::new(&main, "microphone", 1);
                let system = Pretended::new(desk.clone(), feed.clone(), voice.clone());
                (Sound::new(system, LOOKING / 10), Some(feed))
            }
        };
        Self {
            inner: Arc::new(Inner {
                calls: LkRuntime::with_factory(main.clone()),
                main,
                share: PeerConnectionFactory::default(),
                audio,
                timing,
                relay_only,
                sound,
                voice,
                pretended,
                balance: Balance::default(),
                #[cfg(feature = "synthetic")]
                weather: Weather::default(),
            }),
        }
    }

    pub(crate) fn main(&self) -> &PeerConnectionFactory {
        &self.inner.main
    }

    pub(crate) fn share(&self) -> &PeerConnectionFactory {
        &self.inner.share
    }

    pub(crate) fn calls(&self) -> Arc<LkRuntime> {
        self.inner.calls.clone()
    }

    /// Between this person's call and share.
    pub(crate) fn balance(&self) -> &Balance {
        &self.inner.balance
    }

    /// What the network seems to do to the voices of calls.
    #[cfg(feature = "synthetic")]
    pub fn weather(&self) -> &Weather {
        &self.inner.weather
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

    /// The video codecs that a share can be sent with here.
    pub fn codecs(&self) -> Vec<Codec> {
        codecs::supported(&self.inner.share)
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

    /// Opens the speakers while the guard lives.
    pub(crate) fn open_audio(&self) -> SoundGuard {
        self.inner.sound.open()
    }

    /// Looks for microphones, for as long as the result exists, without opening one.
    pub fn look_for_microphones(&self) -> Looking {
        Looking {
            _open: self.open_audio(),
        }
    }

    /// The system's microphones. Known while the sound devices are open: in a call, while
    /// something is watched, or while somebody [looks](Self::look_for_microphones).
    pub fn microphones(&self) -> Vec<MicrophoneInfo> {
        self.inner.sound.microphones()
    }

    /// The one that the system prefers.
    pub fn default_microphone(&self) -> Option<MicrophoneInfo> {
        self.inner.sound.default_microphone()
    }

    /// The one that somebody records from now.
    pub fn microphone_in_use(&self) -> Option<MicrophoneInfo> {
        self.inner.sound.in_use()
    }

    /// From now on this one is used, whenever it is there; `None` leaves it to the system.
    /// Does not open anything by itself. In a call it takes a moment.
    pub fn choose_microphone(&self, id: Option<String>) {
        self.inner.sound.choose(id);
    }

    /// Opens the microphone. The person must have allowed it. Takes a moment.
    pub fn record(&self) -> Recording {
        Recording {
            _guard: self.inner.sound.record(),
            engine: self.clone(),
        }
    }

    /// Whether the engine is recording from a microphone.
    pub fn is_recording(&self) -> bool {
        self.inner.sound.is_recording()
    }

    /// How loud the microphone was since the last call, from 0 to 1. Speech is around a tenth.
    pub fn microphone_level(&self) -> f32 {
        self.inner.voice.level()
    }

    /// Filters out what is not a voice. Calls follow within a moment.
    pub fn reduce_noise(&self, on: bool) {
        self.inner.voice.reduce_noise(on);
    }

    pub fn noise_reduction(&self) -> NoiseReduction {
        self.inner.voice.noise_reduction()
    }

    /// The microphone, with echo cancellation and automatic volume. WebRTC's own noise filter
    /// is only for when there is no better one.
    pub(crate) fn microphone_track(
        &self,
        label: &str,
        noise_reduction: NoiseReduction,
    ) -> RtcAudioTrack {
        match &self.inner.pretended {
            Some(feed) => feed.another_track(&self.inner.main, label),
            None => {
                let own = noise_reduction != NoiseReduction::On;
                self.inner.main.create_device_audio_track(label, own)
            }
        }
    }

    /// What the system can play through. Known while the sound devices are open, like the
    /// [microphones](Self::microphones).
    pub fn speakers(&self) -> Vec<SpeakerInfo> {
        self.inner.sound.speakers()
    }

    /// Those that other programs play through.
    pub fn default_speaker(&self) -> Option<SpeakerInfo> {
        self.inner.sound.default_speaker()
    }

    /// Where voices and films are heard. `None` while the sound devices are closed, and when
    /// neither the chosen speakers nor the system's work.
    pub fn speaker_in_use(&self) -> Option<SpeakerInfo> {
        self.inner.sound.speaker_in_use()
    }

    /// From now on these are used, whenever they are there; `None` leaves it to the system. Does
    /// not open anything by itself. While something is heard it takes a moment.
    pub fn choose_speaker(&self, id: Option<String>) {
        self.inner.sound.choose_speaker(id);
    }

    /// Opens the speakers again, as after a change.
    pub fn reopen_speakers(&self) {
        self.inner.sound.reopen_speakers();
    }

    /// Ten milliseconds from a microphone that does not exist, one channel. They take the way
    /// that those of a real one take. For tests.
    pub fn pretend_to_record(&self, samples: &[i16]) {
        self.inner.main.deliver_recording(samples);
    }

    /// Speakers that do not exist. They take the sound as those do that WebRTC cannot open: see
    /// [`pulled`]. `None`: they are closed. For tests.
    pub fn pretend_to_play(
        &self,
        on: bool,
    ) -> Option<impl FnMut(&mut [i16]) -> bool + Send + 'static> {
        self.inner.main.set_playout_pulled(on);
        on.then(|| pulled(&self.inner.main))
    }
}

/// Keeps the list of microphones up to date. See [`Engine::look_for_microphones`].
pub struct Looking {
    _open: SoundGuard,
}

/// The microphone, open for as long as this exists.
pub struct Recording {
    _guard: RecordingGuard,
    engine: Engine,
}

impl Recording {
    /// The one that is used at the moment. `None`: there is none, or it could not be opened.
    pub fn microphone(&self) -> Option<MicrophoneInfo> {
        self.engine.microphone_in_use()
    }
}

/// The system's sound devices, through WebRTC.
struct System {
    main: PeerConnectionFactory,
    voice: Arc<Voice>,
    /// What was recorded from last.
    recorded: Mutex<Option<MicrophoneInfo>>,
    /// Those that WebRTC could not open, while they are used.
    #[cfg(target_os = "windows")]
    speaker: Mutex<Option<Speaker>>,
}

/// Everything that is heard, ten milliseconds at a time, for speakers that ask for it when they
/// need it. WebRTC mixes it and takes it out of the microphone, as if it played it by itself.
fn pulled(main: &PeerConnectionFactory) -> impl FnMut(&mut [i16]) -> bool + Send + 'static {
    let main = main.clone();
    move |samples| main.pull_playout(samples)
}

/// Asks Windows for its default device.
const DEFAULT: u16 = u16::MAX;

/// A device with its place in WebRTC's list.
struct Listed {
    index: u16,
    id: String,
    name: String,
}

impl System {
    /// Every microphone, and the `id` of the default one.
    fn microphones(&self) -> (Vec<Listed>, Option<String>) {
        let main = &self.main;
        let (name, id) = (
            |index| main.recording_device_name(index),
            |index| main.recording_device_guid(index),
        );
        let (found, default) = list(main.recording_devices(), name, id);
        if cfg!(target_os = "windows") {
            return (found, Some(id(DEFAULT)).filter(|id| !id.is_empty()));
        }
        (found, default)
    }

    /// The same for speakers. By itself WebRTC takes the ones that Windows keeps for calls. They can
    /// be others than those that everything else comes out of, and then Vibe seems to be silent.
    fn speakers(&self) -> (Vec<Listed>, Option<String>) {
        let main = &self.main;
        let (name, id) = (
            |index| main.playout_device_name(index),
            |index| main.playout_device_guid(index),
        );
        let (found, default) = list(main.playout_devices(), name, id);
        #[cfg(target_os = "windows")]
        let default = default.or_else(vibe_capture::default_speakers);
        (found, default)
    }

    /// WebRTC only opens speakers that are set to one or two channels and to a rate that it knows.
    /// These can be set to anything, such as surround sound.
    #[cfg(target_os = "windows")]
    fn play_without_webrtc(&self, speaker: &SpeakerInfo) -> bool {
        self.main.set_playout_pulled(true);
        match Speaker::open(&speaker.id, pulled(&self.main)) {
            Ok(open) => {
                *self.speaker.lock() = Some(open);
                true
            }
            Err(error) => {
                tracing::warn!(%error, "nor without WebRTC");
                self.main.set_playout_pulled(false);
                false
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    fn play_without_webrtc(&self, _speaker: &SpeakerInfo) -> bool {
        false
    }

    /// Before anything else plays: the sound is for one of them only.
    fn stop_playing_without_webrtc(&self) {
        #[cfg(target_os = "windows")]
        if self.speaker.lock().take().is_some() {
            self.main.set_playout_pulled(false);
        }
    }

    /// WebRTC makes 48 kHz of everything on macOS. Elsewhere it shows the rate by itself.
    fn rate(&self, _index: u16) -> u32 {
        #[cfg(target_os = "macos")]
        if let Ok(device) = self.main.recording_device_guid(_index).parse()
            && let Some(rate) = vibe_capture::recording_rate(device)
        {
            return rate;
        }
        48_000
    }
}

/// WebRTC's list of devices. On macOS also the `id` of the default one.
fn list(
    count: i16,
    name: impl Fn(u16) -> String,
    id: impl Fn(u16) -> String,
) -> (Vec<Listed>, Option<String>) {
    let count = u16::try_from(count).unwrap_or(0);
    if cfg!(target_os = "windows") {
        let listed = |index| Listed {
            index,
            id: id(index),
            name: name(index),
        };
        return ((0..count).map(listed).collect(), None);
    }
    // On macOS the first entry stands for the default device, which comes again by itself.
    // The numbers of the devices change whenever they are plugged in, but not the names.
    let mut found: Vec<Listed> = Vec::new();
    for index in 1..count {
        let name = name(index);
        let same = found.iter().filter(|other| other.name == name).count();
        let id = match same {
            0 => name.clone(),
            same => format!("{name} ({})", same + 1),
        };
        found.push(Listed { index, id, name });
    }
    let default = (count > 0).then(|| default_name(&name(0)).to_owned());
    (found, default)
}

/// "default (Some device)" is how WebRTC names it on macOS.
fn default_name(entry: &str) -> &str {
    let inner = entry.strip_prefix("default (");
    let inner = inner.and_then(|name| name.strip_suffix(')'));
    inner.unwrap_or(entry)
}

impl SoundSystem for System {
    fn open(&self) -> bool {
        // Until it is known which speakers are right.
        self.main.set_adm_playout_enabled(false);
        let open = self.main.acquire_platform_adm();
        if open {
            // Otherwise it would open the microphone by itself, and the system would ask for
            // permission, as soon as a call starts.
            self.main.set_adm_recording_enabled(false);
        } else {
            tracing::warn!("no sound device could be opened");
        }
        open
    }

    fn close(&self) {
        self.stop_playing_without_webrtc();
        self.main.release_platform_adm();
    }

    fn connected(&self) -> Connected {
        let (microphones, default) = self.microphones();
        let (speakers, default_speaker) = self.speakers();
        let microphone = |Listed { id, name, .. }| MicrophoneInfo { id, name };
        let speaker = |Listed { id, name, .. }| SpeakerInfo { id, name };
        Connected {
            microphones: microphones.into_iter().map(microphone).collect(),
            default,
            speakers: speakers.into_iter().map(speaker).collect(),
            default_speaker,
        }
    }

    fn record(&self, microphone: Option<&MicrophoneInfo>) {
        let main = &self.main;
        main.stop_recording();
        let (known, _) = self.microphones();
        let place = microphone.and_then(|m| known.iter().find(|known| known.id == m.id));
        main.set_adm_recording_enabled(place.is_some());
        if let Some(Listed { index, .. }) = place {
            self.voice.records_at(self.rate(*index));
            main.set_recording_device(*index);
            main.init_recording();
            main.start_recording();
        }
        *self.recorded.lock() = microphone.cloned();
    }

    fn is_recording(&self) -> bool {
        self.main.adm_recording_enabled() && self.main.recording_is_initialized()
    }

    fn play(&self, speaker: Option<&SpeakerInfo>) -> bool {
        self.stop_playing_without_webrtc();
        let Some(speaker) = speaker else {
            // Something else goes on taking the sound, so that nothing old is heard later.
            self.main.set_adm_playout_enabled(false);
            return true;
        };
        // On macOS WebRTC drives a headset that is both with one clock, and decides that when it
        // opens the second of the two. If the speakers changed alone, a microphone that is open
        // would fall silent, or they would.
        let recorded = self.recorded.lock().clone();
        let recorded = recorded.filter(|_| cfg!(target_os = "macos"));
        if recorded.is_some() {
            self.record(None);
        }
        let (known, _) = self.speakers();
        let place = known.iter().find(|known| known.id == speaker.id);
        let works = place.is_some_and(|place| {
            self.main.play_through(place.index) || self.play_without_webrtc(speaker)
        });
        if recorded.is_some() {
            self.record(recorded.as_ref());
        }
        works
    }

    fn is_playing(&self) -> bool {
        #[cfg(target_os = "windows")]
        if let Some(speaker) = &*self.speaker.lock() {
            return speaker.is_playing();
        }
        // WebRTC does not say when its own stop.
        true
    }
}

#[cfg(test)]
mod tests {
    use super::default_name;

    #[test]
    fn the_default_microphone_is_recognised_by_its_name() {
        assert_eq!(default_name("default (Headset (2nd))"), "Headset (2nd)");
        assert_eq!(default_name("Headset"), "Headset");
    }
}
