//! A slider, for the mouse, the keyboard and screen readers.

use crate::theme::theme;
use crate::ui::places;
use gpui::{
    AccessibleAction, App, Bounds, DispatchPhase, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, RenderOnce, Role, SharedString, Window, canvas, div,
    prelude::*, px,
};
use std::cell::Cell;
use std::rc::Rc;

const THUMB: f32 = 14.0;
/// One press of an arrow key.
const STEP: f32 = 0.05;

type OnChange = Rc<dyn Fn(f32, bool, &mut Window, &mut App)>;

/// From 0 to 1, in whole hundredths. `id` also finds it in tests.
#[derive(IntoElement)]
pub struct Slider {
    id: SharedString,
    label: SharedString,
    value: f32,
    width: Pixels,
    on_change: OnChange,
}

/// `on_change` gets the new value, and whether that is the last one for now: while the mouse
/// holds the slider there are more to come.
pub fn slider(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    value: f32,
    width: Pixels,
    on_change: impl Fn(f32, bool, &mut Window, &mut App) + 'static,
) -> Slider {
    Slider {
        id: id.into(),
        label: label.into(),
        value: tidy(value),
        width,
        on_change: Rc::new(on_change),
    }
}

#[derive(Default)]
struct Held {
    place: Rc<Cell<Bounds<Pixels>>>,
    by_mouse: Rc<Cell<bool>>,
}

fn tidy(value: f32) -> f32 {
    (value.clamp(0.0, 1.0) * 100.0).round() / 100.0
}

/// The value under the mouse. The middle of the thumb follows it.
fn value_at(x: Pixels, place: Bounds<Pixels>) -> f32 {
    let way = f32::from(place.size.width) - THUMB;
    if way <= 0.0 {
        return 0.0;
    }
    tidy((f32::from(x - place.origin.x) - THUMB / 2.0) / way)
}

fn value_after(key: &str, value: f32) -> Option<f32> {
    Some(tidy(match key {
        "left" | "down" => value - STEP,
        "right" | "up" => value + STEP,
        "home" => 0.0,
        "end" => 1.0,
        _ => return None,
    }))
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = theme(cx);
        let Self {
            id,
            label,
            value,
            width,
            on_change,
        } = self;
        let held = window.use_keyed_state(id.clone(), cx, |_, _| Held::default());
        let (place, by_mouse) = {
            let held = held.read(cx);
            (held.place.clone(), held.by_mouse.clone())
        };
        // The border is around everything below.
        let way = f32::from(width) - 4.0 - THUMB;
        let track = |width: f32| {
            div()
                .absolute()
                .left(px(THUMB / 2.0))
                .top(px(10.0))
                .h(px(4.0))
                .w(px(width))
                .rounded_full()
        };
        let follow = {
            let (place, by_mouse, on_change) = (place.clone(), by_mouse.clone(), on_change.clone());
            canvas(
                {
                    let place = place.clone();
                    move |bounds, _, _| place.set(bounds)
                },
                move |_, (), window, _| {
                    // The whole window's, because the mouse need not stay on the slider.
                    let (still, changed) = (by_mouse.clone(), on_change.clone());
                    let bounds = place.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase == DispatchPhase::Capture && still.get() {
                            // Let go where nobody could see it.
                            let done = event.pressed_button != Some(MouseButton::Left);
                            still.set(!done);
                            changed(value_at(event.position.x, bounds.get()), done, window, cx);
                        }
                    });
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                        if phase == DispatchPhase::Capture
                            && event.button == MouseButton::Left
                            && by_mouse.replace(false)
                        {
                            on_change(value_at(event.position.x, place.get()), true, window, cx);
                        }
                    });
                },
            )
            .absolute()
            .inset_0()
        };
        let by = |step: f32| {
            let on_change = on_change.clone();
            move |_: Option<&_>, window: &mut Window, cx: &mut App| {
                on_change(tidy(value + step), true, window, cx);
            }
        };
        let (more, less) = (by(STEP), by(-STEP));
        div()
            .id(id.clone())
            .children(places::mark_text(id, format!("{:.0}%", value * 100.0)))
            .role(Role::Slider)
            .aria_label(label)
            .aria_numeric_value(f64::from(value * 100.0))
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(100.0)
            .aria_numeric_value_step(f64::from(STEP * 100.0))
            .aria_value(format!("{:.0}%", value * 100.0))
            .on_a11y_action(AccessibleAction::Increment, more)
            .on_a11y_action(AccessibleAction::Decrement, less)
            .relative()
            .flex_none()
            .w(width)
            .h(px(28.0))
            .rounded_full()
            .border_2()
            .border_color(gpui::transparent_black())
            .tab_index(0)
            .cursor_pointer()
            .focus_visible(move |style| style.border_color(theme.foreground))
            .on_key_down({
                let on_change = on_change.clone();
                move |event: &KeyDownEvent, window, cx| {
                    let plain = !event.keystroke.modifiers.modified();
                    if let Some(next) = value_after(&event.keystroke.key, value).filter(|_| plain) {
                        cx.stop_propagation();
                        on_change(next, true, window, cx);
                    }
                }
            })
            .on_mouse_down(
                MouseButton::Left,
                move |event: &MouseDownEvent, window, cx| {
                    by_mouse.set(true);
                    on_change(value_at(event.position.x, place.get()), false, window, cx);
                },
            )
            .child(track(way).bg(theme.secondary_hover))
            .child(track(way * value).bg(theme.accent))
            .child(
                div()
                    .absolute()
                    .top(px(5.0))
                    .left(px(way * value))
                    .size(px(THUMB))
                    .rounded_full()
                    .bg(gpui::white())
                    .border_1()
                    .border_color(theme.border)
                    .shadow_sm(),
            )
            .child(follow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn the_thumb_follows_the_mouse_and_stops_at_the_ends() {
        let place = Bounds::new(point(px(100.0), px(0.0)), size(px(114.0), px(28.0)));
        for (x, value) in [
            (0.0, 0.0),
            (107.0, 0.0),
            (157.0, 0.5),
            (182.0, 0.75),
            (207.0, 1.0),
            (900.0, 1.0),
        ] {
            assert_eq!(value_at(px(x), place), value, "{x}");
        }
        let nothing = Bounds::new(point(px(0.0), px(0.0)), size(px(0.0), px(0.0)));
        assert_eq!(value_at(px(5.0), nothing), 0.0);
    }

    #[test]
    fn keys_move_it_in_steps_that_come_out_even() {
        let mut value = 0.0;
        for _ in 0..20 {
            value = value_after("right", value).expect("moves");
        }
        assert_eq!(value, 1.0);
        assert_eq!(value_after("up", 1.0), Some(1.0));
        assert_eq!(value_after("left", 0.02), Some(0.0));
        assert_eq!(value_after("home", 0.4), Some(0.0));
        assert_eq!(value_after("end", 0.4), Some(1.0));
        assert_eq!(value_after("m", 0.4), None);
    }
}
