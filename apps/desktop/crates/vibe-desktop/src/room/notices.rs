//! Short messages over the room, and what can be done about them.

use super::{Panel, RoomView};
use crate::{links, words};
use gpui::{Context, SharedString, Task, Window};
use std::time::Duration;
use vibe_protocol::ParticipantId;
use vibe_protocol::chat::ChatMessage;
use vibe_protocol::room::RoomState;

const TIME: Duration = Duration::from_secs(6);

/// There is one notice about each of these at a time. A newer one takes its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    Room,
    Call,
    Chat,
}

/// The button of a notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Opens this page of the system's settings.
    Settings(&'static str),
    /// Only opens the lobby: nobody joins a call without a last look.
    JoinCall,
    Reply,
}

pub struct Notice {
    pub about: Subject,
    pub title: Option<SharedString>,
    pub text: SharedString,
    pub problem: bool,
    pub answer: Option<Answer>,
    _timer: Task<()>,
}

/// Who began a call that was not there before, unless it was `me`.
fn new_caller<'a>(
    before: &RoomState,
    room: &'a RoomState,
    me: &ParticipantId,
) -> Option<&'a ParticipantId> {
    let first = &room.call.members.first()?.participant_id;
    (before.call.members.is_empty() && first != me).then_some(first)
}

impl RoomView {
    pub(super) fn inform(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.show_notice(Subject::Room, None, text.into(), false, None, cx);
    }

    pub(super) fn complain(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.show_notice(Subject::Room, None, text.into(), true, None, cx);
    }

    /// Something that is not allowed, with the page where it can be.
    pub(super) fn complain_about_access(
        &mut self,
        text: impl Into<SharedString>,
        page: &'static str,
        cx: &mut Context<Self>,
    ) {
        let answer = Some(Answer::Settings(page));
        self.show_notice(Subject::Room, None, text.into(), true, answer, cx);
    }

    fn show_notice(
        &mut self,
        about: Subject,
        title: Option<SharedString>,
        text: SharedString,
        problem: bool,
        answer: Option<Answer>,
        cx: &mut Context<Self>,
    ) {
        // Longer where there is something to do about it.
        let time = if problem || answer.is_some() {
            TIME * 2
        } else {
            TIME
        };
        let notice = Notice {
            about,
            title,
            text,
            problem,
            answer,
            _timer: cx.spawn(async move |this, cx| {
                cx.background_executor().timer(time).await;
                let _ = this.update(cx, |this, cx| this.dismiss_notice(about, cx));
            }),
        };
        self.notices.retain(|notice| notice.about != about);
        self.notices.push(notice);
        // What others write or do is no reason to cover the film with the controls.
        if about == Subject::Room {
            self.touch(cx);
        }
        cx.notify();
    }

    pub(super) fn dismiss_notice(&mut self, about: Subject, cx: &mut Context<Self>) {
        let before = self.notices.len();
        self.notices.retain(|notice| notice.about != about);
        if self.notices.len() != before {
            cx.notify();
        }
    }

    /// What went wrong has worked now.
    pub(super) fn withdraw_complaint(&mut self, cx: &mut Context<Self>) {
        let old = |notice: &Notice| notice.about == Subject::Room && notice.problem;
        if self.notices.iter().any(old) {
            self.dismiss_notice(Subject::Room, cx);
        }
    }

    pub(super) fn answer(&mut self, answer: Answer, window: &mut Window, cx: &mut Context<Self>) {
        match answer {
            Answer::Settings(page) => links::open(page, cx),
            Answer::JoinCall => self.open_lobby(false, window, cx),
            Answer::Reply => self.open_panel(Panel::Chat, window, cx),
        }
    }

    /// Says what others did, where it is not obvious from the picture.
    pub(super) fn announce(&mut self, before: &RoomState, cx: &mut Context<Self>) {
        let room = self.room.clone();
        for person in &room.participants {
            if person.id != self.me && before.participant(&person.id).is_none() {
                self.inform(format!("{} joined.", person.display_name), cx);
            }
        }
        for person in &before.participants {
            if room.participant(&person.id).is_none() {
                self.inform(format!("{} left.", person.display_name), cx);
            }
        }
        let invited = room.screen.invited_presenter_id.as_ref() == Some(&self.me);
        if invited && before.screen.invited_presenter_id.as_ref() != Some(&self.me) {
            self.inform("It’s your turn to share.", cx);
        }
        if room.call.members.is_empty() {
            self.dismiss_notice(Subject::Call, cx);
        } else if let Some(caller) = new_caller(before, &room, &self.me)
            && !self.call.is_joining()
        {
            let title = format!("{} started a call", words::name_of(&room, caller));
            self.show_notice(
                Subject::Call,
                Some(title.into()),
                "Hop in to talk while you watch.".into(),
                false,
                Some(Answer::JoinCall),
                cx,
            );
        }
    }

    pub(super) fn announce_message(&mut self, message: ChatMessage, cx: &mut Context<Self>) {
        self.show_notice(
            Subject::Chat,
            Some(message.display_name.into()),
            message.text.into(),
            false,
            Some(Answer::Reply),
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::tests::{person, room};

    #[test]
    fn a_call_is_news_once_and_only_when_somebody_else_began_it() {
        let quiet = room(&["Arsal", "Sarah", "李"]);
        let [me, sarah] = [0, 1].map(|index| quiet.participants[index].id.clone());
        let mut one = quiet.clone();
        person::talk(&mut one, &[1]);
        let mut two = quiet.clone();
        person::talk(&mut two, &[1, 2]);
        assert_eq!(new_caller(&quiet, &one, &me), Some(&sarah));
        assert_eq!(new_caller(&quiet, &one, &sarah), None, "their own call");
        assert_eq!(new_caller(&one, &two, &me), None, "it was there before");
        assert_eq!(new_caller(&two, &two, &me), None, "a reconnect");
        assert_eq!(new_caller(&two, &quiet, &me), None, "it is over");
    }
}
