//! The chat beside the film.

use crate::assets::Icon;
use crate::clock::time_of_day;
use crate::core::Core;
use crate::theme::{ON_ACCENT, theme};
use crate::ui::button::{Look, round};
use crate::ui::parts::{field, problem};
use crate::ui::text_input::{TextInput, TextInputEvent};
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, Role, ScrollHandle, SharedString, Window, div,
    prelude::*, px, rgb,
};
use std::collections::HashSet;
use vibe_protocol::ParticipantId;
use vibe_protocol::chat::ChatMessage;
use vibe_protocol::limits::CHAT_MESSAGE_MAX;

/// Messages of one person that are this close together share one name and time.
const TOGETHER_MS: u64 = 2 * 60 * 1_000;

/// What others wrote since the last look.
pub struct News {
    pub count: usize,
    pub last: ChatMessage,
}

/// A message the way it is shown.
struct Line {
    message: ChatMessage,
    /// Only over the first of some that belong together.
    time: Option<SharedString>,
}

fn lines(messages: Vec<ChatMessage>) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::with_capacity(messages.len());
    for message in messages {
        let goes_on = lines.last().is_some_and(|Line { message: last, .. }| {
            last.participant_id == message.participant_id
                && message.sent_at.saturating_sub(last.sent_at) < TOGETHER_MS
        });
        let time = (!goes_on).then(|| time_of_day(message.sent_at).into());
        lines.push(Line { message, time });
    }
    lines
}

/// What is in `messages`, not in `known`, and not from `me`.
fn news(known: &[Line], messages: &[ChatMessage], me: &ParticipantId) -> Option<News> {
    let known: HashSet<&str> = known.iter().map(|line| line.message.id.as_str()).collect();
    let mut new = messages
        .iter()
        .filter(|m| m.participant_id != *me && !known.contains(m.id.as_str()));
    let first = new.next()?;
    let (count, last) = new.fold((1, first), |(count, _), message| (count + 1, message));
    Some(News {
        count,
        last: last.clone(),
    })
}

pub struct Chat {
    core: Core,
    me: ParticipantId,
    lines: Vec<Line>,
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
        let lines = lines(core.client.chat());
        let scroll = ScrollHandle::new();
        scroll.scroll_to_bottom();
        Self {
            core,
            me,
            lines,
            input,
            scroll,
            sending: false,
            problem: None,
        }
    }

    /// Reads the messages again. The ones that a reconnect repeats are not new.
    pub fn refresh(&mut self, cx: &mut Context<Self>) -> Option<News> {
        let messages = self.core.client.chat();
        let news = news(&self.lines, &messages, &self.me);
        // Whoever reads older messages stays there.
        let at_end = self.is_at_end();
        self.lines = lines(messages);
        if at_end {
            self.scroll.scroll_to_bottom();
        }
        cx.notify();
        news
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
        let Line { message, time } = &self.lines[index];
        let mine = message.participant_id == self.me;
        let name = if mine { "You" } else { &message.display_name };
        let label = match time {
            Some(time) => format!("{name}, {time}: {}", message.text),
            None => format!("{name}: {}", message.text),
        };
        div()
            .id(("message", index))
            .role(Role::ListItem)
            .aria_label(label)
            .w_full()
            .flex()
            .flex_col()
            .when(mine, |this| this.items_end())
            .when(!mine, |this| this.items_start())
            .mt(px(if time.is_some() { 12.0 } else { 3.0 }))
            .children(time.clone().map(|time| {
                div()
                    .mb(px(3.0))
                    .px_1()
                    .max_w_full()
                    .flex()
                    .gap_2()
                    .text_size(px(12.0))
                    .text_color(theme.muted)
                    .when(!mine, |this| {
                        let name = div().min_w_0().truncate();
                        this.child(name.child(message.display_name.clone()))
                    })
                    .child(div().flex_none().child(time))
            }))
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
        let messages: Vec<_> = (0..self.lines.len())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn message(n: u64, person: char, sent_at: u64) -> ChatMessage {
        ChatMessage {
            id: format!("message-{n:04}"),
            participant_id: ParticipantId::parse(&person.to_string().repeat(16)).expect("valid"),
            display_name: person.to_string(),
            text: n.to_string(),
            sent_at,
        }
    }

    #[test]
    fn messages_of_one_person_within_two_minutes_belong_together() {
        let shown = lines(vec![
            message(1, 'a', 1_000),
            message(2, 'a', 1_000 + TOGETHER_MS - 1),
            message(3, 'a', 1_000 + 2 * TOGETHER_MS - 1),
            message(4, 'b', 1_000 + 2 * TOGETHER_MS),
            message(5, 'a', 1_000 + 2 * TOGETHER_MS + 1),
        ]);
        let headed: Vec<bool> = shown.iter().map(|line| line.time.is_some()).collect();
        assert_eq!(headed, [true, false, true, true, true]);
    }

    #[test]
    fn only_what_others_wrote_since_is_news() {
        let me = ParticipantId::parse(&"a".repeat(16)).expect("valid");
        let known = lines(vec![message(1, 'b', 1), message(2, 'a', 2)]);
        let mut all: Vec<_> = known.iter().map(|line| line.message.clone()).collect();
        assert!(news(&known, &all, &me).is_none(), "history again");
        all.push(message(5, 'a', 5));
        assert!(news(&known, &all, &me).is_none(), "their own");
        // Written while this computer was away, and sorted in before the own one.
        all.insert(2, message(3, 'b', 3));
        all.insert(3, message(4, 'c', 4));
        let news = news(&known, &all, &me).expect("two messages");
        assert_eq!((news.count, news.last.text.as_str()), (2, "4"));
        // The oldest are forgotten at some point. That makes nothing new.
        assert!(super::news(&known, &all[1..2], &me).is_none());
    }
}
