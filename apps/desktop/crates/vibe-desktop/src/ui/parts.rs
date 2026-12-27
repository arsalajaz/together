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
        .children(places::mark_text(id, &text))
        .relative()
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

/// Initials on a soft colour, the same ones as in the web app, so that people keep theirs.
pub fn avatar(name: &str, size: Pixels, cx: &App) -> Div {
    /// Background and text by day, background and text by night, for each hue.
    const COLOURS: [[u32; 4]; 8] = [
        [0xc6e5ff, 0x0056a4, 0x173f65, 0xc2e9ff],
        [0xffd3e6, 0x8d2661, 0x5b2a43, 0xffd2eb],
        [0xc8ecce, 0x006a20, 0x174825, 0xc4f2cc],
        [0xe6daff, 0x643b9a, 0x443261, 0xebdbff],
        [0xfadcba, 0x873f00, 0x573400, 0xffddb2],
        [0xb7edf0, 0x006b76, 0x00494e, 0xadf3f7],
        [0xffd4cf, 0x972527, 0x602a27, 0xffd3cd],
        [0xd6dfff, 0x4048a6, 0x313867, 0xd6e2ff],
    ];
    let colours = COLOURS[hue(name) % COLOURS.len()];
    let [background, text] = if theme(cx).dark {
        [colours[2], colours[3]]
    } else {
        [colours[0], colours[1]]
    };
    div()
        .size(size)
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(background))
        .text_color(rgb(text))
        .text_size(size * 0.38)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(initials(name))
}

/// `avatarHue` of `apps/web/lib/format.ts`.
fn hue(name: &str) -> usize {
    let name = name.trim().to_lowercase();
    let hash = name.chars().fold(0_u32, |hash, letter| {
        hash.wrapping_mul(31).wrapping_add(u32::from(letter))
    });
    hash as usize
}

/// "AL" for "Ada Lovelace", "S" for "Sarah".
fn initials(name: &str) -> String {
    let mut words = name.split_whitespace();
    let first = words.next().and_then(|word| word.chars().next());
    let last = words.next_back().and_then(|word| word.chars().next());
    let letters: String = first.into_iter().chain(last).collect();
    if letters.is_empty() {
        "?".into()
    } else {
        letters.to_uppercase()
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_are_whole_letters() {
        for (name, letters) in [
            ("Sarah", "S"),
            ("Ada King Lovelace", "AL"),
            ("éva", "É"),
            ("李 小龍", "李小"),
            ("  ", "?"),
            ("ß", "SS"),
        ] {
            assert_eq!(initials(name), letters, "{name}");
        }
    }

    /// The numbers are what the web app's function gives.
    #[test]
    fn colours_are_those_of_the_web_app() {
        for (name, index) in [("Arsal", 5), ("Sarah", 3), ("Éva", 4), ("李", 6)] {
            assert_eq!(hue(name) % 8, index, "{name}");
        }
    }
}
