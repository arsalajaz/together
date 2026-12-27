//! Netflix night. The film plays in everybody's own browser, where the extension keeps it in
//! step. The app shows how everyone is doing, and has the controls for all.

use super::RoomView;
use crate::links;
use gpui::{Context, Task};
use serde::de::IgnoredAny;
use serde_json::json;
use std::time::Duration;
use vibe_protocol::ErrorCode;
use vibe_protocol::room::{ParticipantStatus, ViewingMode};

const PLAY: &str = "netflix:play";
const PAUSE: &str = "netflix:pause";
const SEEK: &str = "netflix:seek";
const SYNC: &str = "netflix:sync:request";
const START: &str = "https://www.netflix.com/browse";
/// Seconds back or ahead with one click.
pub const SKIP: f64 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Control {
    Play,
    Pause,
    /// By this many seconds.
    Skip(f64),
}

/// How far this person is with joining in. Each step needs the one before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Progress {
    NoExtension,
    NoPlayer,
    Loading,
    Ready,
}

impl RoomView {
    pub(super) fn is_on_netflix(&self) -> bool {
        self.room.mode == ViewingMode::Netflix
    }

    /// Something is on, and this person may play and pause it.
    pub(super) fn can_play(&self) -> bool {
        self.is_on_netflix() && self.room.playback.media_id.is_some() && self.can_control()
    }

    pub(super) fn progress(&self) -> Progress {
        let Some(me) = self.room.participant(&self.me) else {
            return Progress::NoExtension;
        };
        if !me.has_extension() {
            Progress::NoExtension
        } else if !me.playback.available {
            Progress::NoPlayer
        } else if !me.playback.ready {
            Progress::Loading
        } else {
            Progress::Ready
        }
    }

    /// Ready players, and all that are open.
    pub(super) fn ready_players(&self) -> (usize, usize) {
        let open = self.room.participants.iter().filter(|person| {
            person.status == ParticipantStatus::Connected && person.playback.available
        });
        open.fold((0, 0), |(ready, all), person| {
            let is_ready = person.playback.ready && !person.playback.buffering;
            (ready + usize::from(is_ready), all + 1)
        })
    }

    /// Where the room is now, in seconds.
    pub(super) fn position(&self) -> f64 {
        self.room.playback.position(self.core.client.server_now())
    }

    /// For everyone in the room.
    pub(super) fn control(&mut self, control: Control, cx: &mut Context<Self>) {
        self.touch(cx);
        if !self.can_play() {
            return;
        }
        let now = self.position();
        let (event, position) = match control {
            Control::Play => (PLAY, now),
            Control::Pause => (PAUSE, now),
            Control::Skip(by) => (SEEK, (now + by).max(0.0)),
        };
        let payload = json!({
            "commandId": vibe_client::random_id(12),
            "baseRevision": self.room.playback.revision,
            "positionSeconds": position,
        });
        self.ask_for::<IgnoredAny>(event, payload, cx, |this, answer, cx| match answer {
            Ok(_) => {}
            // Somebody else was quicker. What they did is what everybody sees now.
            Err(error) if error.code == ErrorCode::StaleRevision => {}
            Err(error) => this.complain(error.user_message(), cx),
        });
    }

    pub(super) fn is_getting_in_step(&self) -> bool {
        self.is_asking(SYNC)
    }

    pub(super) fn get_in_step(&mut self, cx: &mut Context<Self>) {
        self.ask_then(SYNC, json!({ "scope": "all" }), cx, |this, cx| {
            this.inform("Bringing everyone back in step.", cx);
        });
    }

    /// In the person's own browser, where they are signed in.
    pub(super) fn open_netflix(&self, cx: &Context<Self>) {
        let page = self.room.playback.watch_page();
        links::open(page.as_deref().unwrap_or(START), cx);
    }

    /// While it plays, the time that is shown goes on, one second at a time.
    pub(super) fn follow_playback(&mut self, cx: &mut Context<Self>) {
        if !self.is_on_netflix() || !self.room.playback.playing {
            self.ticking = None;
        } else if self.ticking.is_none() {
            self.ticking = Some(Self::tick(cx));
        }
    }

    fn tick(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                let next = this.update(cx, |this, cx| {
                    cx.notify();
                    until_next_second(this.position(), this.room.playback.playback_rate)
                });
                let Ok(next) = next else { return };
                cx.background_executor().timer(next).await;
            }
        })
    }
}

fn until_next_second(position: f64, rate: f64) -> Duration {
    /// Late rather than early, or the same second would be drawn twice.
    const LATE: Duration = Duration::from_millis(10);
    let left = (1.0 - position.fract()) / rate.max(0.25);
    Duration::try_from_secs_f64(left).unwrap_or(Duration::from_secs(1)) + LATE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_is_drawn_once_a_second() {
        let ms = |position, rate| until_next_second(position, rate).as_millis();
        assert_eq!(ms(61.0, 1.0), 1_010);
        assert_eq!(ms(61.75, 1.0), 260);
        assert_eq!(ms(61.0, 2.0), 510);
        assert_eq!(ms(f64::NAN, 1.0), 1_010);
    }
}
