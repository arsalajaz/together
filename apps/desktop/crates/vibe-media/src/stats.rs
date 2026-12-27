//! Numbers about one connection, for diagnostics.

use libwebrtc::peer_connection::PeerConnection;
use libwebrtc::stats::RtcStats;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MediaStats {
    pub video_codec: Option<String>,
    pub width: u32,
    pub height: u32,
    pub frames_per_second: f64,
    /// Decoded when receiving, encoded when sending.
    pub frames: u64,
    pub frames_dropped: u64,
    pub video_bytes: u64,
    pub audio_bytes: u64,
    pub packets_lost: i64,
    pub round_trip_ms: Option<f64>,
    /// Decoder or encoder, as the engine names it.
    pub implementation: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    Incoming,
    Outgoing,
}

pub(crate) async fn read(pc: &PeerConnection, direction: Direction) -> MediaStats {
    let reports = pc.get_stats().await.unwrap_or_default();
    sum_up(&reports, direction)
}

/// Whether sound has begun to come. A microphone that is on sends some even in silence.
pub(crate) fn has_sound(reports: &[RtcStats]) -> bool {
    reports.iter().any(|report| {
        matches!(report, RtcStats::InboundRtp(rtp)
            if rtp.stream.kind == "audio" && rtp.received.packets_received > 0)
    })
}

/// How much sound went to the speakers, after its volume.
#[cfg(feature = "synthetic")]
pub(crate) fn played(reports: &[RtcStats]) -> f64 {
    let energy = reports.iter().map(|report| match report {
        RtcStats::InboundRtp(rtp) if rtp.stream.kind == "audio" => rtp.inbound.total_audio_energy,
        _ => 0.0,
    });
    energy.sum()
}

pub(crate) fn sum_up(reports: &[RtcStats], direction: Direction) -> MediaStats {
    let mut stats = MediaStats::default();
    let mut codec_id = String::new();
    let mut largest = None;
    for report in reports {
        match report {
            RtcStats::InboundRtp(rtp) if direction == Direction::Incoming => {
                if rtp.stream.kind == "video" {
                    let video = &rtp.inbound;
                    codec_id.clone_from(&rtp.stream.codec_id);
                    stats.width = video.frame_width;
                    stats.height = video.frame_height;
                    stats.frames_per_second = video.frames_per_second;
                    stats.frames = u64::from(video.frames_decoded);
                    stats.frames_dropped = u64::from(video.frames_dropped);
                    stats.video_bytes = video.bytes_received;
                    stats
                        .implementation
                        .clone_from(&video.decoder_implementation);
                } else {
                    stats.audio_bytes = rtp.inbound.bytes_received;
                }
                stats.packets_lost += rtp.received.packets_lost;
            }
            RtcStats::OutboundRtp(rtp) if direction == Direction::Outgoing => {
                if rtp.stream.kind == "video" {
                    let video = &rtp.outbound;
                    stats.video_bytes += rtp.sent.bytes_sent;
                    // A call server gets the camera in several sizes, and can do without the
                    // largest for a while.
                    let size = (video.frames_per_second > 0.0, video.frame_height);
                    if largest.is_some_and(|largest| size <= largest) {
                        continue;
                    }
                    largest = Some(size);
                    codec_id.clone_from(&rtp.stream.codec_id);
                    stats.width = video.frame_width;
                    stats.height = video.frame_height;
                    stats.frames_per_second = video.frames_per_second;
                    stats.frames = u64::from(video.frames_encoded);
                    stats
                        .implementation
                        .clone_from(&video.encoder_implementation);
                } else {
                    stats.audio_bytes = rtp.sent.bytes_sent;
                }
            }
            RtcStats::CandidatePair(pair) if pair.candidate_pair.nominated => {
                stats.round_trip_ms = Some(pair.candidate_pair.current_round_trip_time * 1_000.0);
            }
            _ => {}
        }
    }
    stats.video_codec = reports.iter().find_map(|report| match report {
        RtcStats::Codec(codec) if codec.rtc.id == codec_id => {
            Some(codec.codec.mime_type.replace("video/", ""))
        }
        _ => None,
    });
    stats
}

#[cfg(test)]
mod tests {
    use libwebrtc::stats::OutboundRtpStats;

    use super::*;

    fn layer(height: u32, frames_per_second: f64) -> RtcStats {
        let mut layer = OutboundRtpStats::default();
        layer.stream.kind = "video".into();
        layer.sent.bytes_sent = 1_000;
        layer.outbound.frame_height = height;
        layer.outbound.frames_per_second = frames_per_second;
        RtcStats::OutboundRtp(layer)
    }

    #[test]
    fn describes_the_largest_picture_that_is_sent() {
        let all = [layer(180, 20.0), layer(720, 30.0), layer(360, 20.0)];
        let stats = sum_up(&all, Direction::Outgoing);
        assert_eq!((stats.height, stats.video_bytes), (720, 3_000));
        // Nobody asks for the largest any more.
        let fewer = [layer(720, 0.0), layer(180, 20.0), layer(360, 20.0)];
        assert_eq!(sum_up(&fewer, Direction::Outgoing).height, 360);
        // Nothing moves, and the camera still has a size.
        let still = [layer(180, 0.0), layer(720, 0.0)];
        assert_eq!(sum_up(&still, Direction::Outgoing).height, 720);
    }
}
