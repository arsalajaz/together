//! What a connection does now: rates and losses since the last look, as `StatsParser` in
//! `packages/webrtc/src/stats.ts` computes them. Every connection has a meter of its own, so a
//! new one never counts from where another one stopped.

use crate::stats::Direction;
use libwebrtc::peer_connection::{PeerConnection, PeerConnectionState};
use libwebrtc::stats::{
    IceCandidatePairState, IceCandidateType, QualityLimitationReason, RtcStats,
};
use std::collections::HashMap;
use std::time::Duration;

/// How often every connection is looked at.
pub(crate) const MEASURING: Duration = Duration::from_secs(1);

/// A muted microphone sends about five packets a second. One that is lost would look like 20%.
/// Loss of sound is only given once a window has this many: half a second of speech.
const FEWEST_PACKETS: u64 = 25;

/// From the worst to the best.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Quality {
    Disconnected,
    Reconnecting,
    Poor,
    Fair,
    Good,
    Excellent,
}

/// Whether two computers talk directly, or over a server that passes everything on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Path {
    Direct,
    Relay,
    /// The call server, which larger calls use.
    CallServer,
}

/// Why a picture is sent smaller or slower than it could be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    Computer,
    Network,
    Other,
}

/// `None` where nothing has been measured, never a made-up zero.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VideoStats {
    pub size: Option<(u32, u32)>,
    pub frames_per_second: Option<f64>,
    pub kbps: Option<f64>,
    pub lost_percent: Option<f64>,
    pub jitter_ms: Option<f64>,
    /// Received but never shown, since the connection began.
    pub dropped: Option<u32>,
    /// How long the picture stood still since the last look.
    pub frozen_ms: Option<f64>,
    pub codec: Option<String>,
    /// Only for what is sent.
    pub limit: Option<Limit>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioStats {
    /// The part that was made up because it did not arrive. Silence does not count.
    pub concealed_percent: Option<f64>,
    pub buffer_ms: Option<f64>,
    pub kbps: Option<f64>,
    pub lost_percent: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub codec: Option<String>,
    /// How loud it is played, from 0 to 1. Only for what is received.
    pub level: f64,
}

/// One direction of one connection. Never has an address or a name in it.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamStats {
    /// When this was, in microseconds by the engine's clock.
    pub at: i64,
    pub video: Option<VideoStats>,
    pub audio: Option<AudioStats>,
    pub round_trip_ms: Option<f64>,
    /// What the connection could carry, as far as the engine knows.
    pub available_kbps: Option<f64>,
    pub path: Option<Path>,
    pub quality: Quality,
}

/// What one stream had counted at the last look.
#[derive(Debug, Clone, Copy, Default)]
struct Counted {
    /// Microseconds, by the engine's clock.
    at: i64,
    bytes: u64,
    packets: u64,
    lost: i64,
    /// Where the open window for the loss of sound began: packets and lost ones.
    window: (u64, i64),
    samples: u64,
    concealed: u64,
    silent: u64,
    delay: f64,
    emitted: u64,
    frozen: f64,
}

#[derive(Debug, Default)]
pub(crate) struct Meter {
    before: HashMap<String, Counted>,
    /// When each report of the other side was made. One is only counted once.
    heard: HashMap<String, i64>,
}

/// What the other side says about what it gets, by kind.
#[derive(Default)]
struct Feedback {
    lost_percent: HashMap<String, f64>,
    jitter: HashMap<String, f64>,
    round_trip_ms: Option<f64>,
}

impl Meter {
    /// One direction of the way to a call server, from what its tracks report.
    pub fn read_reports(&mut self, reports: &[RtcStats], direction: Direction) -> StreamStats {
        let state = PeerConnectionState::Connected;
        StreamStats {
            path: Some(Path::CallServer),
            ..self.measure(reports, direction, state, None)
        }
    }

    /// Both directions of a connection.
    pub async fn read(&mut self, pc: &PeerConnection) -> Option<(StreamStats, StreamStats)> {
        let reports = pc.get_stats().await.ok()?;
        let state = pc.connection_state();
        Some((
            self.measure(&reports, Direction::Incoming, state, None),
            self.measure(&reports, Direction::Outgoing, state, None),
        ))
    }

    /// One direction of a connection that is meant to carry this many pictures per second.
    pub async fn read_one(
        &mut self,
        pc: &PeerConnection,
        direction: Direction,
        wanted: Option<f64>,
    ) -> Option<StreamStats> {
        let reports = pc.get_stats().await.ok()?;
        Some(self.measure(&reports, direction, pc.connection_state(), wanted))
    }

    fn measure(
        &mut self,
        reports: &[RtcStats],
        direction: Direction,
        state: PeerConnectionState,
        wanted: Option<f64>,
    ) -> StreamStats {
        let feedback = match direction {
            Direction::Incoming => Feedback::default(),
            Direction::Outgoing => self.feedback(reports),
        };
        let (mut video, mut audio): (Option<VideoStats>, Option<AudioStats>) = (None, None);
        // The camera may be sent in several sizes: their traffic counts together.
        let mut video_kbps = None;
        for report in reports {
            let (now, kind, stream) = match (report, direction) {
                (RtcStats::InboundRtp(rtp), Direction::Incoming) => {
                    let (received, inbound) = (&rtp.received, &rtp.inbound);
                    let now = Counted {
                        at: rtp.rtc.timestamp,
                        bytes: inbound.bytes_received,
                        packets: received.packets_received,
                        lost: received.packets_lost,
                        window: (received.packets_received, received.packets_lost),
                        samples: inbound.total_samples_received,
                        concealed: inbound.concealed_samples,
                        silent: inbound.silent_concealed_samples,
                        delay: inbound.jitter_buffer_delay,
                        emitted: inbound.jitter_buffer_emitted_count,
                        frozen: inbound.total_freeze_duration,
                    };
                    (now, &rtp.stream.kind, (&rtp.rtc.id, &rtp.stream.codec_id))
                }
                (RtcStats::OutboundRtp(rtp), Direction::Outgoing) => {
                    let now = Counted {
                        at: rtp.rtc.timestamp,
                        bytes: rtp.sent.bytes_sent,
                        packets: rtp.sent.packets_sent,
                        ..Default::default()
                    };
                    (now, &rtp.stream.kind, (&rtp.rtc.id, &rtp.stream.codec_id))
                }
                _ => continue,
            };
            let (id, codec_id) = stream;
            // Counters that went back belong to a stream that began anew.
            let before = self.before.get(id).copied();
            let before = before.filter(|before| before.at < now.at && before.bytes <= now.bytes);
            let (window, lost_percent) = match direction {
                Direction::Outgoing => (now.window, feedback.lost_percent.get(kind).copied()),
                Direction::Incoming if kind == "audio" => sound_loss(before.as_ref(), &now),
                Direction::Incoming => (
                    now.window,
                    before.and_then(|b| loss((b.packets, b.lost), &now)),
                ),
            };
            self.before.insert(id.clone(), Counted { window, ..now });
            let kbps = before.map(|before| {
                let seconds = (now.at - before.at) as f64 / 1e6;
                (now.bytes - before.bytes) as f64 * 8.0 / seconds / 1_000.0
            });
            let codec = codec(reports, codec_id);
            let jitter = match report {
                RtcStats::InboundRtp(rtp) => Some(rtp.received.jitter),
                _ => feedback.jitter.get(kind).copied(),
            };
            let jitter_ms = jitter.map(|jitter| jitter * 1_000.0);
            if kind == "video" {
                if let Some(kbps) = kbps {
                    *video_kbps.get_or_insert(0.0) += kbps;
                }
                let mut this = VideoStats {
                    kbps,
                    lost_percent,
                    jitter_ms,
                    codec,
                    ..Default::default()
                };
                let active = match report {
                    RtcStats::InboundRtp(rtp) => {
                        let inbound = &rtp.inbound;
                        this.size = size(inbound.frame_width, inbound.frame_height);
                        this.frames_per_second = measured(inbound.frames_per_second);
                        this.dropped = Some(inbound.frames_dropped);
                        this.frozen_ms = before
                            .filter(|before| before.frozen <= now.frozen)
                            .map(|before| (now.frozen - before.frozen) * 1_000.0);
                        true
                    }
                    RtcStats::OutboundRtp(rtp) => {
                        let outbound = &rtp.outbound;
                        this.size = size(outbound.frame_width, outbound.frame_height);
                        this.frames_per_second = measured(outbound.frames_per_second);
                        this.limit = match outbound.quality_limitation_reason {
                            QualityLimitationReason::None => None,
                            QualityLimitationReason::Cpu => Some(Limit::Computer),
                            QualityLimitationReason::Bandwidth => Some(Limit::Network),
                            QualityLimitationReason::Other => Some(Limit::Other),
                        };
                        outbound.active
                    }
                    _ => false,
                };
                let larger = video.as_ref().is_some_and(|other: &VideoStats| {
                    other.size.map(|(_, height)| height) > this.size.map(|(_, height)| height)
                        && other.kbps.is_some_and(|kbps| kbps > 0.0)
                });
                if active && !larger {
                    video = Some(this);
                }
            } else if kind == "audio" {
                let level = match report {
                    RtcStats::InboundRtp(rtp) => rtp.inbound.audio_level,
                    _ => 0.0,
                };
                let speech = before.and_then(|before| {
                    let samples = now.samples.checked_sub(before.samples).filter(|n| *n > 0)?;
                    let concealed = now.concealed.checked_sub(before.concealed)?;
                    let silent = now.silent.saturating_sub(before.silent);
                    let speech = concealed.saturating_sub(silent);
                    Some((100.0 * speech as f64 / samples as f64).min(100.0))
                });
                let buffer_ms = before.and_then(|before| {
                    let emitted = now.emitted.checked_sub(before.emitted).filter(|n| *n > 0)?;
                    let delay = now.delay - before.delay;
                    (delay >= 0.0).then_some(1_000.0 * delay / emitted as f64)
                });
                audio = Some(AudioStats {
                    concealed_percent: speech,
                    buffer_ms,
                    kbps,
                    lost_percent,
                    jitter_ms,
                    codec,
                    level,
                });
            }
        }
        if let Some(video) = &mut video {
            video.kbps = video_kbps;
        }
        let route = route(reports);
        let round_trip_ms = route.round_trip_ms.or(feedback.round_trip_ms);
        let losses = [
            video.as_ref().and_then(|video| video.lost_percent),
            audio.as_ref().and_then(|audio| audio.lost_percent),
        ];
        let quality = classify(
            state,
            round_trip_ms,
            losses.into_iter().flatten().reduce(f64::max),
            video.as_ref().and_then(|video| video.frames_per_second),
            wanted,
        );
        StreamStats {
            at: reports.iter().map(when).max().unwrap_or(0),
            video,
            audio,
            round_trip_ms,
            available_kbps: route.available_kbps,
            path: route.path,
            quality,
        }
    }

    fn feedback(&mut self, reports: &[RtcStats]) -> Feedback {
        let mut feedback = Feedback::default();
        for report in reports {
            let RtcStats::RemoteInboundRtp(remote) = report else {
                continue;
            };
            // Such reports come less often than somebody looks here.
            let last = self
                .heard
                .insert(remote.rtc.id.clone(), remote.rtc.timestamp);
            if last == Some(remote.rtc.timestamp) {
                continue;
            }
            let kind = &remote.stream.kind;
            let lost = remote.remote_inbound.fraction_lost * 100.0;
            let worst = feedback.lost_percent.entry(kind.clone()).or_default();
            *worst = worst.max(lost);
            feedback.jitter.insert(kind.clone(), remote.received.jitter);
            if feedback.round_trip_ms.is_none() {
                feedback.round_trip_ms =
                    measured(remote.remote_inbound.round_trip_time).map(|time| time * 1_000.0);
            }
        }
        feedback
    }
}

/// When a report was made. Those that somebody looks at more often than they change say so.
fn when(report: &RtcStats) -> i64 {
    match report {
        RtcStats::InboundRtp(report) => report.rtc.timestamp,
        RtcStats::OutboundRtp(report) => report.rtc.timestamp,
        RtcStats::CandidatePair(report) => report.rtc.timestamp,
        _ => 0,
    }
}

/// The engine leaves out what it does not know, and the binding makes that a zero.
fn measured(value: f64) -> Option<f64> {
    (value.is_finite() && value > 0.0).then_some(value)
}

fn size(width: u32, height: u32) -> Option<(u32, u32)> {
    (width > 0 && height > 0).then_some((width, height))
}

fn loss((packets, lost): (u64, i64), now: &Counted) -> Option<f64> {
    let arrived = now.packets.checked_sub(packets)? as f64;
    // Packets that come late are taken back from the lost ones.
    let lost = (now.lost - lost).max(0) as f64;
    Some(if arrived + lost > 0.0 {
        100.0 * lost / (arrived + lost)
    } else {
        0.0
    })
}

/// Keeps the window open until it has enough packets.
fn sound_loss(before: Option<&Counted>, now: &Counted) -> ((u64, i64), Option<f64>) {
    let Some(before) = before else {
        return (now.window, None);
    };
    let (packets, lost) = before.window;
    let Some(arrived) = now.packets.checked_sub(packets) else {
        return (now.window, None);
    };
    let counted = arrived.saturating_add_signed(now.lost - lost);
    if counted < FEWEST_PACKETS {
        return (before.window, None);
    }
    (now.window, loss(before.window, now))
}

fn codec(reports: &[RtcStats], id: &str) -> Option<String> {
    reports.iter().find_map(|report| match report {
        RtcStats::Codec(codec) if codec.rtc.id == id => {
            let name = codec.codec.mime_type.split('/').nth(1)?;
            Some(name.to_owned())
        }
        _ => None,
    })
}

#[derive(Default)]
struct Route {
    round_trip_ms: Option<f64>,
    available_kbps: Option<f64>,
    path: Option<Path>,
}

/// The way the packets take now.
fn route(reports: &[RtcStats]) -> Route {
    let selected = reports.iter().find_map(|report| match report {
        RtcStats::Transport(transport) => Some(&transport.transport.selected_candidate_pair_id),
        _ => None,
    });
    let selected = selected.filter(|id| !id.is_empty());
    let pair = reports.iter().find_map(|report| match report {
        RtcStats::CandidatePair(pair)
            if pair.candidate_pair.state == Some(IceCandidatePairState::Succeeded)
                && selected.map_or(pair.candidate_pair.nominated, |id| *id == pair.rtc.id) =>
        {
            Some(&pair.candidate_pair)
        }
        _ => None,
    });
    let Some(pair) = pair else {
        return Route::default();
    };
    let kinds = reports.iter().filter_map(|report| match report {
        RtcStats::LocalCandidate(one) if one.rtc.id == pair.local_candidate_id => {
            one.local_candidate.candidate_type
        }
        RtcStats::RemoteCandidate(one) if one.rtc.id == pair.remote_candidate_id => {
            one.remote_candidate.candidate_type
        }
        _ => None,
    });
    let kinds: Vec<_> = kinds.collect();
    Route {
        // Within one computer or a home it can really be zero, once there was an answer.
        round_trip_ms: (pair.responses_received > 0 || pair.current_round_trip_time > 0.0)
            .then_some(pair.current_round_trip_time * 1_000.0),
        available_kbps: measured(pair.available_outgoing_bitrate).map(|bits| bits / 1_000.0),
        path: match kinds.as_slice() {
            [] => None,
            kinds if kinds.contains(&IceCandidateType::Relay) => Some(Path::Relay),
            _ => Some(Path::Direct),
        },
    }
}

/// `classifyConnection` of the web app, with its limits.
fn classify(
    state: PeerConnectionState,
    round_trip_ms: Option<f64>,
    lost_percent: Option<f64>,
    frames_per_second: Option<f64>,
    wanted: Option<f64>,
) -> Quality {
    match state {
        PeerConnectionState::Failed | PeerConnectionState::Closed => return Quality::Disconnected,
        PeerConnectionState::Disconnected
        | PeerConnectionState::Connecting
        | PeerConnectionState::New => return Quality::Reconnecting,
        PeerConnectionState::Connected => {}
    }
    let (trip, lost) = (round_trip_ms.unwrap_or(0.0), lost_percent.unwrap_or(0.0));
    let mut level = match (trip, lost) {
        _ if lost > 8.0 || trip > 400.0 => 3,
        _ if lost > 3.0 || trip > 250.0 => 2,
        _ if lost > 1.0 || trip > 120.0 => 1,
        _ => 0,
    };
    let slow = |(now, wanted): (f64, f64)| now < wanted * 0.5;
    if frames_per_second.zip(wanted).is_some_and(slow) {
        level += 1;
    }
    match level {
        0 => Quality::Excellent,
        1 => Quality::Good,
        2 => Quality::Fair,
        _ => Quality::Poor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn reports(values: Vec<Value>) -> Vec<RtcStats> {
        let read = |value| serde_json::from_value(value).expect("a report of the engine");
        values.into_iter().map(read).collect()
    }

    fn receive(meter: &mut Meter, values: Vec<Value>) -> StreamStats {
        let connected = PeerConnectionState::Connected;
        meter.measure(&reports(values), Direction::Incoming, connected, Some(60.0))
    }

    fn close_to(value: Option<f64>, wanted: f64) -> bool {
        value.is_some_and(|value| (value - wanted).abs() < 0.01)
    }

    /// The fixture of `packages/webrtc/test/webrtc.test.ts`, with the engine's clock.
    fn film(ms: i64, bytes: u64, packets: u64, lost: i64) -> Vec<Value> {
        let t = ms * 1_000;
        vec![
            json!({ "id": "codec1", "type": "codec", "timestamp": t, "mimeType": "video/VP9" }),
            json!({
                "id": "in1", "type": "inbound-rtp", "kind": "video", "timestamp": t,
                "bytesReceived": bytes, "packetsReceived": packets, "packetsLost": lost,
                "frameWidth": 1920, "frameHeight": 1080, "framesPerSecond": 59,
                "framesDropped": 2, "jitter": 0.004, "codecId": "codec1",
            }),
            json!({
                "id": "lc", "type": "local-candidate", "timestamp": t, "candidateType": "host",
                "protocol": "udp", "address": "192.0.2.1",
            }),
            json!({
                "id": "rc", "type": "remote-candidate", "timestamp": t,
                "candidateType": "relay", "address": "198.51.100.7",
            }),
            json!({
                "id": "cp", "type": "candidate-pair", "timestamp": t, "nominated": true,
                "state": "succeeded", "currentRoundTripTime": 0.04, "localCandidateId": "lc",
                "remoteCandidateId": "rc",
            }),
        ]
    }

    #[test]
    fn rates_come_from_two_looks_and_no_address_gets_out() {
        let mut meter = Meter::default();
        let first = receive(&mut meter, film(1_000, 0, 0, 0));
        assert_eq!(first.video.expect("a picture").kbps, None);
        let stats = receive(&mut meter, film(2_000, 1_000_000, 990, 10));
        let video = stats.video.clone().expect("a picture");
        assert_eq!(video.size, Some((1920, 1080)));
        assert_eq!(video.codec.as_deref(), Some("VP9"));
        assert_eq!(
            (video.dropped, video.frames_per_second),
            (Some(2), Some(59.0))
        );
        assert!(close_to(video.kbps, 8_000.0), "{video:?}");
        assert!(close_to(video.lost_percent, 1.0), "{video:?}");
        assert!(close_to(video.jitter_ms, 4.0), "{video:?}");
        assert!(close_to(stats.round_trip_ms, 40.0), "{stats:?}");
        assert_eq!(stats.path, Some(Path::Relay));
        let all = format!("{stats:?}");
        assert!(!all.contains("192.0.2.1") && !all.contains("198.51.100.7"));
    }

    #[test]
    fn a_new_start_is_not_a_spike() {
        let mut meter = Meter::default();
        receive(&mut meter, film(1_000, 5_000_000, 5_000, 90));
        // The same stream counts from zero again.
        let again = receive(&mut meter, film(2_000, 100_000, 100, 0));
        let video = again.video.expect("a picture");
        assert_eq!((video.kbps, video.lost_percent), (None, None));
        let next = receive(&mut meter, film(3_000, 350_000, 350, 0));
        assert!(close_to(next.video.expect("a picture").kbps, 2_000.0));
        // The same report twice says nothing new.
        let same = receive(&mut meter, film(3_000, 350_000, 350, 0));
        assert_eq!(same.video.expect("a picture").kbps, None);
    }

    fn sound(ms: i64, more: Value) -> Vec<Value> {
        let mut report = json!({
            "id": "a", "type": "inbound-rtp", "kind": "audio", "timestamp": ms * 1_000,
        });
        if let (Some(report), Value::Object(more)) = (report.as_object_mut(), more) {
            report.extend(more);
        }
        vec![report]
    }

    #[test]
    fn made_up_sound_is_counted_and_silence_is_not() {
        let look = |meter: &mut Meter, ms, n: u64| {
            let mut all = sound(
                ms,
                json!({
                    "totalSamplesReceived": n * 48_000, "concealedSamples": n * 480,
                    "jitterBufferEmittedCount": n * 48_000, "jitterBufferDelay": n * 2_400,
                }),
            );
            all.push(json!({
                "id": "v", "type": "inbound-rtp", "kind": "video", "timestamp": ms * 1_000,
                "totalFreezeDuration": n as f64 * 0.5,
            }));
            receive(meter, all)
        };
        let mut meter = Meter::default();
        let audio = |stats: &StreamStats| stats.audio.clone().expect("sound");
        assert_eq!(audio(&look(&mut meter, 1, 5)).concealed_percent, None);
        let second = look(&mut meter, 2, 6);
        assert!(close_to(audio(&second).concealed_percent, 1.0));
        assert!(close_to(audio(&second).buffer_ms, 50.0));
        assert!(close_to(second.video.expect("a picture").frozen_ms, 500.0));
        assert_eq!(audio(&look(&mut meter, 3, 1)).concealed_percent, None);

        // One lost packet of a quiet microphone.
        let quiet = |silent: u64| {
            let mut meter = Meter::default();
            receive(
                &mut meter,
                sound(1_000, json!({ "totalSamplesReceived": 48_000 })),
            );
            let after = json!({
                "totalSamplesReceived": 96_000, "concealedSamples": 15_360,
                "silentConcealedSamples": silent,
            });
            audio(&receive(&mut meter, sound(2_000, after))).concealed_percent
        };
        assert!(close_to(quiet(14_880), 1.0));
        assert!(close_to(quiet(0), 32.0));
    }

    #[test]
    fn loss_of_sound_waits_for_enough_packets() {
        let mut meter = Meter::default();
        let mut look = |second: i64, packets: u64, lost: i64| {
            let counted = json!({ "packetsReceived": packets, "packetsLost": lost });
            let stats = receive(&mut meter, sound(second * 1_000, counted));
            stats.audio.expect("sound").lost_percent
        };
        assert_eq!(look(1, 100, 0), None);
        for (second, packets) in [(2, 105), (3, 110), (4, 115), (5, 120)] {
            assert_eq!(look(second, packets, 1), None);
        }
        assert!(close_to(look(6, 124, 1), 4.0));
        assert!(close_to(look(7, 169, 6), 10.0));
        assert!(close_to(look(8, 214, 6), 0.0));
        assert_eq!(look(9, 10, 0), None);
        assert!(close_to(look(10, 60, 0), 0.0));
    }

    #[test]
    fn the_other_sides_reports_count_once() {
        let mut meter = Meter::default();
        let mut look = |t: i64, said_at: i64| {
            let all = reports(vec![
                json!({ "id": "o", "type": "outbound-rtp", "kind": "audio", "timestamp": t }),
                json!({
                    "id": "r", "type": "remote-inbound-rtp", "kind": "audio",
                    "timestamp": said_at, "fractionLost": 0.25, "jitter": 0.02,
                    "roundTripTime": 0.3,
                }),
            ]);
            let connected = PeerConnectionState::Connected;
            meter.measure(&all, Direction::Outgoing, connected, None)
        };
        let first = look(1, 1);
        let audio = first.audio.clone().expect("sound");
        assert!(close_to(audio.lost_percent, 25.0) && close_to(audio.jitter_ms, 20.0));
        assert!(close_to(first.round_trip_ms, 300.0));
        assert_eq!(first.quality, Quality::Poor);
        assert_eq!(look(2, 1).audio.expect("sound").lost_percent, None);
    }

    #[test]
    fn several_sizes_of_one_picture_count_together() {
        let mut meter = Meter::default();
        let mut look = |t: i64, bytes: u64| {
            let layer = |id: &str, height: u32, active: bool| {
                json!({
                    "id": id, "type": "outbound-rtp", "kind": "video", "timestamp": t * 1_000_000,
                    "bytesSent": bytes, "frameWidth": height * 16 / 9, "frameHeight": height,
                    "active": active, "qualityLimitationReason": "bandwidth",
                })
            };
            let all = vec![
                layer("s", 180, true),
                layer("l", 720, true),
                layer("m", 360, true),
            ];
            let connected = PeerConnectionState::Connected;
            meter.measure(&reports(all), Direction::Outgoing, connected, None)
        };
        look(1, 0);
        let video = look(2, 125_000).video.expect("a picture");
        assert_eq!(video.size, Some((1280, 720)));
        assert!(close_to(video.kbps, 3_000.0), "{video:?}");
        assert_eq!(video.limit, Some(Limit::Network));
    }

    #[test]
    fn the_same_limits_as_the_web_app() {
        use PeerConnectionState::{Connected, Disconnected, Failed};
        let of =
            |state, trip, lost, fps| classify(state, Some(trip), Some(lost), Some(fps), Some(60.0));
        assert_eq!(of(Connected, 30.0, 0.0, 60.0), Quality::Excellent);
        assert_eq!(of(Connected, 150.0, 0.0, 60.0), Quality::Good);
        assert_eq!(of(Connected, 30.0, 5.0, 60.0), Quality::Fair);
        assert_eq!(of(Connected, 30.0, 12.0, 60.0), Quality::Poor);
        assert_eq!(of(Connected, 30.0, 0.0, 20.0), Quality::Good);
        assert_eq!(of(Disconnected, 30.0, 0.0, 60.0), Quality::Reconnecting);
        assert_eq!(of(Failed, 30.0, 0.0, 60.0), Quality::Disconnected);
        assert!(Quality::Disconnected < Quality::Poor && Quality::Poor < Quality::Excellent);
    }
}
