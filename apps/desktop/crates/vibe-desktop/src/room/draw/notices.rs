//! Short messages at the top, the newest below the others.

use super::PANEL_WIDTH;
use crate::assets::{Icon, icon};
use crate::room::RoomView;
use crate::room::notices::{Answer, Notice, Subject};
use crate::theme::theme;
use crate::ui::button::{Look, button, round};
use crate::ui::parts::{card, glass};
use crate::ui::places;
use crate::words;
use gpui::{Context, Div, FontWeight, Role, SharedString, Stateful, Window, div, prelude::*, px};

impl RoomView {
    pub(super) fn notices(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let mut states = self.call_states(cx);
        states.extend(self.photo_notice(cx));
        if self.notices.is_empty() && states.is_empty() {
            return None;
        }
        // Beside a panel that floats, where there is room, and over it where there is none.
        let covered = self.panel_shown().is_some() && !self.panel_beside(window);
        let left = f32::from(window.viewport_size().width) - PANEL_WIDTH - 12.0;
        let right = if covered && left > 340.0 {
            PANEL_WIDTH + 12.0
        } else {
            0.0
        };
        let notices = self.notices.iter().map(|notice| self.notice(notice, cx));
        Some(
            div()
                .absolute()
                .top(px(if self.header_shown() { 80.0 } else { 16.0 }))
                .left_0()
                .right(px(right))
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .children(states)
                .children(notices.collect::<Vec<_>>()),
        )
    }

    /// Why the call is not as good as it could be. Goes with the controls while a film runs: it
    /// can last for as long as the film does.
    fn call_states(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let Some(call) = self.call.view().filter(|_| self.controls_shown) else {
            return Vec::new();
        };
        let server = call.unreachable.then_some(words::NO_CALL_SERVER);
        let filming = self.room.call.members.iter().any(|member| member.video);
        let strain = words::strain(call.strain).filter(|_| filming && !self.is_audio_only(cx));
        let states = [("no-call-server", server), ("strain", strain)];
        let states = states
            .into_iter()
            .filter_map(|(id, text)| Some((id, text?)));
        states
            .map(|(id, text)| {
                glass(cx)
                    .id(id)
                    .children(places::mark_text(id, text))
                    .role(Role::Status)
                    .aria_label(text)
                    .mx_4()
                    .px_4()
                    .py_2()
                    .rounded_full()
                    .text_size(px(13.0))
                    .child(text)
            })
            .collect()
    }

    fn notice(&self, notice: &Notice, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme(cx);
        let about = notice.about;
        let (id, close) = match about {
            Subject::Room => ("notice", "dismiss-notice"),
            Subject::Call => ("call-notice", "dismiss-call-notice"),
            Subject::Chat => ("chat-notice", "dismiss-chat-notice"),
        };
        let answer = notice.answer.map(|answer| {
            let (id, label, look) = match answer {
                Answer::Settings(_) => ("open-settings", "Open settings", Look::Secondary),
                Answer::JoinCall => ("join-new-call", "Join", Look::Primary),
                Answer::Reply => ("reply", "Reply", Look::Secondary),
            };
            let answer = cx.listener(move |this, _, window, cx| this.answer(answer, window, cx));
            button(id, label, None, look, false, cx, answer)
        });
        let words: SharedString = match &notice.title {
            Some(title) => format!("{title}: {}", notice.text).into(),
            None => notice.text.clone(),
        };
        card(cx)
            .id(id)
            .children(places::mark_text(id, &words))
            .relative()
            .role(if notice.problem {
                Role::Alert
            } else {
                Role::Status
            })
            .aria_label(words)
            .occlude()
            .mx_4()
            .max_w(px(520.0))
            .pl_4()
            .pr_2()
            .py_1()
            .flex()
            .items_center()
            .gap_3()
            .when(notice.problem, |this| {
                this.child(icon(Icon::TriangleAlert).text_color(theme.destructive))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .py_2()
                    .text_size(px(14.0))
                    .line_height(px(19.0))
                    .children(notice.title.clone().map(|title| {
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title)
                    }))
                    .child(
                        div()
                            // Somebody can write a whole page.
                            .when(about == Subject::Chat, |this| this.line_clamp(2))
                            .child(notice.text.clone()),
                    ),
            )
            .children(answer)
            .child(round(
                close,
                "Close",
                Icon::X,
                Look::Plain,
                cx,
                cx.listener(move |this, _, _, cx| this.dismiss_notice(about, cx)),
            ))
    }
}
