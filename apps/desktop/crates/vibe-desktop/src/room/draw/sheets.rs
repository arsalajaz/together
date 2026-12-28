//! Sheets over the room, one at a time.

use super::heading;
use crate::room::{RoomView, Sheet};
use crate::theme::theme;
use crate::ui::button::{Look, button};
use crate::ui::parts::card;
use crate::words;
use gpui::{Context, Div, Role, Window, div, prelude::*, px, size};
use vibe_protocol::room::ViewingMode;

/// How wide the sheet of a photo is at most.
const PHOTO: f32 = 760.0;
const PADDING: f32 = 24.0;
/// What stays free around a sheet, on both sides together.
const AROUND: f32 = 32.0;

impl RoomView {
    pub(super) fn sheet(&self, sheet: Sheet, window: &Window, cx: &mut Context<Self>) -> Div {
        let space = window.viewport_size() - size(px(AROUND), px(AROUND));
        let (name, width, content) = match sheet {
            Sheet::Menu => return self.menu(window, cx),
            Sheet::Layout => return self.layout_menu(window, cx),
            Sheet::Invite => ("Invite someone", 480.0, self.invite_sheet(cx)),
            Sheet::Settings => ("Settings", 480.0, self.settings_sheet(cx)),
            Sheet::Shortcuts => ("Keyboard shortcuts", 440.0, self.shortcuts_sheet(cx)),
            Sheet::Share => ("Share your screen", 480.0, self.share_sheet(cx)),
            Sheet::Stream => ("Sound and quality", 480.0, self.stream_sheet(cx)),
            Sheet::Lobby => ("Join the call", 480.0, self.lobby(cx)),
            Sheet::Devices => ("Sound and camera", 480.0, self.devices_sheet(cx)),
            Sheet::Photo(id) => {
                let inside = size(
                    space.width.min(px(PHOTO)) - px(2.0 * PADDING),
                    space.height - px(2.0 * PADDING),
                );
                ("Photo", PHOTO, self.photo_sheet(id, inside, cx))
            }
            Sheet::Mode(mode) => ("Switch what you watch?", 400.0, self.mode_sheet(mode, cx)),
            Sheet::Leave { and_quit } => ("Leave the room?", 400.0, self.leave_sheet(and_quit, cx)),
        };
        // Long sheets keep their buttons in sight.
        let buttons = match sheet {
            Sheet::Lobby => Some(self.lobby_buttons(cx)),
            Sheet::Devices => Some(self.devices_buttons(cx)),
            _ => None,
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.4))
            .child(
                card(cx)
                    .id("sheet")
                    .role(Role::Dialog)
                    .aria_label(name)
                    .track_focus(&self.sheet_focus)
                    .tab_group()
                    .w(px(width))
                    .max_w(space.width)
                    .max_h(space.height)
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("sheet-content")
                            .min_h_0()
                            .overflow_y_scroll()
                            .p(px(PADDING))
                            .child(content),
                    )
                    .children(buttons.map(|buttons| {
                        buttons
                            .flex_none()
                            .px(px(PADDING))
                            .py_4()
                            .border_t_1()
                            .border_color(theme(cx).border)
                    })),
            )
    }

    fn shared_thing(&self) -> &'static str {
        if self.shared_tab().is_some() {
            "browser tab"
        } else {
            "screen"
        }
    }

    fn mode_sheet(&self, mode: ViewingMode, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(heading(
                format!("Switch to {}?", words::mode(mode)),
                format!(
                    "This stops sharing your {}. Everyone in the room switches with you.",
                    self.shared_thing()
                ),
                &theme(cx),
            ))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(self.close_button("Keep sharing", cx))
                    .child(button(
                        "confirm-mode",
                        "Switch",
                        None,
                        Look::Primary,
                        false,
                        cx,
                        cx.listener(move |this, _, window, cx| {
                            this.confirm_mode(mode, window, cx);
                        }),
                    )),
            )
    }

    fn leave_sheet(&self, and_quit: bool, cx: &mut Context<Self>) -> Div {
        let shared = self.shared_thing();
        let what = match (self.is_sharing(), self.call.is_in()) {
            (true, true) => format!("You’ll stop sharing your {shared} and leave the call."),
            (true, false) => format!("You’ll stop sharing your {shared}."),
            (false, _) => "You’ll leave the call.".into(),
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(heading(
                "Leave the room?",
                format!("{what} You can come back any time with the same link."),
                &theme(cx),
            ))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(self.close_button("Stay", cx))
                    .child(button(
                        "confirm-leave",
                        if and_quit { "Leave and quit" } else { "Leave" },
                        None,
                        Look::Destructive,
                        false,
                        cx,
                        cx.listener(move |this, _, _, cx| this.leave(and_quit, cx)),
                    )),
            )
    }

    pub(super) fn close_button(
        &self,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        button(
            "close-sheet",
            label,
            None,
            Look::Secondary,
            false,
            cx,
            cx.listener(|this, _, window, cx| this.close_sheet(window, cx)),
        )
    }
}
