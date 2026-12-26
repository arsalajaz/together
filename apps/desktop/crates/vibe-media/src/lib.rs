//! Calls and shared screens over WebRTC, compatible with `packages/webrtc`. Knows about rooms
//! and peer connections; nothing about windows or devices, which are handed to it.

mod call;
mod codecs;
mod engine;
mod feed;
mod following;
mod ice;
mod peer;
mod presenter;
mod sdp;
mod sink;
mod stats;
mod viewer;

pub use call::{Call, CallEnd, CallMember, CallPhase, CallSinks, CallView, Camera, Microphone};
pub use engine::{AudioMode, Engine, Timing};
pub use feed::{AudioFeed, CaptureGuard, VideoFeed};
pub use presenter::{Presenter, PresenterView, Share, ShareEnd};
pub use sink::{AudioListener, VideoSink};
pub use stats::MediaStats;
pub use viewer::{Viewer, ViewerPhase, ViewerView};

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("the media engine could not do this: {0:?}")]
    Rtc(libwebrtc::RtcErrorType),
    #[error("{0}")]
    Refused(#[from] vibe_protocol::AppError),
    /// The call runs over a media server, which this app does not support.
    #[error("this call uses a connection type that the desktop app does not support yet")]
    UnsupportedCall,
    #[error("the session ended before it began")]
    Ended,
}

/// Only the kind is kept: messages of the engine can contain addresses and SDP.
impl From<libwebrtc::RtcError> for MediaError {
    fn from(error: libwebrtc::RtcError) -> Self {
        Self::Rtc(error.error_type)
    }
}
