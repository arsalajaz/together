//! Small pieces that several screens use.

use crate::assets::{Icon, icon};
use crate::theme::{Theme, theme};
use crate::ui::places;
use crate::ui::text_input::TextInput;
use gpui::{
    Animation, AnimationExt, AnyElement, App, Div, Entity, Pixels, Role, SharedString, Stateful,
    Transformation, div, percentage, prelude::*, px, rgb,
};
use std::time::Duration;

/// Floats over the video.
pub fn glass(cx: &App) -> Div {
    let theme = theme(cx);
    div()
        .bg(theme.glass)
        .border_1()
        .border_color(theme.border)
        .text_color(theme.foreground)
        .shadow_lg()
}

pub fn card(cx: &App) -> Div {
    let theme = theme(cx);
    div()
        .bg(theme.card)
        .border_1()
        .border_color(theme.border)
        .rounded(px(20.0))
        .text_color(theme.foreground)
        .shadow_lg()
}

/// A field with its box. `id` finds it in tests.
pub fn field(id: &'static str, input: &Entity<TextInput>, cx: &App) -> Div {
    div()
        .children(places::mark(id))
        .h(px(44.0))
        .px_4()
        .flex()
        .items_center()
        .rounded(px(12.0))
        .bg(theme(cx).secondary)
        .text_size(px(15.0))
        .child(input.clone())
}

pub fn spinner(size: Pixels, cx: &App) -> AnyElement {
    let picture = icon(Icon::Loader).size(size).text_color(theme(cx).muted);
    if cx.reduce_motion() {
        return picture.into_any_element();
    }
    picture
        .with_animation(
            "spinner",
            Animation::new(Duration::from_secs(1)).repeat(),
            |picture, turn| picture.with_transformation(Transformation::rotate(percentage(turn))),
        )
        .into_any_element()
}

/// Something that went wrong, next to where it happened.
pub fn problem(id: &'static str, text: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let theme = theme(cx);
    let text = text.into();
    div()
        .id(id)
        .role(Role::Alert)
        .aria_label(text.clone())
        .flex()
        .gap_2()
        .text_size(px(13.0))
        .text_color(theme.destructive)
        .child(
            icon(Icon::TriangleAlert)
                .size(px(16.0))
                .mt(px(2.0))
                .text_color(theme.destructive),
        )
        .child(div().flex_1().min_w_0().child(text))
}

/// The first letter of somebody's name in a circle, in the web app's colours.
pub fn avatar(name: &str, size: Pixels) -> Div {
    const HUES: [u32; 6] = [0x5b8def, 0xe0729a, 0x4fae8f, 0xd98a4b, 0x8f7ae0, 0x4aa3c7];
    let sum: usize = name.bytes().map(usize::from).sum();
    let initial: String = name
        .chars()
        .next()
        .map(|first| first.to_uppercase().collect())
        .unwrap_or_default();
    div()
        .size(size)
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(HUES[sum % HUES.len()]))
        .text_color(rgb(0xffffff))
        .text_size(size * 0.42)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(initial)
}

/// The one-line label over a video.
pub fn caption(theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .px_2()
        .py(px(3.0))
        .rounded_full()
        .bg(theme.glass)
        .text_color(theme.foreground)
        .text_size(px(12.0))
}
