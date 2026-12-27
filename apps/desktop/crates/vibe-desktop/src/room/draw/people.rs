//! The list of people, and what can be done about each of them.

use crate::assets::{Icon, icon};
use crate::preferences::preferences;
use crate::room::RoomView;
use crate::room::people::Action;
use crate::theme::theme;
use crate::ui::button::{Look, button, round};
use crate::ui::parts::avatar;
use crate::ui::places;
use crate::words;
use gpui::{Context, Div, FontWeight, Role, Stateful, div, prelude::*, px};
use vibe_protocol::room::{Participant, ParticipantStatus};

impl RoomView {
    pub(super) fn people_list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme(cx);
        let people = &self.room.participants;
        let count = format!(
            "{} of {}",
            people.len(),
            self.room.settings.max_participants.max(people.len() as u32)
        );
        div()
            .id("people-list")
            .size_full()
            .px_3()
            .pb_3()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .id("people-count")
                    .role(Role::Status)
                    .aria_label(format!("{count} places are taken"))
                    .px_2()
                    .pb_1()
                    .text_size(px(13.0))
                    .text_color(theme.muted)
                    .child(format!("{count} here")),
            )
            .child(
                div()
                    .id("people")
                    .role(Role::List)
                    .aria_label("People in this room")
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(
                        people
                            .iter()
                            .enumerate()
                            .map(|(index, person)| self.person(index, person, cx)),
                    ),
            )
            .when(people.len() == 1, |this| {
                this.child(
                    div()
                        .px_2()
                        .text_size(px(13.0))
                        .text_color(theme.muted)
                        .child("It’s just you so far. Invite someone to join you."),
                )
            })
            .when(preferences(cx).connection_details, |this| {
                this.child(self.diagnostics(cx))
            })
    }

    fn person(
        &self,
        index: usize,
        person: &Participant,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let connected = person.status == ParticipantStatus::Connected;
        let own = person.id == self.me;
        let actions = self.actions_for(person);
        let open = !actions.is_empty() && self.person_open.as_ref() == Some(&person.id);
        let in_call = self.room.call.member(&person.id);
        let small = |picture| icon(picture).size(px(14.0));
        let name = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_size(px(14.0))
            .font_weight(FontWeight::MEDIUM)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(person.display_name.clone()),
            )
            .when(own, |this| {
                this.child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::NORMAL)
                        .text_color(theme.muted)
                        .child("(You)"),
                )
            })
            .when(person.has_extension(), |this| {
                this.child(small(Icon::Puzzle).text_color(theme.muted))
            })
            .children(in_call.map(|member| {
                if member.audio {
                    small(Icon::Mic).text_color(theme.success)
                } else {
                    small(Icon::MicOff).text_color(theme.muted)
                }
            }));
        let face = div()
            .relative()
            .flex_none()
            .child(
                avatar(&person.display_name, px(36.0), cx)
                    .when(!connected, |this| this.opacity(0.5)),
            )
            .child(
                div()
                    .absolute()
                    .right(px(-2.0))
                    .bottom(px(-2.0))
                    .size(px(12.0))
                    .rounded_full()
                    .border_2()
                    .border_color(theme.card)
                    .bg(if connected {
                        theme.success
                    } else {
                        theme.muted
                    }),
            );
        let id = person.id.clone();
        let more = (!actions.is_empty()).then(|| {
            round(
                format!("person-{index}-actions"),
                format!("Actions for {}", person.display_name),
                Icon::Ellipsis,
                if open { Look::Secondary } else { Look::Plain },
                cx,
                cx.listener(move |this, _, _, cx| this.toggle_person(&id, cx)),
            )
            .size(px(36.0))
            .aria_expanded(open)
        });
        div()
            .id(("person", index))
            .children(places::mark(format!("person-{index}")))
            .role(Role::ListItem)
            .aria_label(words::describe_person(person, &self.room, &self.me))
            .relative()
            .flex()
            .flex_col()
            .p_2()
            .rounded(px(14.0))
            .when(open, |this| this.bg(theme.glass_hover))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(face)
                    .child(
                        div().flex_1().min_w_0().child(name).child(
                            div()
                                .truncate()
                                .text_size(px(12.0))
                                .text_color(theme.muted)
                                .child(words::presence(person, &self.room, &self.me)),
                        ),
                    )
                    .children(more),
            )
            .when(open, |this| {
                this.child(self.person_actions(index, person, &actions, cx))
            })
    }

    fn person_actions(
        &self,
        index: usize,
        person: &Participant,
        actions: &[Action],
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = theme(cx);
        let busy = self.is_acting();
        let ends = self.room.screen.live().map(|(_, presenter, _)| {
            if *presenter == self.me {
                "This ends your share. They choose what to show.".to_owned()
            } else {
                let name = words::name_of(&self.room, presenter);
                format!(
                    "This ends {name}’s share. {} chooses what to show.",
                    person.display_name
                )
            }
        });
        let mut list = div().flex().flex_col().gap_1().pt_2();
        for action in actions {
            let (name, label, picture, look) = match action {
                Action::AskToShare => ("ask", "Ask to share", Icon::MonitorUp, Look::Secondary),
                Action::MakeHost => ("host", "Make host", Icon::Crown, Look::Secondary),
                Action::Remove => ("remove", "Remove", Icon::UserMinus, Look::Destructive),
            };
            let (action, id) = (*action, person.id.clone());
            list = list.child(
                button(
                    format!("person-{index}-{name}"),
                    label,
                    Some(picture),
                    look,
                    busy,
                    cx,
                    cx.listener(move |this, _, _, cx| this.act(action, &id, cx)),
                )
                .aria_description(match (action, &ends) {
                    (Action::AskToShare, Some(ends)) => ends.clone(),
                    _ => person.display_name.clone(),
                })
                .w_full()
                .h(px(36.0)),
            );
            if let (Action::AskToShare, Some(ends)) = (action, &ends) {
                list = list.child(
                    div()
                        .px_2()
                        .pb_1()
                        .text_center()
                        .text_size(px(12.0))
                        .text_color(theme.muted)
                        .child(ends.clone()),
                );
            }
        }
        list
    }
}
