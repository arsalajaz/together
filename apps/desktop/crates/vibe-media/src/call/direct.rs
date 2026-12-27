//! The connection of two members of a call, without a server between them.

use super::STREAM_ID;
use super::arrival::Arrival;
use super::local::Local;
use super::snap::{self, SnapLink};
use crate::meter::Meter;
use crate::network::CameraLimit;
use crate::peer::Peer;
use libwebrtc::RtcError;
use libwebrtc::data_channel::{DataChannel, DataChannelInit};
use libwebrtc::peer_connection::PeerConnection;
use libwebrtc::rtp_parameters::{Priority, RtpEncodingParameters};
use libwebrtc::rtp_sender::RtpSender;
use libwebrtc::rtp_transceiver::{RtpTransceiverDirection, RtpTransceiverInit};
use parking_lot::Mutex;
use std::sync::Arc;
use vibe_protocol::ConnectionId;

/// The two senders of a connection. Filled in by the answering side while it answers.
pub(super) type Senders = Arc<Mutex<Option<(RtpSender, RtpSender)>>>;

pub(super) struct Link {
    pub connection: ConnectionId,
    /// Photos of each other, once there is a channel for them. Closes before the connection.
    pub snap: Option<SnapLink>,
    pub peer: Peer,
    pub senders: Senders,
    pub arrival: Arrival,
    /// What the encoders were last set to: the camera's, and how careful the voice's is.
    pub applied: Option<(CameraLimit, usize)>,
    pub meter: Meter,
}

impl Link {
    /// Switches what is sent. Needs no new negotiation.
    pub fn replace_tracks(&self, local: &Local) {
        let Some((voice, camera)) = &*self.senders.lock() else {
            return;
        };
        let replaced = voice
            .set_track(Some(local.sound().into()))
            .and_then(|()| camera.set_track(Some(local.picture().into())));
        if let Err(error) = replaced {
            tracing::warn!(kind = ?error.error_type, "a member still gets the old track");
        }
    }

    pub fn limit(&mut self, wanted: (CameraLimit, usize)) {
        if self.applied == Some(wanted) {
            return;
        }
        if let Some((voice, camera)) = &*self.senders.lock() {
            match apply(voice, camera, wanted) {
                Ok(()) => self.applied = Some(wanted),
                Err(error) => {
                    tracing::debug!(kind = ?error.error_type, "call limits not applied");
                }
            }
        }
    }
}

/// Offering side, after the lines below: the channel for photos.
pub(super) fn offer_photos(pc: &PeerConnection) -> Option<DataChannel> {
    let channel = pc.create_data_channel(snap::CHANNEL, DataChannelInit::default());
    if let Err(error) = &channel {
        tracing::warn!(kind = ?error.error_type, "no photos with a member");
    }
    channel.ok()
}

/// Offering side: one line for sound and one for the camera, both ways, whatever is on now.
pub(super) fn offer_lines(
    pc: &PeerConnection,
    local: &Local,
    encoding: RtpEncodingParameters,
) -> Result<(RtpSender, RtpSender), RtcError> {
    let init = |encodings| RtpTransceiverInit {
        direction: RtpTransceiverDirection::SendRecv,
        stream_ids: vec![STREAM_ID.into()],
        send_encodings: encodings,
    };
    let voice = pc.add_transceiver(local.sound().into(), init(Vec::new()))?;
    let camera = pc.add_transceiver(local.picture().into(), init(vec![encoding]))?;
    Ok((voice.sender(), camera.sender()))
}

pub(super) fn encoding(limit: CameraLimit) -> RtpEncodingParameters {
    RtpEncodingParameters {
        active: limit.active,
        max_bitrate: Some(u64::from(limit.kbps) * 1_000),
        max_framerate: Some(f64::from(limit.frames_per_second)),
        scale_resolution_down_by: Some(limit.scale_down_by),
        ..Default::default()
    }
}

fn apply(
    voice: &RtpSender,
    camera: &RtpSender,
    (limit, voice_level): (CameraLimit, usize),
) -> Result<(), RtcError> {
    let mut parameters = voice.parameters();
    for encoding in &mut parameters.encodings {
        encoding.priority = Priority::High;
        encoding.max_bitrate = match voice_level {
            0 | 1 => None,
            2 | 3 => Some(24_000),
            _ => Some(18_000),
        };
    }
    voice.set_parameters(parameters)?;
    let plan = encoding(limit);
    let mut parameters = camera.parameters();
    for encoding in &mut parameters.encodings {
        encoding.active = plan.active;
        encoding.max_bitrate = plan.max_bitrate;
        encoding.max_framerate = plan.max_framerate;
        encoding.scale_resolution_down_by = plan.scale_resolution_down_by;
    }
    camera.set_parameters(parameters)
}
