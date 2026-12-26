//! From this computer's cameras, screens and microphone to the media engine.

use std::sync::Arc;
use vibe_capture::{
    Access, CameraCapture, CameraHandlers, CaptureEnd, CaptureError, Device, ScreenCapture,
    ScreenHandlers, ScreenOptions, ScreenPick, SoundScope, SourceKind,
};
use vibe_media::{Camera, CaptureGuard, Engine, Microphone, Share};
use vibe_protocol::quality::QualitySettings;
use vibe_protocol::room::CaptureSource;
use vibe_render::VideoStream;

/// Called when a device stops by itself: unplugged, closed, or stopped from the system's menu.
pub type Ended = Arc<dyn Fn(CaptureEnd) + Send + Sync>;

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
        /// Tells the test pictures and voices of two people apart.
        seed: u32,
    },
}

/// The person's choice of a source, still without a capture.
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
    #[cfg(target_os = "windows")]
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
            Self::Synthetic { .. } => Ok(Choice::Synthetic(kind)),
        }
    }

    /// Makes the system ask, if it has not yet.
    pub async fn request_access(self, device: Device) -> Access {
        match self {
            Self::Real => device.request_access().await,
            #[cfg(feature = "synthetic")]
            Self::Synthetic { .. } => Access::Granted,
        }
    }

    pub fn microphone(self, engine: &Engine) -> Microphone {
        match self {
            Self::Real => {
                let _ = engine;
                Microphone::Device
            }
            #[cfg(feature = "synthetic")]
            Self::Synthetic { seed } => synthetic::microphone(engine, seed),
        }
    }

    /// Turns the camera on, and shows it in `preview` too. Blocks for a moment.
    pub fn camera(
        self,
        engine: &Engine,
        preview: VideoStream,
        ended: Ended,
    ) -> Result<Camera, CaptureError> {
        let feed = engine.camera_feed();
        let to = feed.clone();
        let show = move |frame: vibe_capture::VideoFrame| {
            to.push(&frame);
            preview.push(Box::new(frame));
        };
        let capture: CaptureGuard = match self {
            Self::Real => Box::new(CameraCapture::start(
                None,
                CameraHandlers {
                    picture: Box::new(show),
                    ended: Box::new(move |reason| ended(reason)),
                },
            )?),
            #[cfg(feature = "synthetic")]
            Self::Synthetic { seed } => synthetic::picture((1280, 720, 30), seed, show)?,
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
        let capture: CaptureGuard = match choice {
            Choice::Real(pick) => {
                let (to_video, to_sound) = (video.clone(), sound.clone());
                let handlers = ScreenHandlers {
                    picture: Box::new(move |frame| to_video.push(&frame)),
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
                let to_video = video.clone();
                let format = (preset.width, preset.height, preset.frame_rate);
                let picture = synthetic::picture(format, 0, move |frame| to_video.push(&frame))?;
                Box::new((
                    picture,
                    sound.clone().map(|feed| synthetic::tone(feed, 440.0)),
                ))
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

#[cfg(feature = "synthetic")]
mod synthetic {
    use super::{CaptureError, CaptureGuard, Engine, Microphone};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use vibe_capture::VideoFrame;
    use vibe_capture::synthetic::{SyntheticVideo, Tone};
    use vibe_media::AudioFeed;

    pub fn picture(
        format: (u32, u32, u32),
        hue: u32,
        show: impl Fn(VideoFrame) + Send + 'static,
    ) -> Result<CaptureGuard, CaptureError> {
        SyntheticVideo::start(format, hue, move |_, frame| show(frame))
            .map(|video| Box::new(video) as CaptureGuard)
            .map_err(|error| CaptureError::System(error.kind().to_string()))
    }

    pub struct Playing(Arc<AtomicBool>);

    impl Drop for Playing {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Relaxed);
        }
    }

    pub fn tone(feed: AudioFeed, frequency: f32) -> Playing {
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
        Playing(playing)
    }

    pub fn microphone(engine: &Engine, seed: u32) -> Microphone {
        let feed = engine.voice_feed();
        let playing = tone(feed.clone(), 600.0 + seed as f32 * 120.0);
        Microphone::Feed(feed, Box::new(playing))
    }
}
