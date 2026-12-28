//! Calls and shared screens over WebRTC, compatible with `packages/webrtc`. Knows about rooms
//! and peer connections; nothing about windows or devices, which are handed to it.

mod call;
mod codecs;
mod engine;
mod feed;
mod ice;
mod meter;
mod network;
mod peer;
mod presenter;
#[cfg(feature = "synthetic")]
mod pretend;
mod sdp;
mod sink;
mod sound;
mod stats;
mod viewer;
mod voice;

pub use call::{
    Call, CallEnd, CallMember, CallPhase, CallSinks, CallView, Camera, Joining, LinkStats,
    Microphone, Photo, PhotoFailure, Strain,
};
pub use engine::{AudioMode, Engine, Looking, Recording, Timing};
pub use feed::{AudioFeed, CaptureGuard, VideoFeed};
pub use meter::{AudioStats, Limit, Path, Quality, StreamStats, VideoStats};
pub use network::{CallMode, PAUSED, wanted_level};
pub use presenter::{Audience, Presenter, PresenterView, Reception, Share, ShareEnd};
#[cfg(feature = "synthetic")]
pub use pretend::{PretendDesk, Weather};
pub use sink::{AudioListener, VideoSink};
pub use sound::{MicrophoneInfo, SpeakerInfo};
pub use stats::MediaStats;
pub use viewer::{Viewer, ViewerPhase, ViewerView};
pub use voice::NoiseReduction;

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("the media engine could not do this: {0:?}")]
    Rtc(libwebrtc::RtcErrorType),
    #[error("{0}")]
    Refused(#[from] vibe_protocol::AppError),
    /// The members of this call reach each other in a way that this version does not know.
    #[error("this call uses a kind of connection that this version does not know")]
    UnsupportedCall,
    #[error("{0}")]
    Capture(#[from] vibe_capture::CaptureError),
    #[error("the session ended before it began")]
    Ended,
}

/// Only the kind is kept: messages of the engine can contain addresses and SDP.
impl From<libwebrtc::RtcError> for MediaError {
    fn from(error: libwebrtc::RtcError) -> Self {
        Self::Rtc(error.error_type)
    }
}
