//! The invitation, and the ways to send it.

use super::heading;
use crate::assets::Icon;
use crate::room::RoomView;
use crate::room::invite::{Obstacle, obstacle};
use crate::room::settings::{Tab, can_grow};
use crate::system_share;
use crate::theme::theme;
use crate::ui::button::{Look, button, round};
use crate::ui::parts::{field, problem};
use crate::ui::places;
use crate::words;
use gpui::{Context, Div, Role, div, prelude::*};

impl RoomView {
    pub(super) fn invite_sheet(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let obstacle = obstacle(&self.room);
        let copied = self.invitation.is_copied();
        let text = match obstacle {
            Some(obstacle) => words::obstacle(obstacle, &self.room, self.is_host()),
            None => "Send them this link. They just open it: no account needed.".into(),
        };
        let copy = button(
            "copy-link",
            if copied { "Copied" } else { "Copy link" },
            Some(if copied { Icon::Check } else { Icon::Copy }),
            Look::Primary,
            false,
            cx,
            cx.listener(|this, _, window, cx| {
                this.copy_link(window, cx);
            }),
        );
        let send = system_share::IS_AVAILABLE.then(|| {
            round(
                "send-link",
                "Send it with another app",
                Icon::ShareOut,
                Look::Plain,
                cx,
                cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                    this.send_link(event.position(), window, cx);
                }),
            )
        });
        let fix = match obstacle {
            Some(Obstacle::Locked) => Some("Unlock the room"),
            Some(Obstacle::Full) if can_grow(&self.room) => Some("Make more room"),
            _ => None,
        };
        let fix = fix.filter(|_| self.is_host()).map(|label| {
            let open = cx.listener(|this, _, window, cx| {
                this.open_settings_at(Tab::Room, window, cx);
            });
            button(
                "open-room-settings",
                label,
                None,
                Look::Secondary,
                false,
                cx,
                open,
            )
        });
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .id("invite-state")
                    .children(places::mark_text("invite-state", &text))
                    .relative()
                    .role(Role::Status)
                    .child(heading("Invite someone", text, &theme)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        field("invitation-link", &self.invitation.link, cx)
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .text_color(theme.muted),
                    )
                    .children(send)
                    .child(copy),
            )
            .when(self.invitation.failed, |this| {
                this.child(problem("copy-problem", words::NOT_COPIED, cx))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .children(fix)
                    .child(self.close_button("Done", cx)),
            )
    }
}
