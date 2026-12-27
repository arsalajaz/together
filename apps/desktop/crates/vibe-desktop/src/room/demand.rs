//! How large everybody's picture is worth receiving: no larger than it is shown, and not at all
//! while nobody can see it.

use super::RoomView;
use super::call::Phase;
use crate::native_window::is_in_sight;
use gpui::{AnyWindowHandle, Context, Task, Window, WindowId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;
use vibe_media::wanted_level;
use vibe_protocol::ParticipantId;

/// How often it is looked whether the window can be seen.
const GLANCE: Duration = Duration::from_millis(400);

type Levels = HashMap<ParticipantId, usize>;

/// One window that people are drawn in.
#[derive(Default)]
struct Seen {
    /// The largest picture of everybody, as they were drawn last.
    drawn: Levels,
    /// Pixels of the screen for one of the window's.
    scale: f32,
    out_of_sight: bool,
}

#[derive(Default)]
pub struct Demand {
    windows: RefCell<HashMap<AnyWindowHandle, Seen>>,
    /// The one that is being drawn.
    now: Option<AnyWindowHandle>,
    /// What the call was told last.
    told: Option<Levels>,
    glancing: Option<Task<()>>,
}

impl Demand {
    /// Before the people in a window are drawn.
    pub fn begin(&mut self, window: &Window) {
        self.begin_in(window.window_handle(), window.scale_factor());
    }

    fn begin_in(&mut self, window: AnyWindowHandle, scale: f32) {
        let seen = self.windows.get_mut().entry(window).or_default();
        seen.scale = scale;
        seen.drawn.clear();
        self.now = Some(window);
    }

    /// Somebody is drawn, `main` when they fill the stage. Whoever is seen twice counts with the
    /// larger one.
    pub fn draw(&self, id: &ParticipantId, main: bool, (width, height): (f32, f32)) {
        let mut windows = self.windows.borrow_mut();
        let Some(seen) = self.now.and_then(|now| windows.get_mut(&now)) else {
            return;
        };
        let level = wanted_level(width, height, main, seen.scale);
        let now = seen.drawn.entry(id.clone()).or_insert(level);
        *now = level.min(*now);
    }

    /// The window is closed.
    pub fn forget(&mut self, window: WindowId) {
        let windows = self.windows.get_mut();
        windows.retain(|known, _| known.window_id() != window);
    }

    /// Returns what the call must hear, if that is something new.
    fn news(&mut self) -> Option<Levels> {
        let windows = self.windows.get_mut();
        if windows.is_empty() {
            return None; // Nothing is drawn yet.
        }
        let mut now = Levels::new();
        for seen in windows.values().filter(|seen| !seen.out_of_sight) {
            for (id, level) in &seen.drawn {
                let least = now.entry(id.clone()).or_insert(*level);
                *least = (*least).min(*level);
            }
        }
        if self.told.as_ref() == Some(&now) {
            return None;
        }
        self.told = Some(now.clone());
        Some(now)
    }
}

impl RoomView {
    pub(super) fn tell_demand(&mut self) {
        let Phase::In(call, _) = &self.call.phase else {
            return;
        };
        if let Some(levels) = self.call.demand.news() {
            call.set_layout(levels);
        }
    }

    /// For as long as the call goes on. A window that nobody sees is not drawn either, so its
    /// drawing cannot find out.
    pub(super) fn follow_sight(&mut self, cx: &mut Context<Self>) {
        self.call.demand = Demand::default();
        self.call.demand.glancing = Some(cx.spawn(async move |this, cx| {
            loop {
                let glanced = this.update(cx, |this, cx| {
                    for (window, seen) in this.call.demand.windows.get_mut() {
                        let sight = window.update(cx, |_, window, _| is_in_sight(window));
                        seen.out_of_sight = !sight.unwrap_or(false);
                    }
                    this.tell_demand();
                });
                if glanced.is_err() {
                    return;
                }
                cx.background_executor().timer(GLANCE).await;
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, prelude::*};
    use vibe_media::PAUSED;

    struct Nothing;

    impl gpui::Render for Nothing {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            gpui::Empty
        }
    }

    fn id(letter: char) -> ParticipantId {
        ParticipantId::parse(&letter.to_string().repeat(16)).unwrap()
    }

    fn window(cx: &mut TestAppContext) -> AnyWindowHandle {
        cx.add_window(|_, _| Nothing).into()
    }

    #[gpui::test]
    fn the_largest_picture_of_somebody_counts(cx: &mut TestAppContext) {
        let mut demand = Demand::default();
        assert_eq!(demand.news(), None, "nothing is drawn yet");
        let room = window(cx);
        demand.begin_in(room, 1.0);
        demand.draw(&id('a'), false, (160.0, 90.0));
        demand.draw(&id('b'), false, (0.0, 0.0));
        demand.draw(&id('a'), false, (960.0, 540.0));
        demand.draw(&id('a'), false, (320.0, 180.0));
        let news = demand.news().unwrap();
        assert_eq!(news, Levels::from([(id('a'), 1), (id('b'), PAUSED)]));
        assert_eq!(demand.news(), None, "the same is not said twice");

        // The same places have twice as many pixels on a finer screen.
        demand.begin_in(room, 2.0);
        demand.draw(&id('a'), false, (320.0, 180.0));
        assert_eq!(demand.news(), Some(Levels::from([(id('a'), 2)])));
    }

    #[gpui::test]
    fn every_window_that_is_seen_counts(cx: &mut TestAppContext) {
        let mut demand = Demand::default();
        let (room, small) = (window(cx), window(cx));
        assert_ne!(room, small);
        demand.begin_in(room, 1.0);
        demand.draw(&id('a'), true, (900.0, 600.0));
        assert_eq!(demand.news(), Some(Levels::from([(id('a'), 0)])));
        demand.begin_in(small, 1.0);
        demand.draw(&id('a'), false, (160.0, 90.0));
        demand.draw(&id('b'), false, (160.0, 90.0));
        assert_eq!(
            demand.news(),
            Some(Levels::from([(id('a'), 0), (id('b'), 4)]))
        );

        let hide = |demand: &mut Demand, window, hidden| {
            let windows = demand.windows.get_mut();
            windows.get_mut(&window).unwrap().out_of_sight = hidden;
        };
        // The room is minimized, as when something else is watched beside the small window.
        hide(&mut demand, room, true);
        let news = demand.news();
        assert_eq!(news, Some(Levels::from([(id('a'), 4), (id('b'), 4)])));
        demand.forget(small.window_id());
        assert_eq!(demand.news(), Some(Levels::new()), "nobody sees anything");
        assert_eq!(demand.news(), None);
        // It is drawn as it was, without anything having changed in it.
        hide(&mut demand, room, false);
        assert_eq!(demand.news(), Some(Levels::from([(id('a'), 0)])));
    }
}
