//! What comes from the others, over whichever way. While a call moves, somebody can come over
//! two ways at once, but is only ever seen and heard over one.

use super::SPEAKING;
use crate::network::LinkQuality;
use crate::sink::{AudioListener, Pump, VideoSink};
use libwebrtc::audio_track::RtcAudioTrack;
use libwebrtc::rtp_receiver::RtpReceiver;
use libwebrtc::video_track::RtcVideoTrack;
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;
use tokio::time::Instant;
use vibe_render::Frame;

/// How long the picture may take after the voice before somebody counts as reached without it.
const PATIENCE: Duration = Duration::from_secs(5);

/// How somebody is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Route {
    /// Over a connection of the two.
    Direct,
    /// Over the call server.
    Server,
}

impl Route {
    pub fn other(self) -> Self {
        match self {
            Self::Direct => Self::Server,
            Self::Server => Self::Direct,
        }
    }
}

/// The way to use: the one that the call wants, once it works. Until then what works, or else
/// what there was.
pub(super) fn pick(wanted: Route, now: Route, works: impl Fn(Route) -> bool) -> Route {
    let candidates = [wanted, wanted.other()];
    candidates.into_iter().find(|r| works(*r)).unwrap_or(now)
}

/// A member's pictures, on their way to where they are shown. Only while the camera is on: the
/// track goes on after that, and its last picture would stay on the screen, or come back for a
/// moment when the camera does.
pub(super) struct Face {
    sink: Arc<dyn VideoSink>,
    shown: Mutex<(bool, Route)>,
}

impl Face {
    pub fn new(sink: Arc<dyn VideoSink>, route: Route) -> Arc<Self> {
        Arc::new(Self {
            sink,
            shown: Mutex::new((false, route)),
        })
    }

    pub fn turn(&self, on: bool) {
        let mut shown = self.shown.lock();
        if shown.0 && !on {
            self.sink.clear();
        }
        shown.0 = on;
    }

    /// The last picture stays until one comes this way.
    pub fn follow(&self, route: Route) {
        self.shown.lock().1 = route;
    }

    pub fn clear(&self) {
        let _shown = self.shown.lock();
        self.sink.clear();
    }

    fn frame(&self, route: Route, frame: Box<dyn Frame>) {
        // Held meanwhile, so that no picture can arrive after `clear`.
        let shown = self.shown.lock();
        if *shown == (true, route) {
            self.sink.frame(frame);
        }
    }
}

/// The end of one way at a member's face.
struct Door {
    face: Arc<Face>,
    route: Route,
    seen: Arc<AtomicBool>,
}

impl VideoSink for Door {
    fn frame(&self, frame: Box<dyn Frame>) {
        self.seen.store(true, Ordering::Relaxed);
        self.face.frame(self.route, frame);
    }

    fn clear(&self) {}
}

struct Voice {
    track: RtcAudioTrack,
    receiver: Option<RtpReceiver>,
    _pumps: Vec<Pump>,
}

/// What comes from a member over one way.
pub(super) struct Arrival {
    route: Route,
    face: Arc<Face>,
    playing: Arc<AtomicBool>,
    voice: Option<Voice>,
    picture: Option<Pump>,
    /// How long the voice was last told to wait.
    waits: Option<u32>,
    /// Whether any sound has come yet, and any picture.
    heard: bool,
    seen: Arc<AtomicBool>,
    /// Since when only the picture is missing.
    since: Option<Instant>,
}

impl Arrival {
    pub fn new(route: Route, face: Arc<Face>, playing: bool) -> Self {
        Self {
            route,
            face,
            playing: Arc::new(AtomicBool::new(playing)),
            voice: None,
            picture: None,
            waits: None,
            heard: false,
            seen: Arc::default(),
            since: None,
        }
    }

    pub fn set_picture(&mut self, track: Option<RtcVideoTrack>) {
        self.picture = None; // Nothing of the old one may count for the new one.
        self.seen = Arc::default();
        self.picture = track.map(|track| {
            let door = Door {
                face: self.face.clone(),
                route: self.route,
                seen: self.seen.clone(),
            };
            Pump::video(track, Arc::new(door))
        });
    }

    /// `listeners` hear it for as long as it plays.
    pub fn set_voice(
        &mut self,
        voice: Option<(RtcAudioTrack, Option<RtpReceiver>)>,
        listeners: Vec<AudioListener>,
    ) {
        self.heard = false;
        self.waits = None;
        self.voice = voice.map(|(track, receiver)| {
            track.set_volume(volume(self.playing.load(Ordering::Relaxed)));
            let listen = |listener: AudioListener| {
                let playing = self.playing.clone();
                let listener: AudioListener = Arc::new(move |samples, channels| {
                    if playing.load(Ordering::Relaxed) {
                        listener(samples, channels);
                    }
                });
                Pump::audio(track.clone(), 1, listener)
            };
            Voice {
                _pumps: listeners.into_iter().map(listen).collect(),
                receiver,
                track,
            }
        });
    }

    pub fn play(&self, on: bool) {
        if self.playing.swap(on, Ordering::Relaxed) != on
            && let Some(voice) = &self.voice
        {
            voice.track.set_volume(volume(on));
        }
    }

    /// Lets a voice that arrives late wait a little longer.
    pub fn wait_for_late(&mut self, quality: &LinkQuality) {
        let wait = quality.voice_buffer(self.waits);
        if wait != self.waits
            && let Some(receiver) = self.voice.as_ref().and_then(|v| v.receiver.as_ref())
        {
            let wait = wait.map(|ms| Duration::from_millis(ms.into()));
            receiver.set_minimum_delay(wait);
        }
        self.waits = wait;
    }

    pub fn has_voice(&self) -> bool {
        self.voice.is_some()
    }

    pub fn has_been_heard(&self) -> bool {
        self.heard
    }

    pub fn was_heard(&mut self) {
        self.heard = true;
    }

    /// Whether they can be reached this way: everything that is on now has begun to come.
    pub fn is_complete(&mut self, voice: bool, picture: bool, now: Instant) -> bool {
        if voice && !self.heard {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(now);
        !picture || self.seen.load(Ordering::Relaxed) || now - since >= PATIENCE
    }
}

fn volume(on: bool) -> f64 {
    if on { 1.0 } else { 0.0 }
}

/// How loud somebody was since the last look.
#[derive(Default)]
pub(super) struct Loudness(Arc<AtomicU32>);

impl Loudness {
    pub fn listener(&self) -> AudioListener {
        let loudest = self.0.clone();
        Arc::new(move |samples, _| {
            let peak = samples.iter().map(|s| u32::from(s.unsigned_abs())).max();
            loudest.fetch_max(peak.unwrap_or(0), Ordering::Relaxed);
        })
    }

    pub fn is_speaking(&self) -> bool {
        self.0.swap(0, Ordering::Relaxed) > SPEAKING
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_that_works_is_kept_until_the_wanted_one_does() {
        use Route::{Direct, Server};
        let (only_direct, both) = (|r| r == Direct, |_| true);
        assert_eq!(pick(Server, Direct, only_direct), Direct);
        assert_eq!(pick(Server, Direct, both), Server);
        assert_eq!(pick(Direct, Server, both), Direct);
        assert_eq!(pick(Direct, Server, |r| r == Server), Server);
        // Nothing works now: no reason to change anything.
        assert_eq!(pick(Server, Direct, |_| false), Direct);
        assert_eq!(pick(Server, Server, |_| false), Server);
    }

    #[test]
    fn a_picture_comes_only_the_chosen_way() {
        #[derive(Default)]
        struct Counts([AtomicU32; 2]);
        impl VideoSink for Counts {
            fn frame(&self, _: Box<dyn Frame>) {
                self.0[0].fetch_add(1, Ordering::Relaxed);
            }
            fn clear(&self) {
                self.0[1].fetch_add(1, Ordering::Relaxed);
            }
        }
        struct Blank;
        impl Frame for Blank {
            fn with_picture(&self, _: &mut dyn FnMut(vibe_render::Picture<'_>)) {}
        }
        let counts = Arc::new(Counts::default());
        let face = Face::new(counts.clone(), Route::Direct);
        let door = |route| Door {
            face: face.clone(),
            route,
            seen: Arc::default(),
        };
        let (direct, server) = (door(Route::Direct), door(Route::Server));
        let shown = || counts.0.each_ref().map(|c| c.load(Ordering::Relaxed));
        direct.frame(Box::new(Blank));
        assert_eq!(shown(), [0, 0], "the camera is off");
        face.turn(true);
        direct.frame(Box::new(Blank));
        server.frame(Box::new(Blank));
        assert_eq!(shown(), [1, 0]);
        assert!(server.seen.load(Ordering::Relaxed), "but noticed");
        face.follow(Route::Server);
        assert_eq!(shown(), [1, 0], "the last picture stays");
        direct.frame(Box::new(Blank));
        server.frame(Box::new(Blank));
        assert_eq!(shown(), [2, 0]);
        face.turn(false);
        server.frame(Box::new(Blank));
        assert_eq!(shown(), [2, 1]);
    }

    #[test]
    fn somebody_is_there_when_what_is_on_comes() {
        struct Nowhere;
        impl VideoSink for Nowhere {
            fn frame(&self, _: Box<dyn Frame>) {}
            fn clear(&self) {}
        }
        let face = Face::new(Arc::new(Nowhere), Route::Direct);
        let mut arrival = Arrival::new(Route::Server, face, false);
        let begin = Instant::now();
        let after = |seconds| begin + Duration::from_secs(seconds);
        assert!(arrival.is_complete(false, false, begin), "both are off");
        assert!(!arrival.is_complete(true, false, after(60)));
        arrival.was_heard();
        assert!(arrival.is_complete(true, false, after(61)));
        let mut arrival = Arrival {
            since: None,
            ..arrival
        };
        assert!(!arrival.is_complete(true, true, after(62)));
        assert!(!arrival.is_complete(true, true, after(66)));
        assert!(
            arrival.is_complete(true, true, after(67)),
            "voices count more"
        );
        let mut arrival = Arrival {
            since: None,
            ..arrival
        };
        arrival.seen.store(true, Ordering::Relaxed);
        assert!(arrival.is_complete(true, true, after(68)));
    }
}
