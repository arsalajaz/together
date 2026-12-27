//! How the extension in the person's browser is connected.

use crate::assets::Icon;
use crate::room::RoomView;
use crate::room::companion::Code;
use crate::theme::theme;
use crate::ui::button::{Look, button, round};
use crate::ui::places;
use gpui::{AnyElement, Context, Div, FontWeight, Role, div, prelude::*, px};

impl RoomView {
    /// From nothing to a connected extension: how to get it, and the code that connects it.
    pub(super) fn connect_extension(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let text = |text: &'static str| {
            div()
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(theme.muted)
                .child(text)
        };
        let ask = |label, look, cx: &mut Context<Self>| {
            button(
                "show-code",
                label,
                None,
                look,
                self.is_pairing(),
                cx,
                cx.listener(|this, _, _, cx| this.show_code(cx)),
            )
        };
        let get = button(
            "get-extension",
            "Get the extension",
            Some(Icon::External),
            Look::Plain,
            false,
            cx,
            cx.listener(|this, _, _, cx| this.get_extension(cx)),
        );
        let steps = div().flex().flex_col().gap_3();
        match &self.companion.code {
            Code::None => steps
                .child(text(
                    "It is a small extension for Chrome. Once you have it, connect it to this \
                     room with a code.",
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(ask("Connect it", Look::Primary, cx))
                        .child(get),
                ),
            Code::RanOut => steps
                .child(
                    text("That code has run out.")
                        .children(places::mark("code-ran-out"))
                        .relative(),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(ask("Show a new code", Look::Primary, cx))
                        .child(get),
                ),
            Code::Shown { code, .. } => steps
                .child(text(
                    "In Chrome, click the Vibe button in the toolbar and type this code. It works \
                     once, within five minutes.",
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(self.code(&code.in_parts(), cx))
                        .child(ask("New code", Look::Plain, cx))
                        .child(get),
                ),
        }
    }

    fn code(&self, code: &str, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let copied = self.companion.is_copied();
        // One letter after the other, instead of a word that is none.
        let spelled: Vec<_> = code.split("").filter(|letter| !letter.is_empty()).collect();
        div()
            .id("pairing-code")
            .children(places::mark_text("pairing-code", code))
            .relative()
            .role(Role::Status)
            .aria_label(format!("The code is {}", spelled.join(" ")))
            .flex()
            .items_center()
            .gap_1()
            .pl_4()
            .pr_1()
            .rounded(px(14.0))
            .bg(theme.secondary)
            .text_color(theme.foreground)
            .font_family(if cfg!(target_os = "macos") {
                "Menlo"
            } else {
                "Consolas"
            })
            .text_size(px(22.0))
            .font_weight(FontWeight::BOLD)
            .child(code.to_owned())
            .child(round(
                "copy-code",
                if copied { "Copied" } else { "Copy the code" },
                if copied { Icon::Check } else { Icon::Copy },
                Look::Plain,
                cx,
                cx.listener(|this, _, _, cx| this.copy_code(cx)),
            ))
            .into_any_element()
    }

    pub(super) fn disconnect_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        button(
            "disconnect-extension",
            "Disconnect",
            Some(Icon::Unplug),
            Look::Plain,
            self.is_disconnecting(),
            cx,
            cx.listener(|this, _, _, cx| this.disconnect_extension(cx)),
        )
        .aria_label("Disconnect the extension")
    }
}
