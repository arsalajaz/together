//! Lets an element be moved with the mouse.

use gpui::{
    App, DispatchPhase, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, RenderOnce, SharedString, Window, canvas, prelude::*,
};
use std::cell::Cell;
use std::rc::Rc;

/// Less than this, in pixels, is a click with an unsteady hand.
const STEADY: f32 = 4.0;

/// How far the mouse has gone with the button held.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moved {
    pub x: f32,
    pub y: f32,
    /// The button was let go.
    pub done: bool,
}

type OnMove = Rc<dyn Fn(Moved, &mut Window, &mut App)>;

/// Put it into the element that the mouse should hold: it covers all of it, and lets clicks
/// through. A press that moves nothing is not reported.
#[derive(IntoElement)]
pub struct Grip {
    id: SharedString,
    on_move: OnMove,
}

pub fn grip(
    id: impl Into<SharedString>,
    on_move: impl Fn(Moved, &mut Window, &mut App) + 'static,
) -> Grip {
    Grip {
        id: id.into(),
        on_move: Rc::new(on_move),
    }
}

/// A click event also comes when the element was moved, because the mouse is still on it.
pub fn is_click(event: &gpui::ClickEvent) -> bool {
    match event {
        gpui::ClickEvent::Mouse(event) => !is_far(event.down.position, event.up.position),
        _ => true,
    }
}

fn is_far(from: Point<Pixels>, to: Point<Pixels>) -> bool {
    let way = to - from;
    f32::from(way.x).hypot(f32::from(way.y)) >= STEADY
}

/// Where the mouse was pressed, and whether it has left that place since.
type Held = Option<(Point<Pixels>, bool)>;

impl RenderOnce for Grip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let held = window.use_keyed_state(self.id, cx, |_, _| Rc::<Cell<Held>>::default());
        let held = held.read(cx).clone();
        let on_move = self.on_move;
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event({
                    let held = held.clone();
                    move |event: &MouseDownEvent, phase, window, _| {
                        if phase == DispatchPhase::Bubble
                            && event.button == MouseButton::Left
                            && hitbox.is_hovered(window)
                        {
                            held.set(Some((event.position, false)));
                        }
                    }
                });
                // The whole window's, because the mouse need not stay on the element.
                window.on_mouse_event({
                    let (held, on_move) = (held.clone(), on_move.clone());
                    move |event: &MouseMoveEvent, phase, window, cx| {
                        let Some((from, far)) = held.get() else {
                            return;
                        };
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        // Let go where nobody could see it.
                        let done = event.pressed_button != Some(MouseButton::Left);
                        let far = far || is_far(from, event.position);
                        held.set((!done).then_some((from, far)));
                        if far {
                            on_move(moved(from, event.position, done), window, cx);
                        }
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture
                        && event.button == MouseButton::Left
                        && let Some((from, true)) = held.take()
                    {
                        on_move(moved(from, event.position, true), window, cx);
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

fn moved(from: Point<Pixels>, to: Point<Pixels>, done: bool) -> Moved {
    let way = to - from;
    Moved {
        x: way.x.into(),
        y: way.y.into(),
        done,
    }
}
