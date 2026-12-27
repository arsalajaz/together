//! Who is in the room, and what the host and the presenter can do about it.

use super::RoomView;
use gpui::Context;
use serde_json::json;
use vibe_protocol::ParticipantId;
use vibe_protocol::room::{Participant, ParticipantStatus, RoomState, ViewingMode};

const PRESENT: &str = "screen:presenter:change";
const TRANSFER: &str = "room:owner:transfer";
const REMOVE: &str = "participant:remove";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// They choose whether to, and what.
    AskToShare,
    MakeHost,
    Remove,
}

/// What `me` can do about `person` now. The server decides the same way; this only keeps what it
/// would refuse off the screen.
pub fn actions(room: &RoomState, me: &ParticipantId, person: &Participant) -> Vec<Action> {
    if &person.id == me {
        return Vec::new();
    }
    let host = room.owner_id.as_ref() == Some(me);
    let presenter = room.screen.live().map(|(_, presenter, _)| presenter);
    let mut actions = Vec::new();
    let may_ask = host || presenter.is_none_or(|presenter| presenter == me);
    if room.mode == ViewingMode::Screen
        && person.status == ParticipantStatus::Connected
        && presenter != Some(&person.id)
        && may_ask
    {
        actions.push(Action::AskToShare);
    }
    if host {
        actions.extend([Action::MakeHost, Action::Remove]);
    }
    actions
}

impl RoomView {
    pub(super) fn actions_for(&self, person: &Participant) -> Vec<Action> {
        actions(&self.room, &self.me, person)
    }

    pub(super) fn is_acting(&self) -> bool {
        [PRESENT, TRANSFER, REMOVE]
            .into_iter()
            .any(|event| self.is_asking(event))
    }

    /// Shows or hides what can be done about somebody.
    pub(super) fn toggle_person(&mut self, id: &ParticipantId, cx: &mut Context<Self>) {
        self.person_open = (self.person_open.as_ref() != Some(id)).then(|| id.clone());
        cx.notify();
    }

    pub(super) fn act(&mut self, action: Action, id: &ParticipantId, cx: &mut Context<Self>) {
        // The room may have changed since this was drawn.
        let Some(person) = self.room.participant(id) else {
            return;
        };
        if !self.actions_for(person).contains(&action) {
            return;
        }
        let name = person.display_name.clone();
        let payload = json!({ "participantId": id });
        self.person_open = None;
        match action {
            Action::AskToShare => self.ask_then(PRESENT, payload, cx, move |this, cx| {
                this.inform(format!("Asked {name} to share."), cx);
            }),
            Action::MakeHost => self.ask_then(TRANSFER, payload, cx, move |this, cx| {
                this.inform(format!("{name} is the host now."), cx);
            }),
            Action::Remove => self.ask(REMOVE, payload, cx),
        }
    }

    /// Somebody came, left, or has another role: what was open may not be possible any more.
    pub(super) fn follow_people(&mut self, before: &RoomState, cx: &mut Context<Self>) {
        let open = self
            .person_open
            .as_ref()
            .and_then(|id| self.room.participant(id));
        if open.is_none_or(|person| self.actions_for(person).is_empty()) {
            self.person_open = None;
        }
        if self.is_host() && before.owner_id.as_ref() != Some(&self.me) {
            self.inform("You’re the host now.", cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::tests::{person, room};
    use Action::{AskToShare, MakeHost, Remove};

    #[test]
    fn the_host_can_do_everything_about_others_and_nothing_about_themselves() {
        let room = room(&["Arsal", "Sarah", "李"]);
        let [me, sarah] = [0, 1].map(|index| &room.participants[index]);
        assert_eq!(
            actions(&room, &me.id, sarah),
            [AskToShare, MakeHost, Remove]
        );
        assert_eq!(actions(&room, &me.id, me), []);
    }

    #[test]
    fn a_guest_asks_only_while_nobody_else_shares() {
        let mut room = room(&["Arsal", "Sarah", "李"]);
        let [host, me, other] = [0, 1, 2].map(|index| room.participants[index].clone());
        assert_eq!(actions(&room, &me.id, &other), [AskToShare]);
        person::shares(&mut room, 0);
        assert_eq!(actions(&room, &me.id, &other), []);
        assert_eq!(actions(&room, &me.id, &host), []);
        // Whoever shares can pass it on. Whoever is sharing is not asked to.
        person::shares(&mut room, 1);
        assert_eq!(actions(&room, &me.id, &other), [AskToShare]);
        assert_eq!(actions(&room, &host.id, &me), [MakeHost, Remove]);
        assert_eq!(
            actions(&room, &host.id, &other),
            [AskToShare, MakeHost, Remove]
        );
    }

    #[test]
    fn nobody_is_asked_while_away_or_while_netflix_is_on() {
        let mut room = room(&["Arsal", "Sarah"]);
        let me = room.participants[0].id.clone();
        room.participants[1].status = ParticipantStatus::Disconnected;
        assert_eq!(
            actions(&room, &me, &room.participants[1]),
            [MakeHost, Remove]
        );
        room.participants[1].status = ParticipantStatus::Connected;
        room.mode = ViewingMode::Netflix;
        assert_eq!(
            actions(&room, &me, &room.participants[1]),
            [MakeHost, Remove]
        );
    }
}
