//! Watching what somebody else shares: how loud it is, and how much of the window it gets.

use super::popouts::Popout;
use super::{Panel, RoomView, Watching};
use crate::preferences::{Preferences, choose, preferences};
use gpui::{App, Context, FocusHandle, Window};
use std::sync::Arc;
use vibe_client::ConnectionStatus;
use vibe_media::{Viewer, ViewerPhase};
use vibe_protocol::SessionId;
use vibe_protocol::room::ViewingMode;
use vibe_protocol::signaling::PeerAddress;
use vibe_render::Broadcast;

/// How loud the film is, next to the voices and to everything else on this computer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loudness {
    /// From 0 to 1, as the slider shows it.
    level: f32,
    muted: bool,
    /// What it goes back to: the last level that could be heard.
    before: f32,
}

impl Loudness {
    pub fn new(level: f32) -> Self {
        Self {
            level,
            muted: false,
            before: if level > 0.0 { level } else { 1.0 },
        }
    }

    pub fn is_silent(self) -> bool {
        self.muted || self.level <= 0.0
    }

    /// What the film's sound is multiplied by.
    pub fn gain(self) -> f32 {
        if self.muted { 0.0 } else { self.level }
    }

    pub fn toggle(&mut self) {
        if self.is_silent() {
            self.muted = false;
            self.level = self.before;
        } else {
            self.muted = true;
        }
    }

    /// `done`: not on the way to another level. On the way down to nothing there are many quiet
    /// ones, and none of them is what somebody wants back.
    pub fn set(&mut self, level: f32, done: bool) {
        self.muted = false;
        self.level = level;
        if done && level > 0.0 {
            self.before = level;
        }
    }
}

pub struct Film {
    /// What arrives, for wherever it is shown.
    pub picture: Arc<Broadcast>,
    pub loudness: Loudness,
    /// Nothing but the film: no bar at the top, no panels, and of the dock only the call.
    pub theater: bool,
    /// The numbers over the film.
    pub details: bool,
    pub focus: FocusHandle,
}

impl Film {
    pub fn new(chosen: &Preferences, cx: &App) -> Self {
        Self {
            picture: Arc::default(),
            loudness: Loudness::new(chosen.film_volume),
            theater: false,
            details: false,
            focus: cx.focus_handle().tab_index(0).tab_stop(true),
        }
    }
}

impl RoomView {
    pub(super) fn toggle_film_enhancement(&mut self, cx: &mut Context<Self>) {
        let on = !preferences(cx).enhance_film;
        choose(cx, |now| now.enhance_film = on);
        cx.notify();
    }

    /// Watches whatever the room shares now, unless this person shares it.
    pub(super) fn follow_share(&mut self, cx: &mut Context<Self>) {
        let live = (self.room.mode == ViewingMode::Screen)
            .then(|| self.room.screen.live())
            .flatten()
            .filter(|(_, presenter, _)| **presenter != self.me);
        let Some((session, presenter, client)) = live else {
            self.watching = None;
            self.close_popout(Popout::Film, cx);
            self.film.theater = false;
            self.update_awake();
            return;
        };
        if self
            .watching
            .as_ref()
            .is_some_and(|watching| watching.viewer.session() == session)
        {
            return;
        }
        let address = PeerAddress {
            participant_id: presenter.clone(),
            client,
        };
        self.watch(session.clone(), address, cx);
    }

    fn watch(&mut self, session: SessionId, presenter: PeerAddress, cx: &mut Context<Self>) {
        // The old one first: it clears the picture when it goes.
        self.watching = None;
        let sink = self.film.picture.clone();
        let viewer = {
            let _tokio = self.core.runtime.enter();
            let (engine, client) = (&self.core.engine, &self.core.client);
            Viewer::start(engine, client, session, presenter, sink, None)
        };
        viewer.set_volume(self.film.loudness.gain());
        let phase = Self::mirror(viewer.view(), cx, |this, view, cx| {
            if let Some(watching) = &mut this.watching {
                watching.view = view;
            }
            this.touch(cx);
        });
        let readings = Self::mirror(viewer.readings(), cx, |this, readings, _| {
            if let Some(watching) = &mut this.watching {
                watching.readings = readings;
            }
        });
        let view = viewer.view().borrow().clone();
        self.watching = Some(Watching {
            viewer,
            view,
            readings: None,
            _follow: [phase, readings],
        });
        self.touch(cx);
        self.update_awake();
    }

    pub(super) fn watch_again(&mut self, cx: &mut Context<Self>) {
        self.watching = None;
        self.follow_share(cx);
        cx.notify();
    }

    /// The film is on the stage and nothing is wrong with it.
    pub(super) fn is_film_running(&self, cx: &App) -> bool {
        self.watching
            .as_ref()
            .is_some_and(|w| w.view.phase == ViewerPhase::Connected)
            && self.stage.read(cx).is_showing()
    }

    // --- Sound ------------------------------------------------------------------------------

    pub(super) fn toggle_film_sound(&mut self, cx: &mut Context<Self>) {
        if self.watching.is_none() {
            return;
        }
        self.film.loudness.toggle();
        self.film_volume_changed(true, cx);
    }

    pub(super) fn set_film_volume(&mut self, level: f32, done: bool, cx: &mut Context<Self>) {
        self.film.loudness.set(level, done);
        self.film_volume_changed(done, cx);
    }

    fn film_volume_changed(&mut self, done: bool, cx: &mut Context<Self>) {
        let loudness = self.film.loudness;
        if let Some(watching) = &self.watching {
            watching.viewer.set_volume(loudness.gain());
        }
        if done {
            // Silence for a while is not what somebody wants the next time, a level is.
            choose(cx, |now| now.film_volume = loudness.level);
        }
        self.touch(cx);
        cx.notify();
    }

    // --- Space ------------------------------------------------------------------------------

    pub(super) fn toggle_theater(&mut self, cx: &mut Context<Self>) {
        self.film.theater = !self.film.theater && self.watching.is_some();
        self.touch(cx);
        cx.notify();
    }

    /// The bar at the top is still there while something about the connection must be said.
    pub(super) fn header_shown(&self) -> bool {
        !self.film.theater || self.status != ConnectionStatus::Connected
    }

    /// An open panel waits while there is nothing but the film.
    pub(super) fn panel_shown(&self) -> Option<Panel> {
        self.panel.filter(|_| !self.film.theater)
    }

    pub(super) fn toggle_film_details(&mut self, cx: &mut Context<Self>) {
        self.film.details = !self.film.details;
        self.touch(cx);
        cx.notify();
    }

    pub(super) fn is_full(&self, window: &Window) -> bool {
        #[cfg(feature = "synthetic")]
        if crate::devices::synthetic::is_full() {
            return true;
        }
        window.is_fullscreen()
    }

    pub(super) fn toggle_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.toggle_fullscreen();
        self.touch(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_comes_back_as_loud_as_it_was() {
        let mut film = Loudness::new(0.4);
        assert_eq!((film.gain(), film.is_silent()), (0.4, false));
        film.toggle();
        assert_eq!((film.gain(), film.is_silent()), (0.0, true));
        film.toggle();
        assert_eq!(film.gain(), 0.4);

        // Pulled down to nothing, through everything between.
        for level in [0.3, 0.2, 0.1, 0.01, 0.0] {
            film.set(level, false);
        }
        film.set(0.0, true);
        assert!(film.is_silent());
        film.toggle();
        assert_eq!((film.gain(), film.is_silent()), (0.4, false));
    }

    #[test]
    fn moving_the_slider_ends_the_silence() {
        let mut film = Loudness::new(1.0);
        film.toggle();
        film.set(0.25, true);
        assert_eq!((film.gain(), film.is_silent()), (0.25, false));
        film.toggle();
        film.toggle();
        assert_eq!(film.gain(), 0.25);
    }

    #[test]
    fn a_film_that_was_silent_the_last_time_can_be_heard_with_one_click() {
        let mut film = Loudness::new(0.0);
        assert!(film.is_silent());
        film.toggle();
        assert_eq!(film.gain(), 1.0);
    }
}
