//! Incoming pictures and sound: the way from the engine to the renderer.

use futures_util::StreamExt;
use libwebrtc::audio_stream::native::NativeAudioStream;
use libwebrtc::audio_track::RtcAudioTrack;
use libwebrtc::prelude::VideoRotation;
use libwebrtc::video_frame::native::VideoFrameBufferExt;
use libwebrtc::video_frame::{BoxVideoFrame, I420Buffer, VideoBuffer};
use libwebrtc::video_stream::native::NativeVideoStream;
use libwebrtc::video_track::RtcVideoTrack;
use parking_lot::Mutex;
use std::sync::Arc;
use tokio::task::JoinHandle;
use vibe_render::{
    Broadcast, Colour, Frame, Matrix, Picture, Plane, Planes, Rotation, VideoStream,
};

/// Shows a video. Frames arrive on a background thread.
pub trait VideoSink: Send + Sync {
    fn frame(&self, frame: Box<dyn Frame>);
    /// The video ended: show nothing.
    fn clear(&self);
}

impl VideoSink for VideoStream {
    fn frame(&self, frame: Box<dyn Frame>) {
        self.push(frame);
    }

    fn clear(&self) {
        VideoStream::clear(self);
    }
}

impl VideoSink for Broadcast {
    fn frame(&self, frame: Box<dyn Frame>) {
        self.push(frame);
    }

    fn clear(&self) {
        Broadcast::clear(self);
    }
}

/// Gets incoming sound: 48 kHz, interleaved, and the number of channels. Only listens; what is
/// heard goes to the speakers without passing through here.
pub type AudioListener = Arc<dyn Fn(&[i16], u32) + Send + Sync>;

struct RemoteFrame {
    pixels: Pixels,
    rotation: Rotation,
}

enum Pixels {
    #[cfg(target_os = "macos")]
    Buffer(vibe_render::PixelBuffer),
    Planes(I420Buffer),
}

impl RemoteFrame {
    fn new(frame: BoxVideoFrame) -> Self {
        let rotation = match frame.rotation {
            VideoRotation::VideoRotation0 => Rotation::None,
            VideoRotation::VideoRotation90 => Rotation::Cw90,
            VideoRotation::VideoRotation180 => Rotation::Cw180,
            VideoRotation::VideoRotation270 => Rotation::Cw270,
        };
        // Decoded by the graphics card: stays there.
        #[cfg(target_os = "macos")]
        if let Some(native) = frame.buffer.as_native() {
            // SAFETY: the pointer is null or a pixel buffer that the frame keeps alive.
            let buffer = unsafe { vibe_render::PixelBuffer::retain(native.get_cv_pixel_buffer()) };
            if let Some(buffer) = buffer {
                return Self {
                    pixels: Pixels::Buffer(buffer),
                    rotation,
                };
            }
        }
        Self {
            pixels: Pixels::Planes(to_i420(&frame)),
            rotation,
        }
    }
}

fn to_i420(frame: &BoxVideoFrame) -> I420Buffer {
    // For a frame that is I420 already, this only adds a reference.
    let buffer: &dyn VideoBuffer = frame.buffer.as_ref();
    macro_rules! convert {
        ($($as:ident),*) => {$(
            if let Some(buffer) = buffer.$as() {
                return VideoFrameBufferExt::to_i420(buffer);
            }
        )*};
    }
    convert!(
        as_i420, as_nv12, as_i420a, as_i422, as_i444, as_i010, as_native
    );
    I420Buffer::new_black(buffer.width(), buffer.height())
}

impl Frame for RemoteFrame {
    fn with_picture(&self, read: &mut dyn FnMut(Picture<'_>)) {
        match &self.pixels {
            #[cfg(target_os = "macos")]
            Pixels::Buffer(buffer) => buffer.with_picture(&mut |picture| {
                read(Picture {
                    rotation: self.rotation,
                    ..picture
                });
            }),
            Pixels::Planes(buffer) => {
                let (y, u, v) = buffer.data();
                let (stride_y, stride_u, stride_v) = buffer.strides();
                let plane = |data, stride| Plane { data, stride };
                read(Picture {
                    width: buffer.width(),
                    height: buffer.height(),
                    planes: Planes::I420 {
                        y: plane(y, stride_y),
                        u: plane(u, stride_u),
                        v: plane(v, stride_v),
                    },
                    colour: UNTAGGED,
                    rotation: self.rotation,
                });
            }
        }
    }

    fn rotation(&self) -> Rotation {
        self.rotation
    }

    #[cfg(target_os = "macos")]
    fn pixel_buffer(&self) -> Option<vibe_render::PixelBuffer> {
        match &self.pixels {
            Pixels::Buffer(buffer) => Some(buffer.clone()),
            Pixels::Planes(_) => None,
        }
    }
}

/// The engine does not say how a decoded picture encodes its colours. Browsers send BT.709 at
/// every size, and expect it: measured with Chrome in `apps/web/e2e/desktop.spec.ts`.
const UNTAGGED: Colour = Colour {
    matrix: Matrix::Bt709,
    full_range: false,
};

/// Moves one track's frames or samples until it is dropped. After that nothing arrives any more,
/// not even what was on its way: a late frame would stay on the screen for good.
pub(crate) struct Pump {
    task: JoinHandle<()>,
    open: Arc<Mutex<bool>>,
}

impl Pump {
    pub fn video(track: RtcVideoTrack, sink: Arc<dyn VideoSink>) -> Self {
        // Created here, not in the task: frames that arrive right away are not missed.
        let mut frames = NativeVideoStream::new(track);
        Self::start(|open| async move {
            while let Some(frame) = frames.next().await {
                let frame = Box::new(RemoteFrame::new(frame));
                let open = open.lock();
                if *open {
                    sink.frame(frame);
                }
            }
        })
    }

    pub fn audio(track: RtcAudioTrack, channels: u32, listener: AudioListener) -> Self {
        let mut frames = NativeAudioStream::new(track, 48_000, channels as i32);
        Self::start(|open| async move {
            while let Some(frame) = frames.next().await {
                let open = open.lock();
                if *open {
                    listener(&frame.data, frame.num_channels);
                }
            }
        })
    }

    fn start<F: Future<Output = ()> + Send + 'static>(
        run: impl FnOnce(Arc<Mutex<bool>>) -> F,
    ) -> Self {
        let open = Arc::new(Mutex::new(true));
        Self {
            task: tokio::spawn(run(open.clone())),
            open,
        }
    }
}

impl Drop for Pump {
    fn drop(&mut self) {
        *self.open.lock() = false; // Waits for a frame that is being delivered.
        self.task.abort();
    }
}
