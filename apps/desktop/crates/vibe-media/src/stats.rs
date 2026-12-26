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
    let mut stats = MediaStats::default();
    let Ok(reports) = pc.get_stats().await else {
        return stats;
    };
    let mut codec_id = String::new();
    for report in &reports {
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
                    codec_id.clone_from(&rtp.stream.codec_id);
                    stats.width = video.frame_width;
                    stats.height = video.frame_height;
                    stats.frames_per_second = video.frames_per_second;
                    stats.frames = u64::from(video.frames_encoded);
                    stats.video_bytes = rtp.sent.bytes_sent;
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
