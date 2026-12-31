//! Microphones and speakers that are not real. They can be plugged in and out, and refuse to
//! work, so that tests and the walkthrough can go through what happens then. Each microphone
//! hears its own tone. The speakers are silent.

use crate::feed::AudioFeed;
use crate::meter::StreamStats;
use crate::sound::{Connected, MicrophoneInfo, SoundSystem, SpeakerInfo};
use crate::voice::{Voice, loudness};
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use vibe_capture::synthetic::Tone;

#[derive(Default)]
struct Things {
    /// The first one is what the system prefers. With the frequency of their tones.
    microphones: Vec<(String, f32)>,
    /// Again the system's choice first.
    speakers: Vec<String>,
    refusing: Vec<String>,
    /// How many engines record.
    recording: usize,
}

/// What is plugged in. Clones are the same desk.
#[derive(Clone, Default)]
pub struct PretendDesk(Arc<Mutex<Things>>);

impl PretendDesk {
    /// Plugs a microphone in. The first one is the system's choice.
    pub fn plug_in(&self, name: &str, frequency: f32) {
        let mut things = self.0.lock();
        things.microphones.push((name.to_owned(), frequency));
    }

    pub fn unplug(&self, name: &str) {
        self.0.lock().microphones.retain(|(known, _)| known != name);
    }

    /// The same for speakers.
    pub fn plug_in_speakers(&self, name: &str) {
        self.0.lock().speakers.push(name.to_owned());
    }

    pub fn unplug_speakers(&self, name: &str) {
        self.0.lock().speakers.retain(|known| known != name);
    }

    /// As if another program had it for itself.
    pub fn refuse(&self, name: &str) {
        self.0.lock().refusing.push(name.to_owned());
    }

    /// That program is closed.
    pub fn allow(&self, name: &str) {
        self.0.lock().refusing.retain(|known| known != name);
    }

    pub fn recording(&self) -> usize {
        self.0.lock().recording
    }

    fn frequency(&self, id: &str) -> Option<f32> {
        let things = self.0.lock();
        let known = things.microphones.iter().find(|(name, _)| name == id);
        known.map(|(_, frequency)| *frequency)
    }
}

/// A network that loses voices, without losing anything: only what is measured is changed. So
/// that tests can go through what the app does about it.
#[derive(Default)]
pub struct Weather(Mutex<Option<f64>>);

impl Weather {
    /// From now on this part of everything that is said, in percent, seems not to arrive.
    pub fn set_loss(&self, percent: Option<f64>) {
        *self.0.lock() = percent;
    }

    pub(crate) fn over(&self, mut sent: StreamStats) -> StreamStats {
        if let (Some(audio), Some(percent)) = (&mut sent.audio, *self.0.lock()) {
            audio.lost_percent = Some(percent);
        }
        sent
    }
}

/// One recording of a tone. Ends with it, or when its microphone is gone.
struct Playing {
    desk: PretendDesk,
    id: String,
    goes_on: Arc<AtomicBool>,
}

impl Drop for Playing {
    fn drop(&mut self) {
        self.goes_on.store(false, Ordering::Relaxed);
        self.desk.0.lock().recording -= 1;
    }
}

pub(crate) struct Pretended {
    desk: PretendDesk,
    feed: AudioFeed,
    voice: Arc<Voice>,
    playing: Mutex<Option<Playing>>,
}

impl Pretended {
    pub fn new(desk: PretendDesk, feed: AudioFeed, voice: Arc<Voice>) -> Self {
        Self {
            desk,
            feed,
            voice,
            playing: Mutex::default(),
        }
    }

    fn play(&self, id: &str, frequency: f32) -> Playing {
        self.desk.0.lock().recording += 1;
        let goes_on = Arc::new(AtomicBool::new(true));
        let playing = Playing {
            desk: self.desk.clone(),
            id: id.to_owned(),
            goes_on: goes_on.clone(),
        };
        let (desk, id) = (self.desk.clone(), id.to_owned());
        let (feed, voice) = (self.feed.clone(), self.voice.clone());
        std::thread::spawn(move || {
            let tone = Tone::new(frequency);
            let mut samples = [0; 480];
            let started = Instant::now();
            for step in 1u64.. {
                if !goes_on.load(Ordering::Relaxed) || desk.frequency(&id).is_none() {
                    return;
                }
                tone.fill(&mut samples, 1);
                feed.push(&samples);
                voice.hear(loudness(samples.iter().map(|&s| f32::from(s))));
                let due = Duration::from_millis(step * 10);
                std::thread::sleep(due.saturating_sub(started.elapsed()));
            }
        });
        playing
    }
}

impl SoundSystem for Pretended {
    fn open(&self) -> bool {
        true
    }

    fn close(&self) {}

    fn connected(&self) -> Connected {
        let things = self.desk.0.lock();
        let microphones: Vec<_> = things
            .microphones
            .iter()
            .map(|(name, _)| MicrophoneInfo {
                id: name.clone(),
                name: name.clone(),
            })
            .collect();
        Connected {
            default: microphones.first().map(|m| m.id.clone()),
            microphones,
            speakers: things
                .speakers
                .iter()
                .map(|name| SpeakerInfo {
                    id: name.clone(),
                    name: name.clone(),
                })
                .collect(),
            default_speaker: things.speakers.first().cloned(),
        }
    }

    fn record(&self, microphone: Option<&MicrophoneInfo>) {
        *self.playing.lock() = None;
        if let Some(microphone) = microphone
            && !self.desk.0.lock().refusing.contains(&microphone.id)
            && let Some(frequency) = self.desk.frequency(&microphone.id)
        {
            let playing = self.play(&microphone.id, frequency);
            *self.playing.lock() = Some(playing);
        }
    }

    fn is_recording(&self) -> bool {
        let playing = self.playing.lock();
        let playing = playing.as_ref();
        playing.is_some_and(|playing| self.desk.frequency(&playing.id).is_some())
    }

    fn play(&self, speaker: Option<&SpeakerInfo>) -> bool {
        let things = self.desk.0.lock();
        speaker.is_none_or(|speaker| !things.refusing.contains(&speaker.id))
    }

    fn is_playing(&self) -> bool {
        true
    }
}
