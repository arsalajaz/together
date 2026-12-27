//! Outgoing pictures and sound: the way from a capture device into the engine.

use libwebrtc::audio_frame::AudioFrame;
use libwebrtc::audio_source::AudioSourceOptions;
use libwebrtc::audio_source::native::NativeAudioSource;
use libwebrtc::audio_track::RtcAudioTrack;
use libwebrtc::peer_connection_factory::PeerConnectionFactory;
use libwebrtc::peer_connection_factory::native::PeerConnectionFactoryExt;
use libwebrtc::video_frame::{I420Buffer, VideoFrame as RtcFrame, VideoRotation};
use libwebrtc::video_source::VideoResolution;
use libwebrtc::video_source::native::NativeVideoSource;
use libwebrtc::video_track::RtcVideoTrack;
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::time::{Duration, Instant};
use vibe_capture::VideoFrame;

/// Keeps a device running. Dropping it stops the device, so whoever owns a session also owns
/// the devices it uses.
pub type CaptureGuard = Box<dyn Send>;

/// Takes frames from a camera or a screen. Clones feed the same track.
#[derive(Clone)]
pub struct VideoFeed {
    source: NativeVideoSource,
    track: RtcVideoTrack,
    /// Width and height of the last frame, in one number.
    size: Arc<AtomicU64>,
    last: Arc<Mutex<Option<(Instant, VideoFrame)>>>,
    watchers: Arc<Mutex<Vec<SyncSender<VideoFrame>>>>,
}

/// So many frames wait for somebody who watches. A camera has only a few of its own.
const WAITING: usize = 3;

impl VideoFeed {
    pub(crate) fn new(factory: &PeerConnectionFactory, label: &str, size: (u32, u32)) -> Self {
        let resolution = VideoResolution {
            width: size.0,
            height: size.1,
        };
        // Made for frames that are encoded already, but takes ordinary ones just as well. It is
        // also the only kind that sends no black frames until the first real one, and that is
        // not marked as a screencast. (The engine would prefer a few sharp frames to motion
        // then, the opposite of what a film needs.)
        let source = NativeVideoSource::new_encoded(resolution);
        let track = factory.create_video_track(label, source.clone());
        Self {
            source,
            track,
            size: Arc::new(AtomicU64::new(pack(size))),
            last: Arc::default(),
            watchers: Arc::default(),
        }
    }

    /// The frames that come from now on, as they are captured. Whoever is slow misses some.
    pub(crate) fn watch(&self) -> Receiver<VideoFrame> {
        let (watcher, frames) = sync_channel(WAITING);
        self.watchers.lock().push(watcher);
        frames
    }

    /// Sends a frame to everybody who is watching. Call it from any thread.
    pub fn push(&self, frame: &VideoFrame) {
        self.watchers.lock().retain(|watcher| {
            let sent = watcher.try_send(frame.clone());
            !matches!(sent, Err(TrySendError::Disconnected(_)))
        });
        let mut last = self.last.lock(); // Until it is sent, so that no older one overtakes it.
        *last = Some((Instant::now(), frame.clone()));
        self.send(frame);
    }

    /// Sends the last frame again if nothing new came for a while. Systems report a screen only
    /// when it changes, so without this somebody who starts to watch a paused film sees nothing.
    pub(crate) fn repeat_after(&self, pause: Duration) {
        let mut last = self.last.lock();
        if let Some((at, frame)) = &mut *last
            && at.elapsed() >= pause
        {
            *at = Instant::now();
            self.send(frame);
        }
    }

    fn send(&self, frame: &VideoFrame) {
        #[cfg(target_os = "macos")]
        if let Some(buffer) = vibe_render::Frame::pixel_buffer(frame) {
            use libwebrtc::video_frame::native::NativeBuffer;
            self.size.store(pack(buffer.size()), Ordering::Relaxed);
            // SAFETY: `into_raw` hands over one reference to a live buffer, as this asks for.
            let buffer = unsafe { NativeBuffer::from_cv_pixel_buffer(buffer.into_raw()) };
            self.source
                .capture_frame(&RtcFrame::new(VideoRotation::VideoRotation0, buffer));
            return;
        }
        if let Some(planes) = frame.planes() {
            self.size
                .store(pack((planes.width, planes.height)), Ordering::Relaxed);
            let mut buffer = I420Buffer::new(planes.width, planes.height);
            let (y, u, v) = buffer.data_mut();
            for (target, source) in [(y, &planes.y), (u, &planes.u), (v, &planes.v)] {
                let length = target.len().min(source.len());
                target[..length].copy_from_slice(&source[..length]);
            }
            self.source
                .capture_frame(&RtcFrame::new(VideoRotation::VideoRotation0, buffer));
        }
    }

    pub(crate) fn track(&self) -> RtcVideoTrack {
        self.track.clone()
    }

    /// The same pictures once more, with a switch of its own.
    pub(crate) fn another_track(
        &self,
        factory: &PeerConnectionFactory,
        label: &str,
    ) -> RtcVideoTrack {
        factory.create_video_track(label, self.source.clone())
    }

    pub(crate) fn source(&self) -> NativeVideoSource {
        self.source.clone()
    }

    /// Whether a frame has come yet.
    pub(crate) fn has_begun(&self) -> bool {
        self.last.lock().is_some()
    }

    pub fn size(&self) -> (u32, u32) {
        let packed = self.size.load(Ordering::Relaxed);
        ((packed >> 32) as u32, packed as u32)
    }
}

fn pack((width, height): (u32, u32)) -> u64 {
    u64::from(width) << 32 | u64::from(height)
}

/// Takes sound, 48 kHz, 16 bits, interleaved. Clones feed the same track.
#[derive(Clone)]
pub struct AudioFeed {
    source: NativeAudioSource,
    track: RtcAudioTrack,
    channels: usize,
    /// Samples that do not fill ten milliseconds yet: the engine takes only whole steps.
    rest: Arc<Mutex<Vec<i16>>>,
}

impl AudioFeed {
    pub(crate) fn new(factory: &PeerConnectionFactory, label: &str, channels: u32) -> Self {
        let source = NativeAudioSource::new(AudioSourceOptions::default(), 48_000, channels, 0);
        let track = factory.create_audio_track(label, source.clone());
        Self {
            source,
            track,
            channels: channels as usize,
            rest: Arc::default(),
        }
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Sends samples of any length. Call it from any thread.
    pub fn push(&self, samples: &[i16]) {
        let step = 480 * self.channels;
        let mut rest = self.rest.lock();
        rest.extend_from_slice(samples);
        let whole = rest.len() / step * step;
        for data in rest[..whole].chunks_exact(step) {
            let frame = AudioFrame {
                data: data.into(),
                sample_rate: 48_000,
                num_channels: self.channels as u32,
                samples_per_channel: 480,
            };
            // Without a queue this finishes at once: there is nothing to wait for.
            let sent = futures_util::FutureExt::now_or_never(self.source.capture_frame(&frame));
            debug_assert!(matches!(sent, Some(Ok(()))));
        }
        rest.drain(..whole);
    }

    pub(crate) fn track(&self) -> RtcAudioTrack {
        self.track.clone()
    }

    /// The same sound once more, with a switch of its own.
    pub(crate) fn another_track(
        &self,
        factory: &PeerConnectionFactory,
        label: &str,
    ) -> RtcAudioTrack {
        factory.create_audio_track(label, self.source.clone())
    }
}
