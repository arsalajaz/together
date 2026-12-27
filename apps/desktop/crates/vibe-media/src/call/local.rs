//! This person's microphone and camera.

use super::sitter::Sitter;
use super::{CallView, Camera, Joining, Microphone};
use crate::engine::{Engine, Recording};
use crate::feed::{AudioFeed, CaptureGuard, VideoFeed};
use crate::sound::{MicrophoneInfo, SoundGuard};
use crate::voice::NoiseReduction;
use libwebrtc::audio_track::RtcAudioTrack;
use libwebrtc::video_track::RtcVideoTrack;
use serde_json::Value;
use std::sync::Arc;
use vibe_protocol::room::CallMedia;

/// Where the microphone's sound comes from. Released with it.
enum Source {
    /// The track was made for this kind of noise reduction.
    Device(Recording, NoiseReduction),
    Feed(AudioFeed, #[allow(dead_code)] CaptureGuard),
}

/// This person's microphone and camera.
pub(super) struct Local {
    _speakers: SoundGuard,
    engine: Engine,
    /// Sent while there is no microphone or no camera: a muted track, and one without frames.
    /// The bindings crash when a sender is left without a track.
    silence: RtcAudioTrack,
    darkness: RtcVideoTrack,
    microphone: Option<(RtcAudioTrack, Source)>,
    pub microphone_on: bool,
    camera: Option<Camera>,
    /// Knows the camera, for photos.
    pub sitter: Arc<Sitter>,
    /// Go up with each new microphone and camera.
    versions: (u64, u64),
}

impl Local {
    pub fn new(engine: &Engine, joining: Joining) -> Self {
        let silence = engine.voice_feed().track();
        silence.set_enabled(false);
        let mut local = Self {
            _speakers: engine.open_audio(),
            engine: engine.clone(),
            silence,
            darkness: engine.camera_feed().track(),
            microphone: None,
            microphone_on: joining.microphone_on,
            camera: None,
            sitter: Arc::default(),
            versions: (0, 0),
        };
        local.sitter.allow(joining.photos);
        local.set_microphone(joining.microphone);
        local.set_camera(joining.camera);
        local
    }

    pub fn set_microphone(&mut self, microphone: Option<Microphone>) {
        self.microphone = microphone.map(|microphone| match microphone {
            Microphone::Device(recording) => {
                let noise = self.engine.noise_reduction();
                let track = self.engine.microphone_track("microphone", noise);
                (track, Source::Device(recording, noise))
            }
            Microphone::Feed(feed, capture) => (feed.track(), Source::Feed(feed, capture)),
        });
        self.versions.0 += 1;
        self.apply_mute();
    }

    /// WebRTC's own noise filter is chosen when a track is made. Returns whether there is a new
    /// one. A microphone that is muted stays so.
    pub fn follow_noise_reduction(&mut self) -> bool {
        let wanted = self.engine.noise_reduction();
        let Some((track, Source::Device(_, made_for))) = &mut self.microphone else {
            return false;
        };
        if *made_for == wanted {
            return false;
        }
        *made_for = wanted;
        *track = self.engine.microphone_track("microphone", wanted);
        self.versions.0 += 1;
        self.apply_mute();
        true
    }

    /// Mutes or unmutes at once.
    pub fn turn_microphone(&mut self, on: bool) {
        self.microphone_on = on;
        self.apply_mute();
    }

    /// The old one is given back. It must live until nobody uses its track any more.
    pub fn set_camera(&mut self, camera: Option<Camera>) -> Option<Camera> {
        self.versions.1 += 1;
        self.sitter
            .sit_for(camera.as_ref().map(|camera| camera.feed.clone()));
        std::mem::replace(&mut self.camera, camera)
    }

    fn apply_mute(&self) {
        if let Some((track, _)) = &self.microphone {
            track.set_enabled(self.microphone_on);
        }
    }

    /// Whether there is one to speak into. The system's can be unplugged at any time.
    pub fn has_microphone(&self) -> bool {
        match &self.microphone {
            Some((_, Source::Device(..))) => self.device().is_some(),
            other => other.is_some(),
        }
    }

    pub fn device(&self) -> Option<MicrophoneInfo> {
        match &self.microphone {
            Some((_, Source::Device(recording, _))) => recording.microphone(),
            _ => None,
        }
    }

    /// What is on, before anybody else is known.
    pub fn view(&self) -> CallView {
        CallView {
            has_microphone: self.has_microphone(),
            microphone: self.device(),
            microphone_on: self.microphone_on && self.has_microphone(),
            camera_on: self.camera.is_some(),
            ..Default::default()
        }
    }

    /// Which microphone it is: another number for each one.
    pub fn microphone_version(&self) -> Option<u64> {
        self.microphone.is_some().then_some(self.versions.0)
    }

    pub fn camera_version(&self) -> Option<u64> {
        self.camera.is_some().then_some(self.versions.1)
    }

    /// The same sound as a track of its own, which can be switched off for itself.
    pub fn another_sound(&self, label: &str) -> Option<RtcAudioTrack> {
        let (_, source) = self.microphone.as_ref()?;
        Some(match source {
            Source::Device(_, noise) => self.engine.microphone_track(label, *noise),
            Source::Feed(feed, _) => feed.another_track(self.engine.main(), label),
        })
    }

    pub fn feed(&self) -> Option<&VideoFeed> {
        self.camera.as_ref().map(|camera| &camera.feed)
    }

    pub fn sound(&self) -> RtcAudioTrack {
        let microphone = self.microphone.as_ref();
        microphone.map_or_else(|| self.silence.clone(), |(track, _)| track.clone())
    }

    pub fn picture(&self) -> RtcVideoTrack {
        let camera = self.camera.as_ref();
        camera.map_or_else(|| self.darkness.clone(), |camera| camera.feed.track())
    }

    pub fn flags(&self) -> Value {
        let media = CallMedia {
            audio: self.has_microphone() && self.microphone_on,
            video: self.camera.is_some(),
        };
        serde_json::to_value(media).unwrap_or_default()
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        self.sitter.sit_for(None); // A photo may be under way.
    }
}
