//! What the room watches, or the wait for it.

use super::centred;
use crate::assets::{Icon, living_room};
use crate::room::RoomView;
use crate::theme::theme;
use crate::ui::button::{Look, button, hint};
use crate::ui::parts::{glass, spinner};
use crate::ui::places;
use crate::words;
use gpui::{
    AnyElement, Context, Div, FontWeight, ObjectFit, Role, Window, div, img, prelude::*, px,
};
use vibe_media::ViewerPhase;
use vibe_protocol::room::ViewingMode;

/// What the header and the dock cover.
pub(super) const ABOVE: f32 = 84.0;
pub(super) const BELOW: f32 = 92.0;

impl RoomView {
    /// What to say over the film while it does not simply play.
    pub(super) fn film_state(
        &self,
        phase: ViewerPhase,
        showing: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let presenter = self.someone_shares()?;
        let name = words::name_of(&self.room, presenter).to_owned();
        let waiting = |text: String| {
            div()
                .id("film-state")
                .role(Role::Status)
                .aria_label(text.clone())
                .flex()
                .items_center()
                .gap_2()
                .px_4()
                .py_2()
                .rounded_full()
                .text_size(px(14.0))
                .child(spinner(px(16.0), cx))
                .child(text)
        };
        let content = match phase {
            ViewerPhase::Waiting | ViewerPhase::Connecting | ViewerPhase::Connected if showing => {
                return None;
            }
            ViewerPhase::Waiting | ViewerPhase::Connecting | ViewerPhase::Connected => {
                waiting(format!("Connecting to {name}’s screen…"))
            }
            ViewerPhase::Reconnecting => waiting(format!("Reconnecting to {name}’s screen…")),
            ViewerPhase::Failed => div()
                .id("film-state")
                .role(Role::Alert)
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .p_6()
                .max_w(px(380.0))
                .rounded(px(20.0))
                .text_size(px(14.0))
                .child(format!(
                    "{name}’s screen can’t be reached from here. Check your connection, or try \
                     another network."
                ))
                .child(button(
                    "watch-again",
                    "Try again",
                    None,
                    Look::Primary,
                    false,
                    cx,
                    cx.listener(|this, _, _, cx| this.watch_again(cx)),
                )),
        };
        Some(
            centred()
                .child(glass(cx).rounded(px(20.0)).child(content))
                .into_any_element(),
        )
    }

    pub(super) fn nothing_on(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let alone = self.others() == 0;
        let tall = window.viewport_size().height > px(640.0);
        let title = if alone {
            "Your room is ready."
        } else {
            "Better together."
        };
        let text = words::company(&self.room, &self.me);
        let share = button(
            "share-screen",
            "Share your screen",
            Some(Icon::MonitorUp),
            if alone {
                Look::Secondary
            } else {
                Look::Primary
            },
            self.sharing.is_busy(),
            cx,
            cx.listener(|this, _, window, cx| this.toggle_sharing(window, cx)),
        );
        let why = (!self.can_control()).then(|| words::only_host_switches(&self.room));
        let netflix = button(
            "watch-netflix",
            if self.is_changing_mode() {
                "Switching…"
            } else {
                "Watch Netflix"
            },
            Some(Icon::Film),
            Look::Secondary,
            why.is_some() || self.sharing.is_busy() || self.is_changing_mode(),
            cx,
            cx.listener(|this, _, window, cx| {
                this.change_mode(ViewingMode::Netflix, window, cx);
            }),
        )
        .when_some(why, |this, why| {
            this.aria_description(why.clone()).tooltip(hint(why))
        });
        let invite = alone.then(|| {
            button(
                "invite-someone",
                if self.invitation.is_copied() {
                    "Link copied"
                } else {
                    "Copy the invitation"
                },
                Some(if self.invitation.is_copied() {
                    Icon::Check
                } else {
                    Icon::Copy
                }),
                Look::Primary,
                false,
                cx,
                cx.listener(|this, _, window, cx| this.copy_invitation(window, cx)),
            )
        });
        centred().bg(theme.background).child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .text_center()
                .gap_4()
                .px_6()
                .when(tall, |this| {
                    this.children(living_room().map(|picture| {
                        img(picture)
                            .w(px(440.0))
                            .h(px(220.0))
                            .rounded(px(24.0))
                            .object_fit(ObjectFit::Cover)
                    }))
                })
                .child(
                    div()
                        .text_size(px(32.0))
                        .font_weight(FontWeight::BOLD)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(16.0))
                        .text_color(theme.muted)
                        .child(text),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap_2()
                        .children(invite)
                        .child(share)
                        .child(netflix),
                ),
        )
    }

    /// The way back to shared screens, or whose it is to go.
    pub(super) fn return_to_screen(&self, look: Look, cx: &mut Context<Self>) -> AnyElement {
        if !self.can_control() {
            return div()
                .id("why-not-switch")
                .children(places::mark("why-not-switch"))
                .relative()
                .text_size(px(14.0))
                .text_color(theme(cx).muted)
                .child(words::only_host_switches(&self.room))
                .into_any_element();
        }
        let changing = self.is_changing_mode();
        let label = if changing {
            "Switching…"
        } else {
            "Return to screen sharing"
        };
        let back = cx.listener(|this, _, window, cx| {
            this.change_mode(ViewingMode::Screen, window, cx);
        });
        let picture = Some(Icon::MonitorUp);
        button("return-to-screen", label, picture, look, changing, cx, back).into_any_element()
    }

    /// Something is on that this app cannot show. The call goes on beside the explanation.
    pub(super) fn other_mode(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let (title, text) = words::other_mode(self.room.mode);
        let words = div()
            .id("room-message")
            .role(Role::Status)
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .text_center()
            .gap_2()
            .max_w(px(480.0))
            .px_6()
            .child(
                div()
                    .text_size(px(24.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(15.0))
                    .line_height(px(21.0))
                    .text_color(theme.muted)
                    .child(text),
            )
            .child(div().mt_2().child(self.return_to_screen(Look::Primary, cx)));
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(words)
    }
}
