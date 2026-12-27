//! Sharing one tab of the browser: how to, and what this person sees meanwhile.

use super::{centred, heading};
use crate::assets::{Icon, icon};
use crate::room::RoomView;
use crate::theme::theme;
use crate::ui::button::{Look, button};
use crate::ui::places;
use crate::words;
use gpui::{Context, Div, FontWeight, Role, div, prelude::*, px};

const CHOOSE: [&str; 3] = [
    "In the browser that you connected, go to the tab you want to share.",
    "Click the Vibe button in its toolbar. It can be behind the puzzle piece.",
    "Choose “Share this tab”. It starts right away.",
];

impl RoomView {
    /// In the share sheet: from nothing to a shared tab. Closes by itself once there is one.
    pub(super) fn tab_page(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let text = |text: &'static str| {
            div()
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(theme.muted)
                .child(text)
        };
        let page = div().flex().flex_col().gap_4().child(heading(
            "Share a browser tab",
            "Everyone sees that one tab and hears only its sound, not your other tabs.",
            &theme,
        ));
        let page = if !self.has_extension() {
            page.child(
                div()
                    .children(places::mark("tab-needs-extension"))
                    .relative()
                    .child("The Vibe extension in your browser shares the tab for you."),
            )
            .child(self.connect_extension(cx))
        } else if let Some(live) = self.sharing.live() {
            page.child("What you share now has to stop first: one screen at a time.")
                .child(div().flex().child(button(
                    "stop-for-tab",
                    if live.stopping {
                        "Stopping…"
                    } else {
                        "Stop what I share now"
                    },
                    Some(Icon::MonitorX),
                    Look::Destructive,
                    live.stopping,
                    cx,
                    cx.listener(|this, _, _, cx| this.stop_sharing(cx)),
                )))
        } else {
            page.child(
                div()
                    .id("tab-steps")
                    .children(places::mark("tab-steps"))
                    .relative()
                    .role(Role::List)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(CHOOSE.into_iter().enumerate().map(|(index, step)| {
                        div()
                            .id(("tab-step", index))
                            .role(Role::ListItem)
                            .flex()
                            .gap_3()
                            .child(
                                div()
                                    .flex_none()
                                    .size(px(22.0))
                                    .rounded_full()
                                    .bg(theme.secondary)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::BOLD)
                                    .child((index + 1).to_string()),
                            )
                            .child(div().flex_1().min_w_0().line_height(px(22.0)).child(step))
                    })),
            )
            .child(text(
                "Netflix and other protected films stay black. For Netflix, switch what the room \
                 watches instead.",
            ))
        };
        page.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .when(self.has_extension(), |this| {
                    this.ml(px(-18.0)).child(self.disconnect_button(cx))
                })
                .child(div().flex_1())
                .child(button(
                    "tab-back",
                    "Back",
                    None,
                    Look::Plain,
                    false,
                    cx,
                    cx.listener(|this, _, _, cx| this.offer_tab(false, cx)),
                ))
                .child(self.close_button("Not now", cx)),
        )
    }

    /// While the browser shares a tab. Its picture stays there: nobody watches themselves.
    pub(super) fn sharing_tab(&self, cx: &mut Context<Self>) -> Div {
        const WHAT: &str = "You’re sharing a browser tab";
        let theme = theme(cx);
        let sound = if self.room.screen.audio {
            "With its sound. Nobody hears your other tabs."
        } else {
            "Without sound."
        };
        let state = self.tab_state();
        let stopping = self.is_ending_share();
        let words = |id: &'static str, text: &str| {
            div()
                .id(id)
                .children(places::mark_text(id, text))
                .relative()
                .text_size(px(14.0))
        };
        centred().child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .text_center()
                .gap_2()
                .max_w(px(560.0))
                .px_6()
                .child(
                    div()
                        .size(px(64.0))
                        .mb_2()
                        .rounded(px(18.0))
                        .bg(theme.secondary)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(Icon::Globe).size(px(28.0)).text_color(theme.accent)),
                )
                .child(
                    words("sharing-what", WHAT)
                        .role(Role::Status)
                        .text_size(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(WHAT),
                )
                .child(
                    words("shared-sound", sound)
                        .text_color(theme.muted)
                        .child(sound),
                )
                .child(
                    words("viewers", &state)
                        .role(Role::Status)
                        .child(state.clone()),
                )
                .child(
                    div()
                        .pt_2()
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap_2()
                        .child(button(
                            "stop-sharing",
                            if stopping {
                                "Stopping…"
                            } else {
                                "Stop sharing"
                            },
                            Some(Icon::MonitorX),
                            Look::Destructive,
                            stopping,
                            cx,
                            cx.listener(|this, _, _, cx| this.end_share(cx)),
                        ))
                        .children(self.hand_over(stopping, cx)),
                )
                .child(
                    div()
                        .pt_2()
                        .text_size(px(13.0))
                        .text_color(theme.muted)
                        .child("For another tab, stop this one and click the Vibe button there."),
                ),
        )
    }

    /// What this app knows about it: the connections to the viewers are the browser's.
    fn tab_state(&self) -> String {
        if !self.has_extension() {
            return "Your browser has lost the connection. Waiting for it to come back…".into();
        }
        match self.others() {
            0 => words::NOBODY_WATCHES_YET.into(),
            1 => format!("{} can watch it now.", self.others_names()),
            _ => "Everyone in the room can watch it now.".into(),
        }
    }
}
