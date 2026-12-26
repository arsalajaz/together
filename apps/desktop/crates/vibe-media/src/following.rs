//! Follows the system when headphones or a microphone come or go.
//!
//! The engine opens the default devices once. When they are gone it falls silent, and when
//! better ones arrive it stays with the old ones. So this looks every now and then, and has them
//! opened again.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

/// Long enough to cost nothing, short enough not to miss a sentence.
const PAUSE: Duration = Duration::from_secs(2);

/// The sound devices, as this needs them.
pub(crate) trait SoundSystem: Send + 'static {
    /// The names of what is connected. Changes with the default devices too.
    fn connected(&self) -> Vec<String>;
    /// The microphone may be used, and is in use.
    fn is_recording(&self) -> bool;
    fn may_record(&self) -> bool;
    fn reopen_speakers(&self);
    fn reopen_microphone(&self);
}

/// Runs until it is dropped.
pub(crate) struct Following {
    _alive: Sender<()>,
}

impl Following {
    pub fn start(system: impl SoundSystem) -> Self {
        let (alive, gone) = channel();
        let look = Look::new(system);
        let thread = std::thread::Builder::new().name("vibe-sound-devices".into());
        if let Err(error) = thread.spawn(move || follow(look, &gone)) {
            tracing::warn!(kind = %error.kind(), "changes of sound devices go unnoticed");
        }
        Self { _alive: alive }
    }
}

fn follow(mut look: Look<impl SoundSystem>, gone: &Receiver<()>) {
    while gone.recv_timeout(PAUSE) == Err(RecvTimeoutError::Timeout) {
        look.again();
    }
}

struct Look<S> {
    system: S,
    known: Vec<String>,
    /// The microphone in use was lost, and there is no other one yet.
    waiting: bool,
}

impl<S: SoundSystem> Look<S> {
    fn new(system: S) -> Self {
        Self {
            known: system.connected(),
            waiting: false,
            system,
        }
    }

    fn again(&mut self) {
        let now = self.system.connected();
        // Only a microphone that was in use is opened again: never one that was off.
        let recording = self.system.may_record() && (self.waiting || self.system.is_recording());
        if now == self.known {
            self.waiting &= recording;
            return;
        }
        self.known = now;
        tracing::info!(count = self.known.len(), "the sound devices changed");
        self.system.reopen_speakers();
        if recording {
            self.system.reopen_microphone();
        }
        self.waiting = recording && !self.system.is_recording();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use parking_lot::Mutex;
    use std::sync::Arc;

    #[derive(Default)]
    struct Desk {
        connected: Vec<&'static str>,
        may_record: bool,
        recording: bool,
        opened: Vec<&'static str>,
    }

    impl SoundSystem for Arc<Mutex<Desk>> {
        fn connected(&self) -> Vec<String> {
            self.lock()
                .connected
                .iter()
                .map(|&n| n.to_owned())
                .collect()
        }

        fn is_recording(&self) -> bool {
            self.lock().recording
        }

        fn may_record(&self) -> bool {
            self.lock().may_record
        }

        fn reopen_speakers(&self) {
            self.lock().opened.push("speakers");
        }

        fn reopen_microphone(&self) {
            let mut desk = self.lock();
            desk.opened.push("microphone");
            desk.recording = desk.connected.contains(&"microphone");
        }
    }

    fn desk(
        connected: &[&'static str],
        recording: bool,
    ) -> (Arc<Mutex<Desk>>, Look<impl SoundSystem>) {
        let desk = Arc::new(Mutex::new(Desk {
            connected: connected.to_vec(),
            may_record: recording,
            recording,
            opened: Vec::new(),
        }));
        (desk.clone(), Look::new(desk))
    }

    #[test]
    fn nothing_is_touched_while_nothing_changes() {
        let (desk, mut look) = desk(&["speakers", "microphone"], true);
        look.again();
        look.again();
        assert!(desk.lock().opened.is_empty());
    }

    #[test]
    fn a_lost_microphone_is_opened_again_when_one_is_back() {
        let (desk, mut look) = desk(&["speakers", "microphone"], true);
        desk.lock().connected = vec!["speakers"];
        look.again();
        assert!(!desk.lock().recording);
        look.again();
        assert_eq!(desk.lock().opened, ["speakers", "microphone"]);

        desk.lock().connected = vec!["speakers", "microphone"];
        look.again();
        assert!(desk.lock().recording);
        assert_eq!(desk.lock().opened.len(), 4);
    }

    #[test]
    fn a_microphone_that_is_off_stays_off() {
        let (desk, mut look) = desk(&["speakers"], false);
        desk.lock().connected = vec!["headphones", "microphone"];
        look.again();
        assert_eq!(desk.lock().opened, ["speakers"]);

        // Lost, then the call was left, then plugged in again.
        desk.lock().may_record = true;
        desk.lock().recording = true;
        desk.lock().connected = vec!["headphones"];
        look.again();
        desk.lock().may_record = false;
        look.again();
        desk.lock().may_record = true;
        desk.lock().connected = vec!["headphones", "microphone"];
        look.again();
        assert!(!desk.lock().recording);
    }
}
