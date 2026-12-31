//! The microphones and the speakers: which ones there are, which of them are used, and what
//! happens when one of them comes or goes.
//!
//! The engine opens a device once. When that is gone it falls silent, and when a better one
//! arrives it stays with the old one. So this looks every now and then, and has the right one
//! opened.

use parking_lot::Mutex;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Weak};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicrophoneInfo {
    /// Stays the same when the microphone is plugged in again.
    pub id: String,
    /// As the system names it, for people.
    pub name: String,
}

/// Speakers, headphones, or anything else that sound comes out of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeakerInfo {
    /// Stays the same when they are plugged in again.
    pub id: String,
    /// As the system names them, for people.
    pub name: String,
}

/// What the computer has at the moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Connected {
    pub microphones: Vec<MicrophoneInfo>,
    /// The `id` of the one that the system prefers.
    pub default: Option<String>,
    pub speakers: Vec<SpeakerInfo>,
    /// The `id` of those that the system prefers.
    pub default_speaker: Option<String>,
}

impl Connected {
    fn find(&self, id: Option<&String>) -> Option<&MicrophoneInfo> {
        self.microphones.iter().find(|m| Some(&m.id) == id)
    }

    fn find_speaker(&self, id: Option<&String>) -> Option<&SpeakerInfo> {
        self.speakers.iter().find(|s| Some(&s.id) == id)
    }
}

/// The system's sound devices, or what stands for them.
pub(crate) trait SoundSystem: Send + 'static {
    /// Before the first and after the last use. Returns whether there are any devices.
    fn open(&self) -> bool;
    fn close(&self);
    fn connected(&self) -> Connected;
    /// Records from this microphone and from no other one. `None` stops.
    fn record(&self, microphone: Option<&MicrophoneInfo>);
    fn is_recording(&self) -> bool;
    /// Plays through these speakers and through no others, also when it did already: they are
    /// opened again. Returns whether they work. `None`: nothing is heard.
    fn play(&self, speaker: Option<&SpeakerInfo>) -> bool;
    /// False when the speakers that worked have stopped, although they may still be there: Windows
    /// ends everything that plays when somebody changes how they are used.
    fn is_playing(&self) -> bool;
}

struct Desk {
    system: Box<dyn SoundSystem>,
    connected: Connected,
    /// What the person wants to speak into. It may be away: then the system's choice is used,
    /// until it is back.
    chosen: Option<String>,
    /// The same for what they want to listen to.
    chosen_speaker: Option<String>,
    /// How many use the devices, and how many of them the microphone.
    users: usize,
    recorders: usize,
    in_use: Option<MicrophoneInfo>,
    speaker_in_use: Option<SpeakerInfo>,
    follower: Option<Sender<()>>,
}

impl Desk {
    /// Plays through the speakers that are right now. When neither the person's nor the system's
    /// work, nothing is heard: a voice must not come out of something that nobody expects.
    fn settle_speakers(&mut self) {
        let known = &self.connected;
        let default = known.find_speaker(known.default_speaker.as_ref());
        let mut found: Vec<_> = known
            .find_speaker(self.chosen_speaker.as_ref())
            .into_iter()
            .chain(default.or(known.speakers.first()))
            .cloned()
            .collect();
        found.dedup();
        self.speaker_in_use = found.into_iter().find(|speaker| {
            let works = self.system.play(Some(speaker));
            if !works {
                // Another program may have them for itself.
                tracing::warn!("the speakers could not be opened");
            }
            works
        });
        if self.speaker_in_use.is_none() {
            self.system.play(None);
        }
    }

    /// Records from the microphone that is right now, or from none.
    fn settle(&mut self) {
        let found = if self.recorders > 0 {
            let chosen = self.connected.find(self.chosen.as_ref());
            let default = self.connected.find(self.connected.default.as_ref());
            let first = chosen.into_iter().chain(default);
            let mut found = Vec::new();
            for microphone in first.chain(&self.connected.microphones) {
                if !found.contains(microphone) {
                    found.push(microphone.clone());
                }
            }
            found
        } else {
            Vec::new()
        };
        if found.is_empty() {
            if self.in_use.take().is_some() || self.system.is_recording() {
                self.system.record(None);
            }
            return;
        }
        for microphone in found {
            if self.in_use.as_ref() == Some(&microphone) && self.system.is_recording() {
                return;
            }
            self.system.record(Some(&microphone));
            if self.system.is_recording() {
                self.in_use = Some(microphone);
                return;
            }
            // Another program may have it for itself.
            tracing::warn!("a microphone could not be opened");
        }
        self.in_use = None;
        self.system.record(None);
    }

    fn look(&mut self) {
        let now = self.system.connected();
        let speakers = now.speakers != self.connected.speakers
            || now.default_speaker != self.connected.default_speaker;
        let changed = now != self.connected;
        if changed {
            tracing::info!(
                microphones = now.microphones.len(),
                speakers = now.speakers.len(),
                "the sound devices changed"
            );
        }
        self.connected = now;
        // Also when the ones in use are still there: the engine knows them by their place in the
        // list, and they may have another one now. Those that refused are left alone.
        if speakers || (self.speaker_in_use.is_some() && !self.system.is_playing()) {
            self.settle_speakers();
        }
        // Without a change, one that refused is left alone, and one that stopped is not.
        if changed || (self.in_use.is_some() && !self.system.is_recording()) {
            self.settle();
        }
    }
}

/// One per engine.
pub(crate) struct Sound {
    desk: Mutex<Desk>,
    /// How often to look. Long enough to cost nothing, short enough not to miss a sentence.
    pause: Duration,
}

impl Sound {
    pub fn new(system: impl SoundSystem, pause: Duration) -> Arc<Self> {
        Arc::new(Self {
            desk: Mutex::new(Desk {
                system: Box::new(system),
                connected: Connected::default(),
                chosen: None,
                chosen_speaker: None,
                users: 0,
                recorders: 0,
                in_use: None,
                speaker_in_use: None,
                follower: None,
            }),
            pause,
        })
    }

    /// Opens the speakers, and lets a microphone be opened, for as long as the guard lives.
    pub fn open(self: &Arc<Self>) -> SoundGuard {
        let mut desk = self.desk.lock();
        let open = desk.users > 0 || desk.system.open();
        if open {
            desk.users += 1;
            if desk.users == 1 {
                desk.connected = desk.system.connected();
                desk.settle_speakers();
                desk.follower = follow(Arc::downgrade(self), self.pause);
            }
        }
        SoundGuard {
            sound: open.then(|| self.clone()),
        }
    }

    /// What is known since the last look.
    pub fn microphones(&self) -> Vec<MicrophoneInfo> {
        self.desk.lock().connected.microphones.clone()
    }

    pub fn default_microphone(&self) -> Option<MicrophoneInfo> {
        let desk = self.desk.lock();
        desk.connected
            .find(desk.connected.default.as_ref())
            .cloned()
    }

    pub fn speakers(&self) -> Vec<SpeakerInfo> {
        self.desk.lock().connected.speakers.clone()
    }

    pub fn default_speaker(&self) -> Option<SpeakerInfo> {
        let connected = &self.desk.lock().connected;
        connected
            .find_speaker(connected.default_speaker.as_ref())
            .cloned()
    }

    /// `None` leaves it to the system. Interrupts what is heard for a moment.
    pub fn choose_speaker(&self, id: Option<String>) {
        let mut desk = self.desk.lock();
        let default = desk.connected.default_speaker.as_ref();
        let in_use = desk.speaker_in_use.as_ref().map(|s| &s.id);
        // The same ones again are tried again when they are not in use: they may have refused.
        let settled = desk.chosen_speaker == id && in_use == id.as_ref().or(default);
        desk.chosen_speaker = id;
        if desk.users > 0 && !settled {
            desk.settle_speakers();
        }
    }

    pub fn speaker_in_use(&self) -> Option<SpeakerInfo> {
        self.desk.lock().speaker_in_use.clone()
    }

    /// `None` leaves it to the system. Takes a moment while recording.
    pub fn choose(&self, id: Option<String>) {
        let mut desk = self.desk.lock();
        if desk.chosen != id {
            desk.chosen = id;
            desk.settle();
        }
    }

    pub fn in_use(&self) -> Option<MicrophoneInfo> {
        self.desk.lock().in_use.clone()
    }

    pub fn is_recording(&self) -> bool {
        let desk = self.desk.lock();
        desk.in_use.is_some() && desk.system.is_recording()
    }

    pub fn reopen_speakers(&self) {
        self.desk.lock().settle_speakers();
    }

    pub fn record(self: &Arc<Self>) -> RecordingGuard {
        let open = self.open();
        let mut desk = self.desk.lock();
        desk.recorders += 1;
        desk.settle();
        RecordingGuard { open }
    }

    pub fn look(&self) {
        self.desk.lock().look();
    }
}

/// Looks for changes until the sender is dropped.
fn follow(sound: Weak<Sound>, pause: Duration) -> Option<Sender<()>> {
    let (alive, gone) = channel();
    let thread = std::thread::Builder::new().name("vibe-sound-devices".into());
    let started = thread.spawn(move || {
        while gone.recv_timeout(pause) == Err(RecvTimeoutError::Timeout) {
            match sound.upgrade() {
                Some(sound) => sound.look(),
                None => return,
            }
        }
    });
    if let Err(error) = &started {
        tracing::warn!(kind = %error.kind(), "changes of sound devices go unnoticed");
    }
    started.is_ok().then_some(alive)
}

/// Keeps the sound devices available. They are released with the last one.
pub(crate) struct SoundGuard {
    /// `None` when there are none.
    sound: Option<Arc<Sound>>,
}

impl Drop for SoundGuard {
    fn drop(&mut self) {
        if let Some(sound) = &self.sound {
            let mut desk = sound.desk.lock();
            desk.users -= 1;
            if desk.users == 0 {
                desk.follower = None;
                desk.speaker_in_use = None;
                desk.system.close();
            }
        }
    }
}

/// Keeps a microphone open.
pub(crate) struct RecordingGuard {
    open: SoundGuard,
}

impl Drop for RecordingGuard {
    fn drop(&mut self) {
        if let Some(sound) = &self.open.sound {
            let mut desk = sound.desk.lock();
            desk.recorders -= 1;
            desk.settle();
        }
    }
}

/// For an engine that has no devices.
pub(crate) struct Nothing;

impl SoundSystem for Nothing {
    fn open(&self) -> bool {
        false
    }
    fn close(&self) {}
    fn connected(&self) -> Connected {
        Connected::default()
    }
    fn record(&self, _microphone: Option<&MicrophoneInfo>) {}
    fn is_recording(&self) -> bool {
        false
    }
    fn play(&self, _speaker: Option<&SpeakerInfo>) -> bool {
        false
    }
    fn is_playing(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Table {
        plugged: Vec<&'static str>,
        speakers: Vec<&'static str>,
        refuses: Option<&'static str>,
        recording: Option<String>,
        playing: bool,
        log: Vec<String>,
    }

    type Shared = Arc<Mutex<Table>>;

    impl SoundSystem for Shared {
        fn open(&self) -> bool {
            self.lock().log.push("open".into());
            true
        }

        fn close(&self) {
            self.lock().log.push("close".into());
        }

        /// The first one is the system's choice.
        fn connected(&self) -> Connected {
            let table = self.lock();
            let info = |name: &&str| MicrophoneInfo {
                id: (*name).into(),
                name: format!("The {name}"),
            };
            let speaker = |name: &&str| SpeakerInfo {
                id: (*name).into(),
                name: format!("The {name}"),
            };
            Connected {
                microphones: table.plugged.iter().map(info).collect(),
                default: table.plugged.first().map(|&name| name.into()),
                speakers: table.speakers.iter().map(speaker).collect(),
                default_speaker: table.speakers.first().map(|&name| name.into()),
            }
        }

        fn record(&self, microphone: Option<&MicrophoneInfo>) {
            let mut table = self.lock();
            let name = microphone.map(|m| m.id.clone());
            table
                .log
                .push(format!("record {}", name.as_deref().unwrap_or("nothing")));
            table.recording = name.filter(|name| table.refuses != Some(name));
        }

        fn is_recording(&self) -> bool {
            let table = self.lock();
            let recording = table.recording.as_deref();
            recording.is_some_and(|name| table.plugged.contains(&name))
        }

        fn play(&self, speaker: Option<&SpeakerInfo>) -> bool {
            let mut table = self.lock();
            let name = speaker.map_or("nothing", |s| s.id.as_str());
            table.log.push(format!("play {name}"));
            let works = table.refuses != Some(name);
            table.playing = works && speaker.is_some();
            works
        }

        fn is_playing(&self) -> bool {
            self.lock().playing
        }
    }

    fn table(plugged: &[&'static str]) -> (Shared, Arc<Sound>) {
        let table: Shared = Arc::default();
        table.lock().plugged = plugged.to_vec();
        // The tests look by themselves.
        let sound = Sound::new(table.clone(), Duration::from_secs(3_600));
        (table, sound)
    }

    fn log(table: &Shared) -> Vec<String> {
        std::mem::take(&mut table.lock().log)
    }

    fn uses(sound: &Sound) -> Option<String> {
        sound.in_use().map(|m| m.id)
    }

    fn plays(sound: &Sound) -> Option<String> {
        sound.speaker_in_use().map(|s| s.id)
    }

    #[test]
    fn nothing_is_touched_while_nothing_changes() {
        let (table, sound) = table(&["laptop"]);
        table.lock().speakers = vec!["laptop"];
        let recording = sound.record();
        assert_eq!(log(&table), ["open", "play laptop", "record laptop"]);
        sound.look();
        sound.look();
        assert!(log(&table).is_empty());

        drop(recording);
        assert_eq!(log(&table), ["record nothing", "close"]);
        assert_eq!((uses(&sound), plays(&sound)), (None, None));
    }

    #[test]
    fn sound_comes_out_of_the_chosen_speakers_whenever_they_are_there() {
        let (table, sound) = table(&[]);
        table.lock().speakers = vec!["laptop", "monitor", "headset"];
        sound.choose_speaker(Some("headset".into()));
        assert!(log(&table).is_empty(), "nothing is opened for a choice");
        let open = sound.open();
        assert_eq!(log(&table), ["open", "play headset"]);
        sound.choose_speaker(Some("headset".into()));
        assert!(log(&table).is_empty(), "no gap for nothing");

        // Away, the system's are used, and not just any.
        table.lock().speakers = vec!["laptop", "monitor"];
        sound.look();
        assert_eq!(plays(&sound).as_deref(), Some("laptop"));
        table.lock().speakers = vec!["laptop", "headset", "monitor"];
        sound.look();
        assert_eq!(plays(&sound).as_deref(), Some("headset"));

        // Left to the system, its choice is followed.
        sound.choose_speaker(None);
        assert_eq!(plays(&sound).as_deref(), Some("laptop"));
        table.lock().speakers = vec!["monitor", "headset", "laptop"];
        sound.look();
        assert_eq!(plays(&sound).as_deref(), Some("monitor"));
        drop(open);
        assert_eq!(plays(&sound), None);
    }

    #[test]
    fn speakers_that_refuse_are_replaced_by_the_systems_only() {
        let (table, sound) = table(&[]);
        table.lock().speakers = vec!["laptop", "monitor", "headset"];
        table.lock().refuses = Some("headset");
        let _open = sound.open();
        log(&table);
        sound.choose_speaker(Some("headset".into()));
        assert_eq!(log(&table), ["play headset", "play laptop"]);
        assert_eq!(plays(&sound).as_deref(), Some("laptop"));
        table.lock().refuses = None;
        sound.choose_speaker(Some("headset".into()));
        assert_eq!(log(&table), ["play headset"], "asked again, they work");

        // Not out of the monitor, where nobody expects it.
        table.lock().refuses = Some("laptop");
        sound.choose_speaker(None);
        assert_eq!(log(&table), ["play laptop", "play nothing"]);
        assert_eq!(plays(&sound), None);
        sound.look();
        assert!(log(&table).is_empty(), "not asked again and again");

        // The person can ask again, or take others.
        sound.choose_speaker(None);
        assert_eq!(log(&table), ["play laptop", "play nothing"]);
        sound.choose_speaker(Some("monitor".into()));
        assert_eq!(plays(&sound).as_deref(), Some("monitor"));
    }

    #[test]
    fn speakers_that_stop_are_opened_again() {
        let (table, sound) = table(&[]);
        table.lock().speakers = vec!["laptop", "headset"];
        sound.choose_speaker(Some("headset".into()));
        let _open = sound.open();
        log(&table);
        table.lock().playing = false;
        sound.look();
        assert_eq!(log(&table), ["play headset"]);
        sound.look();
        assert!(log(&table).is_empty(), "they play");

        table.lock().playing = false;
        table.lock().refuses = Some("headset");
        sound.look();
        assert_eq!(log(&table), ["play headset", "play laptop"]);
        table.lock().playing = false;
        table.lock().refuses = Some("laptop");
        table.lock().speakers = vec!["laptop"];
        sound.look();
        assert_eq!(plays(&sound), None);
        log(&table);
        sound.look();
        assert!(log(&table).is_empty(), "not asked again and again");
    }

    #[test]
    fn without_any_speakers_it_waits_for_some() {
        let (table, sound) = table(&["laptop"]);
        let _recording = sound.record();
        assert_eq!(plays(&sound), None);
        table.lock().speakers = vec!["headset"];
        log(&table);
        sound.look();
        assert_eq!(log(&table), ["play headset"], "the microphone goes on");
    }

    #[test]
    fn a_lost_microphone_is_replaced_and_used_again_when_it_is_back() {
        let (table, sound) = table(&["laptop", "headset"]);
        sound.choose(Some("headset".into()));
        let _recording = sound.record();
        assert_eq!(uses(&sound).as_deref(), Some("headset"));

        table.lock().plugged = vec!["laptop"];
        sound.look();
        assert_eq!(uses(&sound).as_deref(), Some("laptop"));
        table.lock().plugged = vec!["laptop", "headset"];
        sound.look();
        assert_eq!(uses(&sound).as_deref(), Some("headset"));

        // And with none at all.
        table.lock().plugged = vec![];
        sound.look();
        assert!(!sound.is_recording());
        assert_eq!(uses(&sound), None);
        table.lock().plugged = vec!["laptop"];
        sound.look();
        assert!(sound.is_recording());
    }

    #[test]
    fn without_a_choice_the_systems_one_is_followed() {
        let (table, sound) = table(&["laptop", "headset"]);
        let _recording = sound.record();
        table.lock().plugged = vec!["headset", "laptop"];
        sound.look();
        assert_eq!(uses(&sound).as_deref(), Some("headset"));

        // Something else that is plugged in does not interrupt anybody.
        log(&table);
        sound.choose(Some("headset".into()));
        table.lock().plugged = vec!["laptop", "headset", "camera"];
        sound.look();
        assert!(log(&table).is_empty());
    }

    #[test]
    fn a_microphone_that_is_off_stays_off() {
        let (table, sound) = table(&["laptop"]);
        let _open = sound.open();
        log(&table);
        table.lock().plugged = vec!["headset"];
        table.lock().speakers = vec!["headset"];
        sound.look();
        sound.choose(Some("headset".into()));
        assert_eq!(log(&table), ["play headset"]);

        // Lost, then the call was left, then plugged in again.
        let recording = sound.record();
        table.lock().plugged = vec![];
        sound.look();
        drop(recording);
        table.lock().plugged = vec!["headset"];
        log(&table);
        sound.look();
        assert!(log(&table).is_empty());
        assert!(!sound.is_recording());
    }

    #[test]
    fn one_that_refuses_is_not_asked_again_and_again() {
        let (table, sound) = table(&["laptop", "headset"]);
        table.lock().refuses = Some("headset");
        sound.choose(Some("headset".into()));
        let recording = sound.record();
        assert_eq!(uses(&sound).as_deref(), Some("laptop"));
        drop(recording);

        table.lock().refuses = Some("laptop");
        sound.choose(None);
        let _recording = sound.record();
        assert_eq!(uses(&sound).as_deref(), Some("headset"), "any other one");
        table.lock().plugged = vec!["laptop"];
        sound.look();
        assert_eq!(uses(&sound), None);
        log(&table);
        sound.look();
        sound.look();
        assert!(log(&table).is_empty());

        // One that stops by itself is started again.
        table.lock().refuses = None;
        table.lock().plugged = vec!["headset"];
        sound.look();
        table.lock().recording = None;
        sound.look();
        assert!(sound.is_recording());
    }

    #[test]
    fn everybody_shares_the_devices() {
        let (table, sound) = table(&["laptop"]);
        let film = sound.open();
        let (preview, call) = (sound.record(), sound.record());
        drop(preview);
        assert!(sound.is_recording(), "the call goes on");
        drop(call);
        assert!(!sound.is_recording());
        let whole = ["open", "play nothing", "record laptop", "record nothing"];
        assert_eq!(log(&table), whole);
        drop(film);
        assert_eq!(log(&table), ["close"]);
    }
}
