//! Who is where during a call: what is pinned, who speaks, and what the person has moved.

use super::RoomView;
use crate::layout::{Item, Layout, Main, PATIENCE, Scene, Speaker};
use crate::preferences::{Preferences, preferences};
use gpui::{App, Context, FocusHandle, Task};
use std::time::{Duration, Instant};
use vibe_protocol::room::ViewingMode;
use vibe_protocol::{ParticipantId, SessionId};

/// What the room watches: a new one is a reason to look at it.
type Watched = Option<(ViewingMode, Option<SessionId>)>;

pub struct Seating {
    /// What somebody wants to have large.
    pinned: Option<Item>,
    speaker: Speaker,
    /// The floating tile is only a small label.
    pub minimized: bool,
    /// How far the mouse has pulled the floating tile out of its corner.
    pub pulled: Option<(f32, f32)>,
    /// How large the strip is while the mouse holds its divider.
    pub draft: Option<f32>,
    /// The keyboard stays on the floating tile while it changes its corner.
    pub floating: FocusHandle,
    pub divider: FocusHandle,
    watched: Watched,
    /// The clock that the speaker's times are from.
    began: Instant,
    listening: Option<Task<()>>,
}

impl Seating {
    pub fn new(cx: &App) -> Self {
        let handle = || cx.focus_handle().tab_index(0).tab_stop(true);
        Self {
            pinned: None,
            speaker: Speaker::default(),
            minimized: false,
            pulled: None,
            draft: None,
            floating: handle(),
            divider: handle(),
            watched: None,
            began: Instant::now(),
            listening: None,
        }
    }
}

impl RoomView {
    /// In the order they joined. This person is always among them, also before the room knows.
    pub(super) fn members(&self) -> Vec<ParticipantId> {
        let members = self.room.call.members.iter();
        let mut members: Vec<_> = members.map(|m| m.participant_id.clone()).collect();
        if !members.contains(&self.me) {
            members.push(self.me.clone());
        }
        members
    }

    fn watched(&self) -> Watched {
        if self.room.mode != ViewingMode::Screen {
            return Some((self.room.mode, None));
        }
        let shown = self.watching.is_some() || self.is_sharing();
        let session = self.room.screen.live().map(|(session, ..)| session.clone());
        shown.then_some((ViewingMode::Screen, session))
    }

    fn with_scene<T>(
        &self,
        choices: &Preferences,
        content: bool,
        use_it: impl FnOnce(Scene<'_>) -> T,
    ) -> T {
        use_it(Scene {
            me: &self.me,
            members: &self.members(),
            content,
            arrangement: choices.call_layout,
            pinned: self.seating.pinned.as_ref(),
            self_view: choices.self_view,
            speaker: self.seating.speaker.id.as_ref(),
        })
    }

    pub(super) fn layout(&self, cx: &App) -> Layout {
        let content = self.watched().is_some();
        self.with_scene(preferences(cx), content, |scene| scene.layout())
    }

    /// The same without what the room watches, for a window with nothing but the people.
    pub(super) fn layout_of_people(&self, cx: &App) -> Layout {
        self.with_scene(preferences(cx), false, |scene| scene.layout())
    }

    /// What is large is something to watch, not somebody.
    pub(super) fn is_content_large(&self, cx: &App) -> bool {
        self.watched().is_some()
            && (!self.call.is_in() || self.layout(cx).main == Main::One(Item::Content))
    }

    pub(super) fn is_pinned(&self) -> bool {
        self.seating.pinned.is_some()
    }

    /// Before everything is drawn: forgets what does not count any more. Whoever has pinned
    /// somebody sees what is new all the same.
    pub(super) fn tidy_seating(&mut self) {
        let watched = self.watched();
        let is_new = watched.is_some() && watched != self.seating.watched;
        self.seating.watched = watched;
        let gone = match &self.seating.pinned {
            None => return,
            Some(Item::Content) => self.seating.watched.is_none(),
            Some(Item::Person(id)) => !self.members().contains(id),
        };
        if gone || is_new || !self.call.is_in() {
            self.seating.pinned = None;
        }
    }

    pub(super) fn show_large(&mut self, item: &Item, cx: &mut Context<Self>) {
        let content = self.watched().is_some();
        let pin = self.with_scene(preferences(cx), content, |scene| scene.pin_for(item));
        self.seating.pinned = pin;
        cx.notify();
    }

    /// Keeps what is large now where it is.
    pub(super) fn toggle_pin(&mut self, cx: &mut Context<Self>) {
        self.seating.pinned = match (self.seating.pinned.take(), self.layout(cx).main) {
            (None, Main::One(item)) => Some(item),
            _ => None,
        };
        cx.notify();
    }

    /// The spotlight goes to whoever speaks, but not at once.
    pub(super) fn follow_speaker(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.call.view() else {
            return;
        };
        let speaking = view.members.iter().filter(|member| member.speaking);
        let speaking: Vec<_> = speaking.map(|member| member.id.clone()).collect();
        let now = self.seating.began.elapsed().as_millis() as u64;
        let next = self.seating.speaker.next(&speaking, &self.me, now);
        self.seating.listening = None;
        if next != self.seating.speaker {
            self.seating.speaker = next;
            cx.notify();
        } else if !speaking.is_empty() && next.id.as_ref().is_some_and(|id| !speaking.contains(id))
        {
            // Somebody else goes on speaking, and nothing else may happen before it is their turn.
            let patience = (next.since + PATIENCE).saturating_sub(now);
            self.seating.listening = Some(cx.spawn(async move |this, cx| {
                let patience = Duration::from_millis(patience);
                cx.background_executor().timer(patience).await;
                let _ = this.update(cx, |this, cx| this.follow_speaker(cx));
            }));
        }
    }

    pub(super) fn forget_seating(&mut self) {
        self.seating.pinned = None;
        self.seating.speaker = Speaker::default();
        self.seating.listening = None;
        self.seating.minimized = false;
        self.seating.pulled = None;
        self.seating.draft = None;
    }
}
