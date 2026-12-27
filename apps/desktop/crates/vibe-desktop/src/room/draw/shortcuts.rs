//! Everything the keyboard can do in a room.

use super::heading;
use crate::room::RoomView;
use crate::theme::theme;
use crate::ui::places;
use gpui::{Context, Div, FontWeight, Role, Stateful, div, prelude::*, px};

type Shortcut = (&'static [&'static str], &'static str);

const FILM: &[Shortcut] = &[
    (&["F", "Double-click"], "Full screen"),
    (&["M"], "Sound off, and on again"),
    (&["T"], "Theater: nothing but the film"),
];

const ROOM: &[Shortcut] = if cfg!(target_os = "macos") {
    &[
        (&["⌘D"], "Microphone on or off"),
        (&["⌘E"], "Camera on or off"),
        (&["⇧⌘S"], "Share your screen, or stop"),
        (&["⇧⌘C"], "Chat"),
        (&["⇧⌘I"], "Copy the invitation"),
        (&["⌃⌘F", "F11"], "Full screen"),
        (&["Esc"], "Close what is open"),
        (&["?"], "These shortcuts"),
    ]
} else {
    &[
        (&["Ctrl+D"], "Microphone on or off"),
        (&["Ctrl+E"], "Camera on or off"),
        (&["Ctrl+Shift+S"], "Share your screen, or stop"),
        (&["Ctrl+Shift+C"], "Chat"),
        (&["Ctrl+Shift+I"], "Copy the invitation"),
        (&["F11"], "Full screen"),
        (&["Esc"], "Close what is open"),
        (&["?"], "These shortcuts"),
    ]
};

impl RoomView {
    pub(super) fn shortcuts_sheet(&self, cx: &mut Context<Self>) -> Div {
        div()
            .children(places::mark("shortcuts"))
            .relative()
            .flex()
            .flex_col()
            .gap_4()
            .child(heading(
                "Keyboard shortcuts",
                "For a shared screen: click the film first, then press a key.",
                &theme(cx),
            ))
            .child(group("shortcuts-film", "On a shared screen", FILM, cx))
            .child(group("shortcuts-room", "Anywhere in the room", ROOM, cx))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .child(self.close_button("Done", cx)),
            )
    }
}

fn group(
    id: &'static str,
    title: &'static str,
    shortcuts: &[Shortcut],
    cx: &mut Context<RoomView>,
) -> Stateful<Div> {
    let theme = theme(cx);
    let rows = shortcuts.iter().enumerate().map(|(index, (keys, action))| {
        let keys_drawn = keys.iter().enumerate().flat_map(|(index, key)| {
            let or = (index > 0).then(|| {
                div()
                    .text_size(px(12.0))
                    .text_color(theme.muted)
                    .child("or")
            });
            let key = div()
                .min_w(px(28.0))
                .px_2()
                .py(px(2.0))
                .rounded(px(7.0))
                .border_1()
                .border_color(theme.border)
                .bg(theme.secondary)
                .text_center()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .child(*key);
            or.into_iter().chain([key])
        });
        div()
            .id((id, index))
            .role(Role::ListItem)
            .aria_label(format!("{}: {action}", keys.join(" or ")))
            .h(px(32.0))
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .text_size(px(14.0))
            .child(*action)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.0))
                    .children(keys_drawn),
            )
    });
    div()
        .id(id)
        .role(Role::List)
        .aria_label(title)
        .flex()
        .flex_col()
        .child(
            div()
                .pb_1()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.muted)
                .child(title),
        )
        .children(rows)
}
