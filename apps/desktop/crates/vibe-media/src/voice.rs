//! What the microphone picked up, on its way to the others: how loud it is, and without the
//! noise around the person.
//!
//! WebRTC removes the echo and evens out the volume first. Its own noise filter is off while
//! this one runs: one after the other they would eat parts of the voice.

use libwebrtc::peer_connection_factory::native::VoiceFilter;
use nnnoiseless::DenoiseState;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// Whether typing, fans and other sounds around the person are filtered out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoiseReduction {
    /// Only WebRTC's own filter, for steady noise.
    Off,
    On,
    /// Wanted, but this computer is too slow or too busy. The same as `Off`.
    TooSlow,
    /// Wanted, but this microphone leaves out the high sounds, as wireless headsets do. RNNoise
    /// has never heard a voice like that, and takes the noise for one. The same as `Off`.
    Narrow,
}

/// Shared by the interface and the thread of the sound device.
#[derive(Default)]
pub(crate) struct Voice {
    reduce: AtomicBool,
    too_slow: AtomicBool,
    /// The microphone that is used has a low rate; so does what arrives here.
    narrow_microphone: AtomicBool,
    narrow: AtomicBool,
    /// The loudest since somebody asked, as the bits of an `f32`. Those of positive numbers are
    /// in the same order as the numbers.
    level: AtomicU32,
}

impl Voice {
    pub fn reduce_noise(&self, on: bool) {
        self.too_slow.store(false, Ordering::Relaxed);
        self.reduce.store(on, Ordering::Relaxed);
    }

    pub fn noise_reduction(&self) -> NoiseReduction {
        if !self.reduce.load(Ordering::Relaxed) {
            NoiseReduction::Off
        } else if self.too_slow.load(Ordering::Relaxed) {
            NoiseReduction::TooSlow
        } else if self.narrow_microphone.load(Ordering::Relaxed)
            || self.narrow.load(Ordering::Relaxed)
        {
            NoiseReduction::Narrow
        } else {
            NoiseReduction::On
        }
    }

    /// The rate at which the microphone really records. The system may double what it gives.
    pub fn records_at(&self, rate: u32) {
        self.narrow_microphone
            .store(rate < 44_100, Ordering::Relaxed);
    }

    pub fn hear(&self, level: f32) {
        self.level.fetch_max(level.to_bits(), Ordering::Relaxed);
    }

    /// The root mean square of the loudest hundredth of a second since the last call, up to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.swap(0, Ordering::Relaxed))
    }
}

/// `nnnoiseless` 0.5 takes the spectrum twice as large as RNNoise, whose training it uses, and
/// leaves much more noise in the pauses. At half the volume the two do exactly the same.
const SCALE: f32 = 0.5;

/// Of samples in the range of an `i16`.
pub(crate) fn loudness(samples: impl ExactSizeIterator<Item = f32>) -> f32 {
    let count = samples.len().max(1) as f32;
    (samples.map(|sample| sample * sample).sum::<f32>() / count).sqrt() / 32_768.0
}

/// Notices when the filter cannot keep up. A single late step says nothing: the system may
/// have had something more important to do.
#[derive(Default)]
struct Cost {
    steps: u32,
    spent: Duration,
}

impl Cost {
    /// A step is a hundredth of a second of sound.
    const STEPS: u32 = 200;
    const MOST: Duration = Duration::from_millis(5);

    fn is_too_much(&mut self, step: Duration) -> bool {
        self.steps += 1;
        self.spent += step;
        if self.steps < Self::STEPS {
            return false;
        }
        let average = self.spent / self.steps;
        *self = Self::default();
        average > Self::MOST
    }
}

pub(crate) struct Filter {
    voice: Arc<Voice>,
    /// There while it is used. It remembers what the room sounds like.
    state: Option<Box<DenoiseState<'static>>>,
    cost: Cost,
}

impl Filter {
    pub fn new(voice: Arc<Voice>) -> Self {
        Self {
            voice,
            state: None,
            cost: Cost::default(),
        }
    }
}

impl VoiceFilter for Filter {
    fn process(&mut self, samples: &mut [f32]) -> bool {
        let narrow = samples.len() != DenoiseState::FRAME_SIZE;
        self.voice.narrow.store(narrow, Ordering::Relaxed);
        let reduce = self.voice.noise_reduction() == NoiseReduction::On;
        if reduce {
            let started = Instant::now();
            let mut clean = [0.0; DenoiseState::FRAME_SIZE];
            let state = self.state.get_or_insert_with(DenoiseState::new);
            samples.iter_mut().for_each(|sample| *sample *= SCALE);
            state.process_frame(&mut clean, samples);
            for (sample, clean) in samples.iter_mut().zip(clean) {
                *sample = clean / SCALE;
            }
            if self.cost.is_too_much(started.elapsed()) {
                tracing::warn!("noise reduction takes too long here");
                self.voice.too_slow.store(true, Ordering::Relaxed);
            }
        } else {
            self.state = None;
            self.cost = Cost::default();
        }
        self.voice.hear(loudness(samples.iter().copied()));
        reduce
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Noise that is the same in every run.
    struct Fan(u64);

    impl Fan {
        fn blow(&mut self, samples: &mut [f32]) {
            for sample in samples {
                self.0 ^= self.0 << 13;
                self.0 ^= self.0 >> 7;
                self.0 ^= self.0 << 17;
                *sample = (self.0 >> 40) as f32 / 8_388_608.0 * 2_000.0 - 2_000.0;
            }
        }
    }

    #[test]
    fn noise_is_filtered_out_and_the_meter_shows_what_is_left() {
        let voice = Arc::new(Voice::default());
        let mut filter = Filter::new(voice.clone());
        let (mut fan, mut samples) = (Fan(1), [0.0; 480]);

        fan.blow(&mut samples);
        let before = samples;
        assert!(!filter.process(&mut samples), "off: nothing was changed");
        assert_eq!(samples, before);
        let noise = voice.level();
        assert!((0.03..0.04).contains(&noise), "{noise}");
        assert_eq!(voice.level().to_bits(), 0, "only what is new counts");

        voice.reduce_noise(true);
        for _ in 0..800 {
            fan.blow(&mut samples);
            assert!(filter.process(&mut samples));
        }
        voice.level();
        fan.blow(&mut samples);
        filter.process(&mut samples);
        // RNNoise leaves about a hundredth of it here. Without `SCALE` it would be a third.
        let left = voice.level();
        assert!(left < noise / 40.0, "{left} of {noise}");
    }

    #[test]
    fn a_microphone_without_high_sounds_is_left_to_webrtc() {
        let voice = Arc::new(Voice::default());
        voice.reduce_noise(true);
        let mut filter = Filter::new(voice.clone());
        assert!(!filter.process(&mut [1_000.0; 160]));
        assert_eq!(voice.noise_reduction(), NoiseReduction::Narrow);
        assert!(voice.level() > 0.03, "the meter works all the same");
        assert!(filter.process(&mut [1_000.0; 480]));
        assert_eq!(voice.noise_reduction(), NoiseReduction::On);

        voice.records_at(24_000);
        assert!(!filter.process(&mut [1_000.0; 480]));
        assert_eq!(voice.noise_reduction(), NoiseReduction::Narrow);
        voice.records_at(48_000);
        assert_eq!(voice.noise_reduction(), NoiseReduction::On);
    }

    #[test]
    fn a_slow_computer_gives_up_and_may_try_again() {
        let mut cost = Cost::default();
        let quick = Duration::from_millis(1);
        for step in 0..1_000 {
            // Now and then something else is more important.
            let step = if step % 50 == 0 { quick * 80 } else { quick };
            assert!(!cost.is_too_much(step));
        }
        assert!((0..200).any(|_| cost.is_too_much(quick * 6)));

        let voice = Voice::default();
        voice.reduce_noise(true);
        voice.too_slow.store(true, Ordering::Relaxed);
        assert_eq!(voice.noise_reduction(), NoiseReduction::TooSlow);
        voice.reduce_noise(true);
        assert_eq!(voice.noise_reduction(), NoiseReduction::On);
        voice.reduce_noise(false);
        assert_eq!(voice.noise_reduction(), NoiseReduction::Off);
    }
}
