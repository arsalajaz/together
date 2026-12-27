//! Small windows that stay above everything else: the film, and the people in the call. They show
//! what the room receives anyway, and their controls are the room's own, so nothing connects or
//! plays twice.

use super::call::Faces;
use super::{
    NextControl, PreviousControl, RoomView, ToggleCamera, ToggleFilmSound, ToggleMicrophone,
};
use crate::app::{CloseWindow, Quit};
use crate::native_window::{hide_from_captures, keep_on_top};
use crate::theme::theme;
use crate::ui::video::VideoView;
use crate::words;
use gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, DisplayId, Entity, FocusHandle,
    KeyBinding, Pixels, Render, Size, Task, TitlebarOptions, WeakEntity, Window, WindowBounds,
    WindowId, WindowKind, WindowOptions, div, point, prelude::*, px, size,
};
use std::cell::RefCell;
use std::collections::HashSet;
use vibe_capture::SourceKind;

/// Between a small window and the edges of the screen, or the other one.
const MARGIN: f32 = 24.0;
/// Rounded corners of the people in the call window.
pub const RADIUS: f32 = 10.0;

pub fn bind_keys(cx: &mut App) {
    const CONTEXT: Option<&str> = Some("SmallWindow");
    let [microphone, camera] = if cfg!(target_os = "macos") {
        ["cmd-d", "cmd-e"]
    } else {
        ["ctrl-d", "ctrl-e"]
    };
    cx.bind_keys([
        KeyBinding::new(microphone, ToggleMicrophone, CONTEXT),
        KeyBinding::new(camera, ToggleCamera, CONTEXT),
        KeyBinding::new("m", ToggleFilmSound, CONTEXT),
        KeyBinding::new("tab", NextControl, CONTEXT),
        KeyBinding::new("shift-tab", PreviousControl, CONTEXT),
    ]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Popout {
    /// What somebody else shares.
    Film,
    /// The people in the call, and nothing else.
    Call,
}

impl Popout {
    fn size(self) -> Size<Pixels> {
        match self {
            Self::Film => size(px(480.0), px(270.0)),
            Self::Call => size(px(420.0), px(300.0)),
        }
    }

    fn least(self) -> Size<Pixels> {
        match self {
            Self::Film => size(px(240.0), px(135.0)),
            Self::Call => size(px(250.0), px(190.0)),
        }
    }
}

/// One that is open, or about to be.
pub struct Popped<T> {
    pub picture: T,
    window: Option<AnyWindowHandle>,
    /// Without it, a window that is not there yet never comes.
    _opening: Task<()>,
}

/// The people in the call window. The room's own has others: every window draws for itself.
pub struct People {
    pub faces: Faces,
    /// This person's camera.
    pub me: Entity<VideoView>,
}

/// Where a window was, and on which screen.
type Place = (WindowBounds, Option<DisplayId>);

#[derive(Default)]
pub struct Popouts {
    pub film: Option<Popped<Entity<VideoView>>>,
    pub call: Option<Popped<People>>,
    /// Where the film's and the call's were the last time.
    film_place: Option<Place>,
    call_place: Option<Place>,
    /// The windows that captures leave out now.
    hidden: RefCell<HashSet<WindowId>>,
}

impl Popouts {
    fn place(&mut self, which: Popout) -> &mut Option<Place> {
        match which {
            Popout::Film => &mut self.film_place,
            Popout::Call => &mut self.call_place,
        }
    }

    fn window(&mut self, which: Popout) -> Option<&mut Option<AnyWindowHandle>> {
        match which {
            Popout::Film => self.film.as_mut().map(|popped| &mut popped.window),
            Popout::Call => self.call.as_mut().map(|popped| &mut popped.window),
        }
    }

    pub fn has(&self, which: Popout) -> bool {
        match which {
            Popout::Film => self.film.is_some(),
            Popout::Call => self.call.is_some(),
        }
    }
}

impl RoomView {
    pub(super) fn toggle_popout(&mut self, which: Popout, window: &Window, cx: &mut Context<Self>) {
        let there = match which {
            Popout::Film => self.watching.is_some(),
            Popout::Call => self.call.is_in(),
        };
        if self.popouts.has(which) {
            self.close_popout(which, cx);
        } else if there {
            self.open_popout(which, window, cx);
        }
    }

    fn open_popout(&mut self, which: Popout, window: &Window, cx: &mut Context<Self>) {
        let opening = self.open_window(which, window, cx);
        let renderer = self.core.renderer.clone();
        match which {
            Popout::Film => {
                let picture = cx.new(|cx| VideoView::stage(&renderer, cx));
                // Not in both: the picture of a film is large.
                self.film.picture.leave(self.stage.read(cx).stream());
                self.film.picture.show_in(picture.read(cx).stream());
                self.popouts.film = Some(Popped {
                    picture,
                    window: None,
                    _opening: opening,
                });
            }
            Popout::Call => {
                let me = cx.new(|cx| VideoView::tile(&renderer, true, px(RADIUS), cx));
                self.gear.picture.show_in(me.read(cx).stream());
                let mut faces = Faces::default();
                if let Some(view) = self.call.view() {
                    faces.follow(view, &self.call.pictures, &self.core, cx);
                }
                self.popouts.call = Some(Popped {
                    picture: People { faces, me },
                    window: None,
                    _opening: opening,
                });
            }
        }
        self.touch(cx);
        cx.notify();
    }

    fn open_window(&mut self, which: Popout, window: &Window, cx: &mut Context<Self>) -> Task<()> {
        let (bounds, display) = match self.popouts.place(which) {
            Some(before) => *before,
            None => self.free_corner(which, window, cx),
        };
        let title = match which {
            Popout::Film => format!("{} – Vibe", self.film_title()),
            Popout::Call => "Vibe call".into(),
        };
        let options = WindowOptions {
            window_bounds: Some(bounds),
            display_id: display,
            window_min_size: Some(which.least()),
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
                // Its buttons lie over the picture. On Windows the bar is what moves the window.
                appears_transparent: cfg!(target_os = "macos"),
                traffic_light_position: Some(point(px(10.0), px(10.0))),
            }),
            // On macOS, a window that can be used without the app coming to the front. The one of
            // Windows has neither a bar nor edges to pull.
            kind: if cfg!(target_os = "macos") {
                WindowKind::PopUp
            } else {
                WindowKind::Normal
            },
            is_minimizable: false,
            // The room keeps the keyboard.
            focus: false,
            // Something else is in front of the app most of the time.
            inactive_frame_interval: None,
            ..Default::default()
        };
        let room = cx.weak_entity();
        let opening = cx.open_window(options, move |window, cx| {
            cx.new(|cx| SmallWindow::new(which, room, window, cx))
        });
        cx.spawn(async move |this, cx| {
            if let Err(error) = opening.await {
                tracing::warn!(%error, "no small window");
                let _ = this.update(cx, |this, cx| {
                    this.close_popout(which, cx);
                    this.complain("The small window didn’t open. Try again.", cx);
                });
            }
        })
    }

    /// At the lower right of the screen, above the other one if that is there.
    fn free_corner(&mut self, which: Popout, window: &Window, cx: &App) -> Place {
        let display = window.display(cx).or_else(|| cx.primary_display());
        let screen = display.as_ref().map(|display| display.visible_bounds());
        let screen = screen.unwrap_or_else(|| window.bounds());
        let other = match which {
            Popout::Film => Popout::Call,
            Popout::Call => Popout::Film,
        };
        let taken = if self.popouts.has(other) {
            other.size().height + px(MARGIN)
        } else {
            px(0.0)
        };
        let size = which.size();
        let corner = screen.bottom_right();
        let origin = point(
            (corner.x - size.width - px(MARGIN)).max(screen.origin.x),
            (corner.y - size.height - px(MARGIN) - taken).max(screen.origin.y),
        );
        let bounds = WindowBounds::Windowed(Bounds::new(origin, size));
        (bounds, display.map(|display| display.id()))
    }

    /// The film goes back to the stage. Also when the film or the call is over.
    pub(super) fn close_popout(&mut self, which: Popout, cx: &mut Context<Self>) {
        let window = self.popouts.window(which).and_then(Option::take);
        self.popout_gone(which, cx);
        if let Some(window) = window {
            // It may be the one whose button was pressed.
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, _| window.remove_window());
            });
        }
    }

    fn popout_gone(&mut self, which: Popout, cx: &mut Context<Self>) {
        if !self.popouts.has(which) {
            return;
        }
        match which {
            Popout::Film => {
                self.popouts.film = None;
                self.film.picture.show_in(self.stage.read(cx).stream());
            }
            Popout::Call => {
                self.popouts.call = None;
                self.tell_demand();
            }
        }
        self.touch(cx);
        cx.notify();
    }

    /// Back to the room, wherever its window is now.
    pub(super) fn return_from(&mut self, which: Popout, cx: &mut Context<Self>) {
        self.close_popout(which, cx);
        let window = self.window;
        cx.defer(move |cx| {
            cx.activate(true);
            let _ = window.update(cx, |_, window, _| window.activate_window());
        });
    }

    /// "Sarah’s screen".
    pub(super) fn film_title(&self) -> String {
        let name = self.someone_shares();
        let name = name.map_or("Someone", |id| words::name_of(&self.room, id));
        format!("{name}’s screen")
    }

    /// While others see this whole screen, they do not see Vibe on it: neither themselves once
    /// more, nor the chat.
    pub(super) fn keep_out_of_captures(&self, window: &Window) {
        let live = self.sharing.live();
        let hide = live.is_some_and(|live| live.source.choice.kind() == SourceKind::Display);
        let id = window.window_handle().window_id();
        let mut hidden = self.popouts.hidden.borrow_mut();
        if hide && hidden.insert(id) {
            hide_from_captures(window, true);
        } else if !hide && hidden.remove(&id) {
            hide_from_captures(window, false);
        }
    }
}

/// What is in a small window. Everything it draws belongs to the room.
pub struct SmallWindow {
    which: Popout,
    room: WeakEntity<RoomView>,
    focus: FocusHandle,
}

impl SmallWindow {
    fn new(
        which: Popout,
        room: WeakEntity<RoomView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        keep_on_top(window);
        let handle = window.window_handle();
        if let Some(room) = room.upgrade() {
            cx.observe(&room, |_, _, cx| cx.notify()).detach();
            // The room is over, for whatever reason.
            cx.observe_release_in(&room, window, |_, _, window, _| window.remove_window())
                .detach();
            room.update(cx, |room, _| {
                if let Some(window) = room.popouts.window(which) {
                    *window = Some(handle);
                }
            });
        }
        cx.observe_window_bounds(window, |this, window, cx| {
            let place = (
                window.window_bounds(),
                window.display(cx).map(|display| display.id()),
            );
            let which = this.which;
            let _ = this.room.update(cx, |room, _| {
                *room.popouts.place(which) = Some(place);
            });
        })
        .detach();
        // Closed with the system's button, too.
        cx.on_release(move |this, cx| {
            let _ = this.room.update(cx, |room, cx| {
                room.call.demand.forget(handle.window_id());
                room.popouts.hidden.get_mut().remove(&handle.window_id());
                // Not if there is another one by now.
                if matches!(room.popouts.window(which), Some(Some(now)) if *now == handle) {
                    room.popout_gone(which, cx);
                }
            });
        })
        .detach();
        // A tile that somebody clicked is somewhere else afterwards. Without this no key would work.
        cx.on_focus_lost(window, |this, window, cx| window.focus(&this.focus, cx))
            .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self { which, room, focus }
    }

    /// The room does it, and may ask first.
    fn quit(&self, cx: &mut Context<Self>) {
        let Ok(window) = self.room.read_with(cx, |room, _| room.window) else {
            return;
        };
        cx.defer(move |cx| {
            cx.activate(true);
            let _ = window.update(cx, |_, window, cx| {
                window.activate_window();
                window.dispatch_action(Box::new(Quit), cx);
            });
        });
    }
}

impl Render for SmallWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let which = self.which;
        let content = self.room.update(cx, |room, cx| match which {
            Popout::Film => room.film_window(window, cx),
            Popout::Call => room.call_window(window, cx),
        });
        div()
            .id("small-window")
            .key_context("SmallWindow")
            .track_focus(&self.focus)
            .size_full()
            .text_color(theme.foreground)
            .text_size(px(14.0))
            .on_action(cx.listener(|_, _: &CloseWindow, window, _| window.remove_window()))
            .on_action(cx.listener(|this, _: &Quit, _, cx| this.quit(cx)))
            .on_action(|_: &NextControl, window, cx| window.focus_next(cx))
            .on_action(|_: &PreviousControl, window, cx| window.focus_prev(cx))
            .on_action(cx.listener(move |this, _: &ToggleMicrophone, _, cx| {
                if which == Popout::Call {
                    let _ = this.room.update(cx, RoomView::toggle_microphone);
                }
            }))
            .on_action(cx.listener(move |this, _: &ToggleCamera, _, cx| {
                if which == Popout::Call {
                    let _ = this.room.update(cx, RoomView::toggle_camera);
                }
            }))
            .on_action(cx.listener(move |this, _: &ToggleFilmSound, _, cx| {
                if which == Popout::Film {
                    let _ = this.room.update(cx, RoomView::toggle_film_sound);
                }
            }))
            .children(content.ok())
    }
}
