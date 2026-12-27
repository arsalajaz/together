//! How the connection is: a dot at the top, and the numbers among the people.

use crate::assets::Icon;
use crate::room::{Level, RoomView};
use crate::theme::theme;
use crate::ui::button::{Look, button, hint};
use crate::ui::parts::spinner;
use crate::ui::places;
use crate::words;
use gpui::{Context, Div, FontWeight, Role, Stateful, div, prelude::*, px};

impl RoomView {
    /// Quiet while everything is well. The numbers are elsewhere, for whoever wants them.
    pub(super) fn connection_indicator(&self, wide: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme(cx);
        let (level, detail) = self.links(cx).summary();
        let label = words::connection(level);
        let attention = level.needs_attention();
        let colour = match level {
            Level::Great | Level::Good => theme.success,
            Level::Okay | Level::Connecting | Level::Reconnecting => theme.warning,
            Level::Weak | Level::Disconnected | Level::Offline => theme.destructive,
        };
        div()
            .id("connection-indicator")
            .children(places::mark_text("connection-indicator", label))
            .role(Role::Status)
            .aria_label(label)
            .aria_description(detail)
            .tooltip(hint(format!("{label}. {detail}")))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(28.0))
            .px_2()
            .rounded_full()
            .text_size(px(13.0))
            .map(|this| {
                if level.is_on_the_way() {
                    this.child(spinner(px(14.0), cx))
                } else {
                    this.child(div().size(px(8.0)).rounded_full().bg(colour))
                }
            })
            .when(attention, |this| this.bg(theme.secondary))
            .when(attention && wide, |this| this.child(label))
    }

    /// Everything that is measured, and a way to send it to whoever helps.
    pub(super) fn diagnostics(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme(cx);
        let copied = self.is_report_copied();
        let rows = self.links(cx).rows();
        let all: Vec<String> = rows
            .iter()
            .map(|(name, value)| format!("{name}: {value}"))
            .collect();
        let copy = button(
            "copy-diagnostics",
            if copied { "Copied" } else { "Copy" },
            Some(if copied { Icon::Check } else { Icon::Copy }),
            Look::Plain,
            false,
            cx,
            cx.listener(|this, _, _, cx| this.copy_report(cx)),
        );
        div()
            .id("diagnostics")
            .children(places::mark_text("diagnostics", all.join("\n")))
            .role(Role::Group)
            .aria_label("Diagnostics")
            .relative()
            .mt_3()
            .pt_2()
            .px_2()
            .border_t_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap_1()
            .text_size(px(12.0))
            .line_height(px(16.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Diagnostics"),
                    )
                    .child(copy.h(px(32.0)).px_3().text_size(px(13.0)).mr(px(-8.0))),
            )
            .children(rows.into_iter().map(|(name, value)| {
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_none()
                            .w(px(104.0))
                            .text_color(theme.muted)
                            .child(name),
                    )
                    .child(div().flex_1().min_w_0().child(value))
            }))
    }
}
