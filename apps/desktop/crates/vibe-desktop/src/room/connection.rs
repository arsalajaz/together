//! How well everything reaches everybody: one word for the bar at the top, and the numbers for
//! whoever wants them.

use super::RoomView;
use crate::clipboard;
use crate::words;
use gpui::{App, Context, Task};
use std::time::Duration;
use vibe_client::ConnectionStatus;
use vibe_media::{
    AudioStats, CallPhase, LinkStats, Path, Quality, Reception, Strain, StreamStats, VideoStats,
    ViewerPhase,
};
use vibe_protocol::room::ViewingMode;
use vibe_render::{Mode, Purpose};

/// How long "Copied" is shown.
const COPIED: Duration = Duration::from_secs(2);

/// From the worst to the best.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Offline,
    Connecting,
    Disconnected,
    Reconnecting,
    Weak,
    Okay,
    Good,
    Great,
}

impl Level {
    /// Worth saying in words, and not only with a colour.
    pub fn needs_attention(self) -> bool {
        self <= Self::Weak
    }

    /// Something is being done about it.
    pub fn is_on_the_way(self) -> bool {
        matches!(self, Self::Connecting | Self::Reconnecting)
    }
}

impl From<Quality> for Level {
    fn from(quality: Quality) -> Self {
        match quality {
            Quality::Disconnected => Self::Disconnected,
            Quality::Reconnecting => Self::Reconnecting,
            Quality::Poor => Self::Weak,
            Quality::Fair => Self::Okay,
            Quality::Good => Self::Good,
            Quality::Excellent => Self::Great,
        }
    }
}

/// Somebody else in the call.
#[derive(Debug, Clone, PartialEq)]
pub struct Caller {
    pub phase: CallPhase,
    /// Reached over the call server, not directly.
    pub by_server: bool,
    pub stats: Option<LinkStats>,
    /// What this computer does to their camera.
    pub enhancement: Mode,
}

/// Everything that is measured. Knows nobody by name, by id or by address, so that nothing here
/// can tell who was in which room.
#[derive(Debug, Clone, PartialEq)]
pub struct Links {
    pub status: ConnectionStatus,
    /// To the server and back.
    pub round_trip_ms: Option<f64>,
    pub clock_offset_ms: f64,
    pub revision: u64,
    pub mode: ViewingMode,
    pub film: Option<(ViewerPhase, Option<StreamStats>)>,
    /// What this computer does to it.
    pub enhancement: Mode,
    /// Everybody this person's share goes to, while there is one.
    pub audience: Option<Vec<(Reception, Option<StreamStats>)>>,
    /// Everybody else in the call, while this person is in it.
    pub call: Option<Vec<Caller>>,
    /// What the network does to the cameras of that call.
    pub strain: Strain,
}

impl Links {
    /// The weakest of what is in use now, and what that is.
    pub fn summary(&self) -> (Level, &'static str) {
        match self.status {
            ConnectionStatus::Connected => {}
            ConnectionStatus::Idle => {
                return (
                    Level::Offline,
                    "You’re not connected to the room. Check your internet connection.",
                );
            }
            ConnectionStatus::Connecting | ConnectionStatus::Reconnecting => {
                let level = match self.status {
                    ConnectionStatus::Connecting => Level::Connecting,
                    _ => Level::Reconnecting,
                };
                return (level, "Hang tight, we’re getting you back into the room.");
            }
        }
        let film = self.film.iter().filter_map(|(phase, stats)| {
            let level = match phase {
                ViewerPhase::Waiting | ViewerPhase::Connecting => return None,
                ViewerPhase::Connected => stats.as_ref()?.quality.into(),
                ViewerPhase::Reconnecting => Level::Reconnecting,
                ViewerPhase::Failed => Level::Disconnected,
            };
            Some((level, "How well the shared screen is reaching you."))
        });
        let audience = self.audience.iter().flatten().filter_map(|(phase, stats)| {
            let level = match phase {
                Reception::Connecting => return None,
                Reception::Watching => stats.as_ref()?.quality.into(),
                Reception::Reconnecting => Level::Reconnecting,
                Reception::Failed => Level::Disconnected,
            };
            let text = "How well your share is reaching the person with the weakest connection.";
            Some((level, text))
        });
        let call = self.call.iter().flatten().filter_map(|caller| {
            match caller.phase {
                CallPhase::Connecting => return None,
                CallPhase::Connected => {}
                CallPhase::Reconnecting | CallPhase::Failed => {
                    return Some((Level::Reconnecting, "Restoring a call connection."));
                }
            }
            let stats = caller.stats.as_ref()?;
            let level = stats.received.quality.min(stats.sent.quality).into();
            Some((level, "How well the call reaches everybody."))
        });
        let strain = match self.strain {
            Strain::None => None,
            Strain::Reduced => Some(Level::Okay),
            Strain::Paused => Some(Level::Weak),
        };
        let strain = strain.map(|level| (level, "Call quality is adapting to a weak connection."));
        // Only when nothing else says how the connection is: the server passes no film on.
        let room = || {
            let level = match self.round_trip_ms {
                None => Level::Good,
                Some(ms) if ms < 120.0 => Level::Great,
                Some(ms) if ms < 250.0 => Level::Good,
                Some(ms) if ms < 500.0 => Level::Okay,
                Some(_) => Level::Weak,
            };
            (level, "Your connection to the room.")
        };
        film.chain(audience)
            .chain(call)
            .chain(strain)
            .min_by_key(|(level, _)| *level)
            .unwrap_or_else(room)
    }

    /// Technical details, for troubleshooting.
    pub fn rows(&self) -> Vec<(String, String)> {
        let mut rows = Rows::default();
        rows.add("Room", words::status(self.status));
        rows.add("Server round trip", amount(self.round_trip_ms, " ms"));
        rows.add("Clock offset", amount(Some(self.clock_offset_ms), " ms"));
        rows.add("Room revision", self.revision.to_string());
        rows.add("Mode", words::mode(self.mode));
        if let Some(call) = &self.call {
            let others = match call.len() {
                1 => "1 other".into(),
                count => format!("{count} others"),
            };
            let by_server = call.iter().filter(|caller| caller.by_server).count();
            let way = match by_server {
                0 => "peer to peer",
                all if all == call.len() => "over the call server",
                _ => "moving", // From one way to the other.
            };
            rows.add("Call", format!("{way} · {others}"));
            let mut uploads = 0;
            for (index, caller) in call.iter().enumerate() {
                let number = index + 1;
                let way = if caller.by_server { "server" } else { "direct" };
                let phase = words::call_phase(caller.phase);
                rows.add(format!("Call {number}"), format!("{phase} · {way}"));
                let Some(stats) = &caller.stats else {
                    continue;
                };
                rows.add(
                    format!("Receiving {number}"),
                    call_stats(&stats.received, true),
                );
                if caller.enhancement != Mode::Off {
                    let done = words::enhancement(caller.enhancement, Purpose::Camera);
                    rows.add(format!("Enhancement {number}"), done);
                }
                // The call server gets everything once and passes it on.
                uploads += usize::from(caller.by_server);
                let to = match caller.by_server {
                    false => format!("Sending {number}"),
                    true if uploads == 1 => "Sending to the call server".into(),
                    true => continue,
                };
                rows.add(to, call_stats(&stats.sent, false));
            }
        }
        if self.mode == ViewingMode::Screen {
            rows.add(
                "Screen",
                match (&self.film, &self.audience) {
                    (Some((phase, _)), _) => format!("watching · {}", words::film_phase(*phase)),
                    (None, Some(audience)) => format!("sharing with {}", audience.len()),
                    (None, None) => "nothing shared".into(),
                },
            );
        }
        if let Some((_, Some(stats))) = &self.film {
            for (name, value) in film_rows(stats, self.enhancement) {
                rows.add(name, value);
            }
        }
        for (index, (phase, stats)) in self.audience.iter().flatten().enumerate() {
            let mut value = words::reception(*phase).to_owned();
            if let Some(stats) = stats {
                value += &format!(" · {}", sent_stats(stats));
            }
            rows.add(format!("Viewer {}", index + 1), value);
        }
        rows.0
    }

    /// What can be sent to whoever helps.
    pub fn report(&self) -> String {
        let rows = self.rows().into_iter();
        let rows: Vec<String> = rows
            .map(|(name, value)| format!("{name}: {value}"))
            .collect();
        format!(
            "Vibe diagnostics\n{}\nApp: Vibe for desktop {} on {} ({})",
            rows.join("\n"),
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
        )
    }
}

#[derive(Default)]
struct Rows(Vec<(String, String)>);

impl Rows {
    fn add(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.0.push((name.into(), value.into()));
    }
}

const UNKNOWN: &str = "—";

/// "42 ms", or a dash where nothing was measured.
fn amount(value: Option<f64>, unit: &str) -> String {
    // Adding nothing turns a -0 into a 0.
    value.map_or(UNKNOWN.into(), |value| {
        format!("{:.0}{unit}", value.round() + 0.0)
    })
}

fn rate(kbps: Option<f64>) -> String {
    kbps.map_or(UNKNOWN.into(), |kbps| words::bitrate(kbps.round() as u32))
}

fn path(path: Option<Path>) -> &'static str {
    match path {
        Some(Path::Direct) => "direct",
        Some(Path::Relay) => "relay",
        Some(Path::CallServer) => "call server",
        None => UNKNOWN,
    }
}

fn size(video: &VideoStats) -> String {
    let size = video
        .size
        .map(|(width, height)| format!("{width} × {height}"));
    size.unwrap_or(UNKNOWN.into())
}

/// What arrives of a film, one by one, and what is done to it here.
pub fn film_rows(stats: &StreamStats, enhancement: Mode) -> Vec<(&'static str, String)> {
    let nothing = (VideoStats::default(), AudioStats::default());
    let video = stats.video.as_ref().unwrap_or(&nothing.0);
    let audio = stats.audio.as_ref().unwrap_or(&nothing.1);
    let codecs: Vec<&str> = [&video.codec, &audio.codec]
        .into_iter()
        .filter_map(|codec| codec.as_deref())
        .collect();
    vec![
        ("Resolution", size(video)),
        ("Frame rate", amount(video.frames_per_second, " FPS")),
        ("Video bitrate", rate(video.kbps)),
        ("Audio bitrate", rate(audio.kbps)),
        (
            "Packet loss",
            video
                .lost_percent
                .map_or(UNKNOWN.into(), |lost| format!("{lost:.1}%")),
        ),
        ("Jitter", amount(video.jitter_ms, " ms")),
        ("Round trip", amount(stats.round_trip_ms, " ms")),
        ("Dropped frames", amount(video.dropped.map(f64::from), "")),
        (
            "Codec",
            if codecs.is_empty() {
                UNKNOWN.into()
            } else {
                codecs.join(" / ")
            },
        ),
        (
            "Connection",
            match stats.path {
                Some(Path::Direct) => "Direct".into(),
                Some(Path::Relay) => "Relayed (TURN)".into(),
                Some(Path::CallServer) => "Call server".into(),
                None => UNKNOWN.into(),
            },
        ),
        (
            "Enhancement",
            words::enhancement(enhancement, Purpose::Share),
        ),
    ]
}

/// What goes out to one viewer, in a line.
pub fn sent_stats(stats: &StreamStats) -> String {
    let mut parts = Vec::new();
    if let Some(video) = &stats.video {
        parts.push(size(video));
        parts.push(amount(video.frames_per_second, " FPS"));
        parts.push(rate(video.kbps));
        parts.extend(video.codec.clone());
    }
    parts.push(path(stats.path).into());
    parts.push(format!("RTT {}", amount(stats.round_trip_ms, " ms")));
    let lost = stats.video.as_ref().and_then(|video| video.lost_percent);
    parts.push(format!("loss {}", amount(lost, "%")));
    if let Some(limit) = stats.video.as_ref().and_then(|video| video.limit) {
        parts.push(words::limited(limit).into());
    }
    parts.join(" · ")
}

fn call_stats(stats: &StreamStats, received: bool) -> String {
    let silent = AudioStats::default();
    let audio = stats.audio.as_ref().unwrap_or(&silent);
    let mut parts = vec![
        path(stats.path).to_owned(),
        format!("RTT {}", amount(stats.round_trip_ms, " ms")),
        format!("voice {}", rate(audio.kbps)),
        format!("loss {}", amount(audio.lost_percent, "%")),
        format!("jitter {}", amount(audio.jitter_ms, " ms")),
    ];
    if received {
        parts.push(format!(
            "concealed {}",
            amount(audio.concealed_percent, "%")
        ));
        parts.push(format!("buffer {}", amount(audio.buffer_ms, " ms")));
    } else {
        parts.push(format!("available {}", rate(stats.available_kbps)));
    }
    match stats.video.as_ref().filter(|video| video.size.is_some()) {
        Some(video) => {
            parts.push(format!("video {}", size(video)));
            parts.push(amount(video.frames_per_second, " FPS"));
            parts.push(rate(video.kbps));
            parts.extend(video.codec.clone());
            parts.extend(video.limit.map(|limit| words::limited(limit).to_owned()));
        }
        None => parts.push("no video".into()),
    }
    parts.join(" · ")
}

/// The button that copies the report.
#[derive(Default)]
pub struct Report {
    copied: Option<Task<()>>,
}

impl RoomView {
    pub(super) fn links(&self, cx: &App) -> Links {
        let client = &self.core.client;
        let film = self.watching.as_ref();
        let share = self.sharing.live();
        let call = self.call.view();
        Links {
            status: self.status,
            round_trip_ms: client.round_trip_ms(),
            clock_offset_ms: client.clock_offset_ms(),
            revision: self.room.revision,
            mode: self.room.mode,
            film: film.map(|film| (film.view.phase, film.readings.clone())),
            // A small window shows it as it came.
            enhancement: match self.popouts.film {
                Some(_) => Mode::Off,
                None => self.stage.read(cx).mode(),
            },
            audience: share.map(|live| {
                let audience = live.view.audience.iter();
                audience
                    .map(|one| (one.reception, live.readings_of(&one.id).cloned()))
                    .collect()
            }),
            strain: call.map_or(Strain::None, |view| view.strain),
            call: call.map(|view| {
                let members = view.members.iter();
                members
                    .map(|member| Caller {
                        phase: member.phase,
                        by_server: member.by_server,
                        stats: self.call.readings_of(&member.id).cloned(),
                        enhancement: self.enhanced_camera(&member.id, cx).unwrap_or_default(),
                    })
                    .collect()
            }),
        }
    }

    pub(super) fn is_report_copied(&self) -> bool {
        self.report.copied.is_some()
    }

    pub(super) fn copy_report(&mut self, cx: &mut Context<Self>) {
        if !clipboard::copy(&self.links(cx).report(), cx) {
            self.complain("The clipboard is busy. Try again.", cx);
            return;
        }
        self.report.copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED).await;
            let _ = this.update(cx, |this, cx| {
                this.report.copied = None;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vibe_media::Limit;

    fn stream(quality: Quality) -> StreamStats {
        StreamStats {
            at: 0,
            video: Some(VideoStats {
                size: Some((1920, 1080)),
                frames_per_second: Some(59.6),
                kbps: Some(7_840.0),
                lost_percent: Some(0.26),
                jitter_ms: Some(3.4),
                dropped: Some(12),
                frozen_ms: Some(0.0),
                codec: Some("H264".into()),
                limit: None,
            }),
            audio: Some(AudioStats {
                kbps: Some(128.0),
                codec: Some("opus".into()),
                ..Default::default()
            }),
            round_trip_ms: Some(18.0),
            available_kbps: Some(12_000.0),
            path: Some(Path::Direct),
            quality,
        }
    }

    fn quiet() -> Links {
        Links {
            status: ConnectionStatus::Connected,
            round_trip_ms: Some(20.0),
            clock_offset_ms: -3.0,
            revision: 7,
            mode: ViewingMode::Screen,
            film: None,
            enhancement: Mode::Off,
            audience: None,
            call: None,
            strain: Strain::None,
        }
    }

    #[test]
    fn without_a_film_or_a_call_the_way_to_the_server_counts() {
        let mut links = quiet();
        for (ms, level) in [
            (None, Level::Good),
            (Some(20.0), Level::Great),
            (Some(120.0), Level::Good),
            (Some(250.0), Level::Okay),
            (Some(900.0), Level::Weak),
        ] {
            links.round_trip_ms = ms;
            assert_eq!(links.summary().0, level, "{ms:?}");
        }
        links.film = Some((ViewerPhase::Connected, Some(stream(Quality::Excellent))));
        assert_eq!(links.summary().0, Level::Great, "the film does not pass it");
    }

    #[test]
    fn the_weakest_connection_in_use_is_the_one_that_counts() {
        let connected = |received, sent| Caller {
            phase: CallPhase::Connected,
            by_server: false,
            stats: Some(LinkStats {
                received: stream(received),
                sent: stream(sent),
            }),
            enhancement: Mode::Off,
        };
        let mut links = quiet();
        links.audience = Some(vec![
            (Reception::Watching, Some(stream(Quality::Excellent))),
            (Reception::Watching, Some(stream(Quality::Fair))),
            (Reception::Connecting, None),
        ]);
        let (level, text) = links.summary();
        assert_eq!(level, Level::Okay);
        assert!(text.contains("your share"));

        links.call = Some(vec![
            connected(Quality::Good, Quality::Excellent),
            connected(Quality::Excellent, Quality::Poor),
        ]);
        let (level, text) = links.summary();
        assert_eq!(level, Level::Weak);
        assert!(text.contains("call"));

        links.call = None;
        links.strain = Strain::Reduced;
        assert_eq!(links.summary().0, Level::Okay);
        links.strain = Strain::Paused;
        let (level, text) = links.summary();
        assert_eq!(level, Level::Weak);
        assert!(text.contains("adapting"));

        links.call = Some(vec![Caller {
            phase: CallPhase::Reconnecting,
            by_server: false,
            stats: None,
            enhancement: Mode::Off,
        }]);
        assert_eq!(links.summary().0, Level::Reconnecting);
        // Nothing else can be right while the room itself is out of reach.
        links.status = ConnectionStatus::Idle;
        assert_eq!(links.summary().0, Level::Offline);
    }

    #[test]
    fn only_what_is_wrong_is_said_in_words() {
        let said = [
            Level::Offline,
            Level::Connecting,
            Level::Disconnected,
            Level::Reconnecting,
            Level::Weak,
        ];
        assert!(said.into_iter().all(Level::needs_attention));
        let quiet = [Level::Okay, Level::Good, Level::Great];
        assert!(!quiet.into_iter().any(Level::needs_attention));
    }

    #[test]
    fn what_was_not_measured_is_a_dash_and_never_a_zero() {
        let nothing = StreamStats {
            at: 0,
            video: None,
            audio: None,
            round_trip_ms: None,
            available_kbps: None,
            path: None,
            quality: Quality::Reconnecting,
        };
        for (name, value) in film_rows(&nothing, Mode::Off) {
            let expected = match name {
                "Enhancement" => "off", // This is known.
                _ => UNKNOWN,
            };
            assert_eq!(value, expected, "{name}");
        }
        let rows = film_rows(&stream(Quality::Good), Mode::Filters);
        assert_eq!(rows[4].1, "0.3%");
        assert_eq!(rows.last().map(|row| &*row.1), Some("GPU filters"));
    }

    #[test]
    fn the_report_tells_the_numbers_and_nobody() {
        let mut limited = stream(Quality::Fair);
        if let Some(video) = &mut limited.video {
            video.limit = Some(Limit::Network);
        }
        let mut links = quiet();
        links.audience = Some(vec![(Reception::Watching, Some(limited))]);
        let caller = |by_server| Caller {
            phase: CallPhase::Connected,
            by_server,
            stats: Some(LinkStats {
                received: stream(Quality::Good),
                sent: stream(Quality::Good),
            }),
            enhancement: match by_server {
                true => Mode::Small,
                false => Mode::Off,
            },
        };
        links.call = Some(vec![caller(false)]);
        let report = links.report();
        assert!(report.contains("Viewer 1: Watching · 1920 × 1080 · 60 FPS · 7.8 Mbps · H264"));
        assert!(report.contains("limited by the network"));
        assert!(report.contains("Receiving 1: direct · RTT 18 ms · voice 128 kbps"));
        assert!(report.contains("Call: peer to peer · 1 other"));
        assert!(!report.contains("Enhancement"));
        assert!(report.starts_with("Vibe diagnostics\nRoom: connected\n"));
        assert_eq!(leaks(&report), None);

        links.call = Some(vec![caller(true), caller(true)]);
        let report = links.report();
        assert!(report.contains("Call: over the call server · 2 others"));
        assert!(report.contains("Receiving 2: "));
        assert!(report.contains("Enhancement 2: WebSR Small + noise reduction"));
        // The upload is the same for everybody.
        assert_eq!(report.matches("Sending").count(), 1, "{report}");
        links.call = Some(vec![caller(true), caller(false)]);
        let report = links.report();
        assert!(report.contains("Call: moving · 2 others"));
        assert_eq!(report.matches("Sending").count(), 2, "{report}");
    }

    /// What must never be in a report, if it looks like an address or a secret.
    fn leaks(report: &str) -> Option<String> {
        let words = report.split(|c: char| c.is_whitespace() || c == '·');
        let mut words = words.map(|word| word.trim_matches(['(', ')', ',', ':']));
        let found = words.find(|word| {
            let numbers = word.split('.').filter(|part| part.parse::<u8>().is_ok());
            numbers.count() >= 4
                || word.matches(':').count() >= 2
                || word.contains("://")
                || (word.len() >= 16
                    && word
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c)))
        });
        found.map(Into::into)
    }

    #[test]
    fn addresses_and_ids_would_be_noticed() {
        for text in [
            "Path: 192.168.0.1",
            "Path: fe80::1:2",
            "Room: abcdefghijklmnopqrst",
            "https://a.example",
        ] {
            assert!(leaks(text).is_some(), "{text}");
        }
    }
}
