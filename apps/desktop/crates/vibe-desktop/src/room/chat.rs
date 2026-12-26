//! The chat beside the film.

use crate::assets::Icon;
use crate::core::Core;
use crate::theme::{ON_ACCENT, theme};
use crate::ui::button::{Look, round};
use crate::ui::parts::{field, problem};
use crate::ui::text_input::{TextInput, TextInputEvent};
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, Role, ScrollHandle, SharedString, Window, div,
    prelude::*, px, rgb,
};
use vibe_protocol::ParticipantId;
use vibe_protocol::chat::ChatMessage;
use vibe_protocol::limits::CHAT_MESSAGE_MAX;

pub struct Chat {
    core: Core,
    me: ParticipantId,
    messages: Vec<ChatMessage>,
    input: Entity<TextInput>,
    scroll: ScrollHandle,
    /// Messages on their way. They cannot be sent twice meanwhile.
    sending: bool,
    problem: Option<SharedString>,
}

impl Focusable for Chat {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Chat {
    pub fn new(core: Core, me: ParticipantId, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new("Say something…", "Message", CHAT_MESSAGE_MAX, cx));
        cx.subscribe(&input, |this, _, event, cx| match event {
            TextInputEvent::Changed => {
                if this.problem.take().is_some() {
                    cx.notify();
                }
            }
            TextInputEvent::Submitted => this.send(cx),
        })
        .detach();
        let messages = core.client.chat();
        let scroll = ScrollHandle::new();
        scroll.scroll_to_bottom();
        Self {
            core,
            me,
            messages,
            input,
            scroll,
            sending: false,
            problem: None,
        }
    }

    /// Reads the messages again. Returns how many new ones came from others.
    pub fn refresh(&mut self, cx: &mut Context<Self>) -> usize {
        let messages = self.core.client.chat();
        let new = messages
            .iter()
            .rev()
            .take_while(|m| self.messages.last().is_none_or(|last| last.id != m.id))
            .filter(|m| m.participant_id != self.me)
            .count();
        // Whoever reads older messages stays there.
        let at_end = self.is_at_end();
        self.messages = messages;
        if at_end {
            self.scroll.scroll_to_bottom();
        }
        cx.notify();
        new
    }

    pub fn show_latest(&self) {
        self.scroll.scroll_to_bottom();
    }

    fn is_at_end(&self) -> bool {
        // The offset is negative and at most as far as there is to scroll.
        self.scroll.max_offset().y + self.scroll.offset().y < px(40.0)
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().trim().to_owned();
        if text.is_empty() || self.sending {
            return;
        }
        self.sending = true;
        self.problem = None;
        self.input.update(cx, |input, cx| input.set_text("", cx));
        self.scroll.scroll_to_bottom();
        let client = self.core.client.clone();
        let sent = text.clone();
        let sending = self
            .core
            .runtime
            .run(async move { client.send_chat(&sent).await });
        cx.spawn(async move |this, cx| {
            let result = sending.await;
            let _ = this.update(cx, |this, cx| {
                this.sending = false;
                if let Some(Err(error)) = result {
                    this.problem = Some(format!("Not sent. {}", error.user_message()).into());
                    // Nothing that was typed gets lost, not even what came after it.
                    this.input.update(cx, |input, cx| {
                        let rest = input.text().to_owned();
                        let all = [text.as_str(), rest.trim()].join(" ");
                        input.set_text(all.trim_end().to_owned(), cx);
                    });
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn message(&self, index: usize, cx: &App) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let message = &self.messages[index];
        let mine = message.participant_id == self.me;
        let first = index == 0
            || self.messages[index - 1].participant_id != message.participant_id
            || message
                .sent_at
                .saturating_sub(self.messages[index - 1].sent_at)
                > 5 * 60_000;
        div()
            .id(("message", index))
            .role(Role::ListItem)
            .aria_label(format!("{}: {}", message.display_name, message.text))
            .w_full()
            .flex()
            .flex_col()
            .when(mine, |this| this.items_end())
            .when(!mine, |this| this.items_start())
            .mt(px(if first { 12.0 } else { 3.0 }))
            .when(first && !mine, |this| {
                this.child(
                    div()
                        .mb(px(3.0))
                        .px_1()
                        .text_size(px(12.0))
                        .text_color(theme.muted)
                        .child(message.display_name.clone()),
                )
            })
            .child(
                div()
                    .max_w(px(240.0))
                    .px_3()
                    .py(px(7.0))
                    .rounded(px(16.0))
                    .text_size(px(14.0))
                    .line_height(px(19.0))
                    .bg(if mine { theme.accent } else { theme.secondary })
                    .text_color(if mine {
                        rgb(ON_ACCENT)
                    } else {
                        theme.foreground
                    })
                    .child(message.text.clone()),
            )
    }
}

impl Render for Chat {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let messages: Vec<_> = (0..self.messages.len())
            .map(|index| self.message(index, cx))
            .collect();
        let empty = messages.is_empty();
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_color(theme.foreground)
            .child(
                div()
                    .id("messages")
                    .role(Role::Log)
                    .aria_label("Messages")
                    .flex_1()
                    .min_h_0()
                    .px_4()
                    .pb_3()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .when(empty, |this| {
                        this.child(
                            div()
                                .pt_4()
                                .text_size(px(13.0))
                                .text_color(theme.muted)
                                .child("Nothing here yet. Messages stay in this room and are gone when it closes."),
                        )
                    })
                    .children(messages),
            )
            .children(self.problem.clone().map(|text| {
                div().px_4().pb_2().child(problem("chat-problem", text, cx))
            }))
            .child(
                div()
                    .px_3()
                    .pb_3()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(field("message", &self.input, cx).flex_1().min_w_0())
                    .child(round(
                        "send-message",
                        "Send",
                        Icon::Send,
                        Look::Plain,
                        cx,
                        cx.listener(|this, _, _, cx| this.send(cx)),
                    )),
            )
    }
}
