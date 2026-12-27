//! How large the camera's picture may be on each connection of a call, so that voices always get
//! through: the rules of `call-quality.ts` and `call-network.ts` in `packages/webrtc`, with the
//! same numbers and the same test cases. Nothing here talks to anybody.

use crate::meter::{Quality, StreamStats};
use crate::stats::Direction;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::Duration;
use tokio::time::Instant;
use vibe_protocol::ParticipantId;
use vibe_protocol::signaling::CallQuality;

/// What this person wants a call to use at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CallMode {
    /// As much as the connections carry.
    #[default]
    Auto,
    /// 360p in both directions.
    Saver,
    /// No camera, neither sent nor received. Voices and shared screens go on.
    Audio,
}

impl CallMode {
    fn level(self) -> usize {
        match self {
            Self::Auto => 0,
            Self::Saver => 2,
            Self::Audio => PAUSED,
        }
    }
}

/// Smaller pictures for slower links: height, frames per second, kbit/s. The first one leaves the
/// limits because of the number of people as they are.
const CAMERA_LEVELS: [(u32, u32, u32); 7] = [
    (720, 30, 1_500),
    (540, 24, 800),
    (360, 20, 400),
    (240, 15, 200),
    (180, 10, 100),
    (144, 6, 60),
    (120, 3, 35),
];
/// No picture at all.
pub const PAUSED: usize = CAMERA_LEVELS.len();

/// Everybody gets a copy of their own, so more members mean less for each: up to this many
/// others, height, frames per second, kbit/s.
const GROUPS: [(usize, u32, u32, u32); 4] = [
    (1, 720, 30, 1_500),
    (2, 720, 30, 1_000),
    (4, 480, 30, 600),
    (usize::MAX, 360, 24, 350),
];

/// What the camera's encoder may do for one member.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CameraLimit {
    pub active: bool,
    pub kbps: u32,
    pub frames_per_second: u32,
    pub scale_down_by: f64,
}

pub(crate) fn camera_limit(level: usize, others: usize, height: Option<u32>) -> CameraLimit {
    let (tall, fps, kbps) = CAMERA_LEVELS[level.min(PAUSED - 1)];
    let group = GROUPS.iter().find(|(most, ..)| others <= *most);
    let (_, group_tall, group_fps, group_kbps) = *group.unwrap_or(&GROUPS[3]);
    let tall = tall.min(group_tall);
    CameraLimit {
        active: level < PAUSED,
        kbps: kbps.min(group_kbps),
        frames_per_second: fps.min(group_fps),
        scale_down_by: (f64::from(height.unwrap_or(tall)) / f64::from(tall)).max(1.0),
    }
}

/// The level that is enough for a tile of this size, in units of `scale` pixels. Somebody large
/// always gets everything.
pub fn wanted_level(width: f32, height: f32, main: bool, scale: f32) -> usize {
    if width <= 0.0 || height <= 0.0 {
        return PAUSED;
    }
    if main {
        return 0;
    }
    let pixels = height.max(width * 9.0 / 16.0) * scale.min(2.0);
    match pixels {
        p if p <= 180.0 => 4,
        p if p <= 240.0 => 3,
        p if p <= 360.0 => 2,
        p if p <= 540.0 => 1,
        _ => 0,
    }
}

/// Round trips that are this much longer than the path's own mean that packets wait in queues.
const QUEUE_MS: f64 = 25.0;
/// Looks that tell what the path's own round trip is.
const TRIPS: usize = 30;
/// Trouble this soon after a larger picture means that the link could not carry it.
const LIFT_TRIAL: u32 = 10;
/// The longest wait, in looks, before a larger picture or a paused camera is tried again.
const MAX_WAIT: u32 = 64;
/// A pause this soon after the camera came back belongs to the same series.
const PAUSE_SERIES: u32 = 60;

/// Only what the network does. A camera that shows nothing new, somebody far away or a busy
/// computer are not lost packets.
fn pressure(sample: &StreamStats, direction: Direction, voice_loss: f64, queued: bool) -> usize {
    let (audio, video) = (sample.audio.as_ref(), sample.video.as_ref());
    if voice_loss >= 20.0 {
        return PAUSED - 1; // Only a voice that stays bad pauses the camera.
    }
    if voice_loss >= 15.0 {
        return PAUSED - 2;
    }
    // A smaller picture does nothing about losses that no queue has caused, such as those of a
    // weak radio signal.
    let voice = if queued { voice_loss } else { 0.0 };
    let video_loss = video.and_then(|video| video.lost_percent).unwrap_or(0.0);
    let loss = if queued {
        voice_loss.max(video_loss)
    } else {
        0.0
    };
    let jitter = [
        audio.and_then(|audio| audio.jitter_ms),
        video.and_then(|video| video.jitter_ms),
    ];
    let jitter = jitter.into_iter().flatten().fold(0.0, f64::max);
    let buffer = audio.and_then(|audio| audio.buffer_ms).unwrap_or(0.0);
    let frozen = video.and_then(|video| video.frozen_ms).unwrap_or(0.0);
    let mut level = match (voice, loss) {
        _ if voice >= 8.0 || loss >= 12.0 => 4,
        _ if loss >= 6.0 => 3,
        _ if loss >= 3.0 => 2,
        _ => 0,
    };
    if jitter >= 60.0 && (loss >= 1.0 || buffer > 130.0) {
        level = level.max(2);
    }
    if sample.round_trip_ms.unwrap_or(0.0) > 400.0 && loss >= 1.0 {
        level = level.max(2);
    }
    if frozen > 300.0 && loss >= 1.0 {
        level = level.max(3);
    }
    // The engine's estimate stops where our own limits do, so alone it proves nothing. With
    // losses, it says how much to take back.
    if direction == Direction::Outgoing
        && loss >= 1.0
        && let Some(kbps) = sample.available_kbps
    {
        level = level.max(match kbps {
            k if k < 95.0 => 6,
            k if k < 145.0 => 5,
            k if k < 275.0 => 4,
            k if k < 500.0 => 3,
            _ => 0,
        });
    }
    level
}

/// One direction of one connection, looked at once a second.
#[derive(Debug)]
pub(crate) struct LinkQuality {
    level: usize,
    direction: Direction,
    /// When the last look was, by the engine's clock.
    at: i64,
    /// How much of the voice was made up, and how unevenly it arrives.
    voice: (f64, f64),
    bad: u32,
    good: u32,
    pending: usize,
    severe: u32,
    looks: u32,
    trips: VecDeque<f64>,
    /// Good looks before going up to a level, for those that failed before.
    holds: HashMap<usize, u32>,
    /// The last step up and when it was, until it has worked for a while.
    lift: Option<(usize, u32)>,
    ceiling: usize,
    pauses: u32,
    resumed: Option<u32>,
}

impl LinkQuality {
    pub fn new(direction: Direction) -> Self {
        Self {
            level: 0,
            direction,
            at: 0,
            voice: (0.0, 0.0),
            bad: 0,
            good: 0,
            pending: 0,
            severe: 0,
            looks: 0,
            trips: VecDeque::new(),
            holds: HashMap::new(),
            lift: None,
            ceiling: 0,
            pauses: 0,
            resumed: None,
        }
    }

    pub fn level(&self) -> usize {
        self.level
    }

    /// `ceiling`: the strictest limit on this picture while it was measured, which can be the
    /// other side's. Any of them can go away, and trouble after that counts against the larger
    /// picture.
    pub fn observe(&mut self, sample: &StreamStats, ceiling: Option<usize>) -> usize {
        let connected = !matches!(
            sample.quality,
            Quality::Disconnected | Quality::Reconnecting
        );
        if !connected || sample.at <= self.at {
            return self.level;
        }
        self.at = sample.at;
        self.looks += 1;
        let ceiling = ceiling.unwrap_or(self.level);
        if ceiling < self.ceiling {
            self.lift = Some((ceiling, self.looks));
        }
        self.ceiling = ceiling;
        let queued = self.queued(sample.round_trip_ms);
        let audio = sample.audio.as_ref();
        let concealed = audio.and_then(|a| a.concealed_percent).unwrap_or(0.0);
        let lost = audio.and_then(|a| a.lost_percent).unwrap_or(0.0);
        self.voice = (concealed, audio.and_then(|a| a.jitter_ms).unwrap_or(0.0));
        let voice_loss = concealed.max(lost);
        self.severe = if voice_loss >= 20.0 {
            self.severe + 1
        } else {
            0
        };
        // The smallest picture first: a short burst should not cost the whole way back.
        if self.severe >= 5 {
            if self.level != PAUSED {
                self.pause();
            }
            (self.good, self.bad) = (0, 0);
            return self.level;
        }
        if self.level == PAUSED {
            if voice_loss >= 20.0 {
                self.good = 0;
                return self.level;
            }
            self.good += 1;
            if self.good >= MAX_WAIT.min(2 << self.pauses) {
                self.level = PAUSED - 1;
                self.good = 0;
                self.resumed = Some(self.looks);
            }
            return self.level;
        }
        if let Some((to, at)) = self.lift
            && self.looks - at > LIFT_TRIAL
        {
            // The link carries this picture now. Failures at it and at smaller ones are over.
            self.holds.retain(|level, _| *level < to);
            self.lift = None;
        }
        let target = pressure(sample, self.direction, voice_loss, queued);
        if target > self.level {
            self.trouble(sample, target, concealed >= 20.0, voice_loss);
        } else {
            self.bad = 0;
            // What still goes wrong with a smaller picture will not get better with a larger one.
            if target > 0 || self.level == 0 {
                self.good = 0;
            } else {
                self.good += 1;
                if self.good >= self.lift_after(self.level - 1) {
                    self.level -= 1;
                    self.good = 0;
                }
            }
        }
        self.level
    }

    fn trouble(&mut self, sample: &StreamStats, target: usize, severe: bool, voice_loss: f64) {
        self.good = 0;
        self.pending = if self.bad > 0 {
            self.pending.min(target)
        } else {
            target
        };
        self.bad += 1;
        if !severe && self.bad < if self.pending >= 3 { 2 } else { 3 } {
            return;
        }
        // Heavy losses look like an interruption, which no larger picture has caused.
        let video_loss = sample.video.as_ref().and_then(|video| video.lost_percent);
        let heavy = severe || voice_loss.max(video_loss.unwrap_or(0.0)) >= 20.0;
        if let Some((to, _)) = self.lift.take()
            && !heavy
        {
            let wait = MAX_WAIT.min(2 * self.lift_after(to));
            self.holds.insert(to, wait);
        }
        self.level = if severe { PAUSED - 1 } else { self.pending };
        self.bad = 0;
    }

    /// Good looks before a step up. Each one that failed doubles it.
    fn lift_after(&self, level: usize) -> u32 {
        let first = if level + 1 >= PAUSED - 2 { 3 } else { 4 };
        self.holds.get(&level).copied().unwrap_or(first)
    }

    fn pause(&mut self) {
        let again = self
            .resumed
            .is_some_and(|at| self.looks - at <= PAUSE_SERIES);
        self.pauses = if again { (self.pauses + 1).min(5) } else { 0 };
        self.level = PAUSED;
        self.lift = None;
    }

    /// Whether losses can come from too much traffic. Without round trips, all of them count.
    fn queued(&mut self, trip: Option<f64>) -> bool {
        let Some(trip) = trip else {
            return true;
        };
        self.trips.push_back(trip);
        if self.trips.len() > TRIPS {
            self.trips.pop_front();
        }
        let recent = self.trips.iter().rev().take(3).copied();
        let least = self.trips.iter().copied().fold(f64::INFINITY, f64::min);
        recent.fold(0.0, f64::max) - least >= QUEUE_MS
    }

    /// How long a voice should wait before it is played, in milliseconds, after having waited
    /// `now`. `None` leaves that to the engine: only a voice that arrives too late needs more.
    pub fn voice_buffer(&self, now: Option<u32>) -> Option<u32> {
        let (concealed, jitter) = self.voice;
        let late = concealed >= 2.0 && jitter >= 25.0;
        match self.level {
            0 => None,
            level if level >= 4 && late => Some(100),
            level if level >= 2 && late => Some(70),
            _ => now,
        }
    }
}

/// How long limits because of the network count without being repeated.
const HINT_LIFETIME: Duration = Duration::from_secs(8);
/// A tile that moves somewhere else is nowhere for a moment.
const HIDDEN_FOR: Duration = Duration::from_millis(1_500);

/// The levels up to 5, which older apps know: there, 5 is no picture at all.
fn told(level: usize) -> u8 {
    if level == PAUSED {
        5
    } else {
        level.min(4) as u8
    }
}

fn heard(level: u8, network: Option<u8>, expired: bool) -> usize {
    match network {
        Some(_) if expired => 4,
        Some(level) => usize::from(level).min(PAUSED),
        None if level == 5 => PAUSED,
        None => usize::from(level).min(PAUSED),
    }
}

/// The strictest of all limits on one member's connection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Limits {
    /// What they should know. Never what they have asked for, or it would go round in circles.
    pub hint: CallQuality,
    /// On this person's camera, and on theirs.
    pub send: usize,
    pub receive: usize,
    /// Because of the network alone, for telling people.
    pub congestion: usize,
    /// On this person's voice. A small tile does not make a voice worse.
    pub voice: usize,
}

/// Everything that is known about the way to and from one member.
#[derive(Debug)]
pub(crate) struct MemberNetwork {
    /// On the connection of these two.
    pub up: LinkQuality,
    pub down: LinkQuality,
    /// What comes from them over a call server. The way there is the same for everybody, so it
    /// is not kept here.
    pub over_server: LinkQuality,
    /// What their largest tile here needs.
    layout: usize,
    hidden: Option<Instant>,
    remote: CallQuality,
    remote_at: Option<Instant>,
    /// How badly this person's share gets to them.
    pub share: usize,
}

impl Default for MemberNetwork {
    fn default() -> Self {
        Self {
            up: LinkQuality::new(Direction::Outgoing),
            down: LinkQuality::new(Direction::Incoming),
            over_server: LinkQuality::new(Direction::Incoming),
            layout: 0,
            hidden: None,
            remote: CallQuality::default(),
            remote_at: None,
            share: 0,
        }
    }
}

impl MemberNetwork {
    /// A new connection starts from nothing. Wishes stay.
    pub fn reconnected(&mut self) {
        self.up = LinkQuality::new(Direction::Outgoing);
        self.down = LinkQuality::new(Direction::Incoming);
    }

    /// The same for the call server.
    pub fn left_server(&mut self) {
        self.over_server = LinkQuality::new(Direction::Incoming);
    }

    pub fn set_layout(&mut self, level: usize, now: Instant) {
        if level == PAUSED {
            self.hidden.get_or_insert(now);
        } else {
            self.hidden = None;
            self.layout = level;
        }
    }

    fn layout(&self, now: Instant) -> usize {
        let hidden = self.hidden.is_some_and(|since| now - since >= HIDDEN_FOR);
        if hidden { PAUSED } else { self.layout }
    }

    pub fn set_remote(&mut self, hint: CallQuality, now: Instant) {
        self.remote = hint;
        self.remote_at = Some(now);
    }

    /// What they want us to send, what they send, and how badly they get it. Audio only and
    /// hidden tiles count for as long as nothing else is heard.
    fn remote(&self, now: Instant) -> (usize, usize, usize) {
        let hint = self.remote;
        let expired = self.remote_at.is_none_or(|at| now - at >= HINT_LIFETIME);
        (
            heard(hint.receive, hint.receive_network, expired),
            heard(hint.send, hint.send_network, expired),
            heard(hint.congestion, hint.receive_network, expired),
        )
    }

    /// `server`: how well this person's upload to the call server works, if the two of them see
    /// each other through one.
    pub fn limits(&self, mode: CallMode, now: Instant, server: Option<&LinkQuality>) -> Limits {
        let wish = mode.level();
        let layout = self.layout(now);
        let (up, down) = match server {
            Some(up) => (up.level, self.over_server.level),
            None => (self.up.level, self.down.level),
        };
        let send = wish.max(up).max(self.share);
        let receive = wish.max(layout).max(down);
        let network = |level: usize, wished: bool| (level >= 5 && !wished).then_some(level as u8);
        let hint = CallQuality {
            send: told(send),
            receive: told(receive),
            congestion: told(down),
            send_network: network(send, wish == PAUSED),
            receive_network: network(receive, wish == PAUSED || layout == PAUSED),
        };
        let (they_want, they_send, their_congestion) = self.remote(now);
        Limits {
            hint,
            send: send.max(they_want),
            receive: receive.max(they_send),
            congestion: up.max(down).max(their_congestion).max(self.share),
            voice: up
                .max(their_congestion)
                .max(if mode == CallMode::Saver { 2 } else { 0 }),
        }
    }

    /// How careful a share to them should be.
    pub fn pressure(&self, now: Instant, server: Option<&LinkQuality>) -> usize {
        let up = server.unwrap_or(&self.up);
        self.remote(now).2.max(up.level).min(5)
    }
}

/// By member, up to 5.
pub(crate) type Levels = BTreeMap<ParticipantId, usize>;

/// What this person's call and share know about the connections they compete for. Each says it
/// once a second, and what is older than this does not count: neither may keep the other small
/// after it is gone.
const LEASE: Duration = Duration::from_secs(6);

#[derive(Debug, Default)]
pub(crate) struct Balance(Mutex<[Option<(Instant, Levels)>; 2]>);

#[derive(Debug, Clone, Copy)]
pub(crate) enum Side {
    Call,
    Share,
}

impl Balance {
    pub fn say(&self, side: Side, levels: Levels) {
        self.0.lock()[side as usize] = Some((Instant::now(), levels));
    }

    /// It has ended.
    pub fn fall_silent(&self, side: Side) {
        self.0.lock()[side as usize] = None;
    }

    pub fn hear(&self, side: Side) -> Option<Levels> {
        let said = self.0.lock()[side as usize].clone();
        said.filter(|(at, _)| at.elapsed() < LEASE)
            .map(|(_, levels)| levels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meter::{AudioStats, VideoStats};

    fn sample(at: i64, loss: f64, kbps: Option<f64>) -> StreamStats {
        StreamStats {
            at,
            video: Some(VideoStats::default()),
            audio: Some(AudioStats {
                lost_percent: Some(loss),
                ..Default::default()
            }),
            round_trip_ms: None,
            available_kbps: kbps,
            path: None,
            quality: Quality::Excellent,
        }
    }

    fn good(at: i64) -> StreamStats {
        sample(at, 0.0, None)
    }

    /// Losses of the picture only, and queues that build up while there are any.
    fn lossy(at: i64, loss: f64) -> StreamStats {
        let mut sample = good(at);
        if let Some(video) = &mut sample.video {
            video.lost_percent = Some(loss);
        }
        sample.round_trip_ms = Some(if loss > 0.0 { 90.0 } else { 30.0 });
        sample
    }

    fn up() -> LinkQuality {
        LinkQuality::new(Direction::Outgoing)
    }

    #[test]
    fn a_fast_link_keeps_the_full_picture() {
        let mut link = up();
        for t in 1..=80 {
            let loss = if t % 5 == 0 { 10.0 } else { 0.0 };
            let kbps = (t % 2 == 1).then_some(80.0);
            let mut sample = sample(t, loss, kbps);
            // Far away, and a camera that shows nothing new.
            sample.round_trip_ms = Some(430.0);
            if let Some(video) = &mut sample.video {
                video.frames_per_second = Some(2.0);
            }
            assert_eq!(link.observe(&sample, None), 0);
        }
        let limit = camera_limit(link.level(), 1, Some(720));
        let full = CameraLimit {
            active: true,
            kbps: 1_500,
            frames_per_second: 30,
            scale_down_by: 1.0,
        };
        assert_eq!(limit, full);
    }

    #[test]
    fn an_estimate_that_grows_from_a_low_start_limits_nothing() {
        let mut link = up();
        let estimates = [
            80, 90, 100, 120, 140, 180, 240, 320, 430, 590, 800, 1100, 1500,
        ];
        for (t, kbps) in (1..).zip(estimates) {
            assert_eq!(link.observe(&sample(t, 0.0, Some(kbps.into())), None), 0);
        }
    }

    #[test]
    fn the_estimate_of_a_narrow_link_sizes_the_cut() {
        for (kbps, level, target) in [
            (1_200.0, 0, 1_500),
            (600.0, 0, 1_500),
            (450.0, 3, 200),
            (200.0, 4, 100),
            (110.0, 5, 60),
            (80.0, 6, 35),
        ] {
            let mut link = up();
            for t in 1..=8 {
                assert_eq!(link.observe(&sample(t, 0.0, Some(kbps)), None), 0);
            }
            for t in 9..=16 {
                link.observe(&sample(t, 2.0, Some(kbps)), None);
            }
            assert_eq!(link.level(), level, "at {kbps} kbit/s");
            let limit = camera_limit(link.level(), 1, Some(120));
            assert_eq!((limit.kbps, limit.scale_down_by), (target, 1.0));
        }
    }

    #[test]
    fn losses_count_once_queues_build() {
        let mut link = up();
        let lossy = |at, trip| {
            let mut sample = sample(at, 4.0, Some(2_500.0));
            if let Some(video) = &mut sample.video {
                video.lost_percent = Some(6.0);
            }
            sample.round_trip_ms = Some(trip);
            sample
        };
        // A weak radio signal: always some losses, and round trips that stay the same.
        for t in 1..=60 {
            assert_eq!(link.observe(&lossy(t, 26.0 + (t % 3) as f64), None), 0);
        }
        for t in 61..=63 {
            link.observe(&lossy(t, 90.0), None);
        }
        assert_eq!(link.level(), 3);
    }

    #[test]
    fn it_goes_up_only_when_nothing_is_wrong_any_more() {
        let mut link = up();
        for t in 1..=2 {
            link.observe(&sample(t, 9.0, None), None);
        }
        assert_eq!(link.level(), 4);
        for t in 3..=40 {
            let mut sample = good(t);
            if let Some(video) = &mut sample.video {
                video.lost_percent = Some(4.0);
            }
            assert_eq!(link.observe(&sample, None), 4);
        }
        for t in 41..=44 {
            link.observe(&good(t), None);
        }
        assert_eq!(link.level(), 3);
    }

    #[test]
    fn a_picture_that_failed_is_tried_less_and_less_often() {
        let mut link = up();
        let mut lifts = Vec::new();
        let mut t = 0;
        // The link carries 240p, but 360p fills its queue.
        let mut step = |link: &mut LinkQuality, lifts: &mut Vec<i64>, narrow: bool| {
            t += 1;
            let congested = narrow && link.level() <= 2;
            let before = link.level();
            if link.observe(&lossy(t, if congested { 8.0 } else { 0.0 }), None) < before {
                lifts.push(t);
            }
        };
        for _ in 0..5 {
            step(&mut link, &mut lifts, false);
        }
        for _ in 0..200 {
            step(&mut link, &mut lifts, true);
        }
        assert_eq!(lifts, [11, 21, 39, 73, 139, 205]);
        for _ in 0..8 {
            step(&mut link, &mut lifts, false);
        }
        assert_eq!(link.level(), 0);
        // Once a larger picture has worked for a while, the waits begin anew.
        for _ in 0..15 {
            step(&mut link, &mut lifts, false);
        }
        lifts.clear();
        for _ in 0..8 {
            step(&mut link, &mut lifts, true);
        }
        assert_eq!(lifts, [234]);
    }

    #[test]
    fn it_also_waits_when_the_other_side_went_up() {
        let mut link = up();
        for t in 1..=5 {
            link.observe(&lossy(t, 0.0), Some(3));
        }
        for t in 6..=7 {
            link.observe(&lossy(t, 8.0), Some(2));
        }
        assert_eq!(link.level(), 3);
        let mut t = 8;
        while link.level() == 3 {
            link.observe(&lossy(t, 0.0), Some(3));
            t += 1;
        }
        assert_eq!(t - 8, 8, "looks instead of four");
    }

    #[test]
    fn bursts_do_not_count_against_a_picture() {
        let mut link = up();
        for t in 1..=27 {
            let burst = t > 5 && (t - 6) % 10 < 2;
            link.observe(&lossy(t, if burst { 30.0 } else { 0.0 }), None);
        }
        assert_eq!(link.level(), 4);
        for t in 28..=43 {
            link.observe(&lossy(t, 0.0), None);
        }
        assert_eq!(link.level(), 0);
    }

    #[test]
    fn each_pause_of_a_series_is_longer() {
        let mut link = up();
        let mut t = 0;
        let pause = |link: &mut LinkQuality, t: &mut i64| {
            while link.level() != PAUSED {
                *t += 1;
                link.observe(&sample(*t, 25.0, None), None);
            }
            let mut wait = 0;
            while link.level() == PAUSED {
                *t += 1;
                link.observe(&good(*t), None);
                wait += 1;
            }
            wait
        };
        let waits: Vec<_> = (0..7).map(|_| pause(&mut link, &mut t)).collect();
        assert_eq!(waits, [2, 4, 8, 16, 32, 64, 64]);
        for _ in 0..61 {
            t += 1;
            link.observe(&good(t), None);
        }
        assert_eq!(link.level(), 0);
        assert_eq!(pause(&mut link, &mut t), 2, "a minute later");
    }

    #[test]
    fn it_goes_down_on_lasting_trouble_and_up_in_steps_of_four_looks() {
        let mut link = up();
        assert_eq!(link.observe(&sample(1, 9.0, None), None), 0);
        assert_eq!(link.observe(&sample(1, 9.0, None), None), 0, "seen before");
        assert_eq!(link.observe(&sample(2, 9.0, None), None), 4);
        for t in 3..6 {
            assert_eq!(link.observe(&good(t), None), 4);
        }
        assert_eq!(link.observe(&good(6), None), 3);
        for t in 7..=18 {
            link.observe(&good(t), None);
        }
        assert_eq!(link.level(), 0);
    }

    #[test]
    fn a_late_voice_gets_help_at_once() {
        let mut link = LinkQuality::new(Direction::Incoming);
        let report = |at| {
            let mut sample = good(at);
            if let Some(audio) = &mut sample.audio {
                (audio.concealed_percent, audio.jitter_ms) = (Some(21.0), Some(40.0));
            }
            sample
        };
        assert_eq!(link.observe(&report(1), None), PAUSED - 1);
        assert_eq!(link.voice_buffer(None), Some(100));
        for t in 2..=4 {
            assert_eq!(link.observe(&report(t), None), PAUSED - 1);
        }
        assert_eq!(link.observe(&report(5), None), PAUSED);
        assert_eq!(link.observe(&good(6), None), PAUSED);
        assert_eq!(link.observe(&good(7), None), PAUSED - 1);
        assert_eq!(link.voice_buffer(Some(100)), Some(100), "not at once");
        for t in 8..=31 {
            link.observe(&good(t), None);
        }
        assert_eq!((link.level(), link.voice_buffer(Some(100))), (0, None));
    }

    #[test]
    fn short_bursts_never_pause_the_camera() {
        let mut link = up();
        for t in 1..=60 {
            let severe = (t - 1) % 10 < 2;
            let mut sample = if severe {
                sample(t, 26.0, Some(100.0))
            } else {
                sample(t, 0.0, Some(3_000.0))
            };
            if severe && let Some(audio) = &mut sample.audio {
                audio.concealed_percent = Some(25.0);
            }
            let limit = camera_limit(link.observe(&sample, None), 1, Some(720));
            assert!(limit.active);
            if severe {
                assert_eq!((limit.kbps, limit.frames_per_second), (35, 3));
                assert_eq!(limit.scale_down_by, 6.0);
            }
            if t % 10 == 0 {
                assert_eq!(link.level(), 4);
            }
        }
        for t in 61..=76 {
            link.observe(&good(t), None);
        }
        assert_eq!(link.level(), 0);
    }

    #[test]
    fn an_estimate_that_stays_low_after_an_emergency_holds_nothing_back() {
        let mut link = up();
        for t in 1..=8 {
            link.observe(&good(t), None);
        }
        for t in 9..=10 {
            link.observe(&sample(t, 25.0, Some(85.0)), None);
        }
        assert_eq!(link.level(), 6);
        for t in 11..=32 {
            let kbps = 80.0 + (t - 11) as f64 * 13.0;
            link.observe(&sample(t, 0.0, Some(kbps)), None);
        }
        assert_eq!(link.level(), 0);
        // The same when a limit of the other side made the estimate low.
        for t in 33..=59 {
            let kbps = 100.0 + (t - 33) as f64 * 10.0;
            assert_eq!(link.observe(&sample(t, 0.0, Some(kbps)), None), 0);
        }
        for t in 60..=61 {
            link.observe(&sample(t, 25.0, Some(80.0)), None);
        }
        assert_eq!(link.level(), 6);
    }

    fn leveled(direction: Direction, level: usize) -> LinkQuality {
        LinkQuality {
            level,
            ..LinkQuality::new(direction)
        }
    }

    fn hint(send: u8, receive: u8, congestion: u8) -> CallQuality {
        CallQuality {
            send,
            receive,
            congestion,
            ..Default::default()
        }
    }

    #[test]
    fn wishes_the_layout_and_the_network_count_separately() {
        let (mut a, mut b) = (MemberNetwork::default(), MemberNetwork::default());
        let begin = Instant::now();
        a.set_layout(PAUSED, begin);
        assert_eq!(a.limits(CallMode::Auto, begin, None).receive, 0);
        let now = begin + Duration::from_millis(1_600);
        a.set_remote(hint(0, 4, 0), now);
        let limits = a.limits(CallMode::Auto, now, None);
        assert_eq!(
            (limits.receive, limits.send, limits.congestion),
            (PAUSED, 4, 0)
        );
        assert_eq!(limits.voice, 0, "a small tile does nothing to the voice");
        assert_eq!(a.pressure(now, None), 0);
        a.up = leveled(Direction::Outgoing, 3);
        assert_eq!((a.pressure(now, None), b.pressure(now, None)), (3, 0));
        for (mode, level) in [
            (CallMode::Auto, 0),
            (CallMode::Saver, 2),
            (CallMode::Audio, PAUSED),
        ] {
            let limits = b.limits(mode, now, None);
            assert_eq!((limits.send, limits.receive), (level, level));
        }
        b.share = 3;
        let limits = b.limits(CallMode::Auto, now, None);
        assert_eq!((limits.send, limits.congestion), (3, 3));
    }

    #[test]
    fn hints_run_out_only_when_the_network_was_the_reason() {
        let (mut a, mut b) = (MemberNetwork::default(), MemberNetwork::default());
        let begin = Instant::now();
        a.set_layout(PAUSED, begin);
        let now = begin + Duration::from_secs(1);
        assert_eq!(a.layout(now), 0, "a tile that is moving");
        a.set_layout(2, now);
        a.down = leveled(Direction::Incoming, 5);
        a.up = leveled(Direction::Outgoing, 6);
        b.set_remote(a.limits(CallMode::Auto, now, None).hint, now);
        assert_eq!(b.remote(now), (5, 6, 5));
        a.down = leveled(Direction::Incoming, PAUSED);
        a.up = leveled(Direction::Outgoing, PAUSED);
        let emergency = a.limits(CallMode::Auto, now, None).hint;
        let expected = CallQuality {
            send_network: Some(7),
            receive_network: Some(7),
            ..hint(5, 5, 5)
        };
        assert_eq!(emergency, expected);
        b.set_remote(emergency, now);
        assert_eq!(b.remote(now).0, PAUSED);
        assert_eq!((a.pressure(now, None), b.pressure(now, None)), (5, 5));
        let later = now + Duration::from_secs(9);
        assert_eq!(b.remote(later), (4, 4, 4));
        // Audio only counts for as long as nothing else is heard.
        b.set_remote(a.limits(CallMode::Audio, later, None).hint, later);
        let much_later = later + Duration::from_secs(13);
        let (they_want, they_send, _) = b.remote(much_later);
        assert_eq!((they_want, they_send), (PAUSED, PAUSED));
        assert_eq!(a.layout(much_later), 2);
    }

    #[test]
    fn hints_from_other_versions() {
        assert_eq!(heard(0, None, true), 0);
        assert_eq!(heard(3, None, true), 3);
        assert_eq!(heard(5, None, true), PAUSED);
        assert_eq!(heard(5, Some(6), false), 6);
        assert_eq!(heard(5, Some(6), true), 4);
        assert_eq!(heard(5, Some(99), false), PAUSED);
    }

    #[test]
    fn small_tiles_need_less_and_hidden_ones_nothing() {
        assert_eq!(wanted_level(384.0, 216.0, true, 1.0), 0);
        assert_eq!(wanted_level(320.0, 180.0, false, 1.0), 4);
        assert_eq!(wanted_level(320.0, 180.0, false, 2.0), 2);
        assert_eq!(wanted_level(320.0, 180.0, false, 3.0), 2);
        assert_eq!(wanted_level(0.0, 0.0, false, 1.0), PAUSED);
    }

    #[test]
    fn more_people_get_smaller_pictures() {
        let limit = |others| {
            let limit = camera_limit(0, others, Some(720));
            (limit.kbps, limit.frames_per_second, limit.scale_down_by)
        };
        assert_eq!(limit(1), (1_500, 30, 1.0));
        assert_eq!(limit(2), (1_000, 30, 1.0));
        assert_eq!(limit(4), (600, 30, 1.5));
        assert_eq!(limit(7), (350, 24, 2.0));
        assert_eq!(camera_limit(2, 1, Some(720)).scale_down_by, 2.0);
    }

    #[tokio::test(start_paused = true)]
    async fn nobody_is_held_back_by_what_has_ended() {
        let balance = Balance::default();
        let id = ParticipantId::parse("aaaaaaaaaaaaaaaa").expect("an id");
        assert_eq!(balance.hear(Side::Call), None);
        balance.say(Side::Call, Levels::from([(id.clone(), 5)]));
        assert_eq!(balance.hear(Side::Share), None);
        let heard = balance.hear(Side::Call).expect("just said");
        assert_eq!(heard.get(&id), Some(&5));
        tokio::time::advance(Duration::from_secs(7)).await;
        assert_eq!(balance.hear(Side::Call), None, "too long ago");
        balance.say(Side::Call, Levels::new());
        balance.fall_silent(Side::Call);
        assert_eq!(balance.hear(Side::Call), None);
    }
}
