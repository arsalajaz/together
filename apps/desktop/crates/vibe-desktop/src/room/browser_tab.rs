//! One tab of this person's browser, with only its own sound. The extension there shares it as
//! the same person; this app says that it runs, and can stop it.

use super::RoomView;
use crate::words;
use gpui::Context;
use serde_json::json;
use vibe_protocol::room::{ClientKind, RoomState};
use vibe_protocol::{ParticipantId, SessionId};

const STOP: &str = "screen:stop";

fn tab_of<'a>(room: &'a RoomState, me: &ParticipantId) -> Option<&'a SessionId> {
    let (session, presenter, client) = room.screen.live()?;
    (presenter == me && client == ClientKind::Extension).then_some(session)
}

impl RoomView {
    /// The share that runs in this person's browser. Theirs, so there is nothing to watch.
    pub(super) fn shared_tab(&self) -> Option<&SessionId> {
        tab_of(&self.room, &self.me)
    }

    /// Whether the others see something of this person's, from here or from the browser.
    pub(super) fn is_sharing(&self) -> bool {
        self.sharing.is_live() || self.shared_tab().is_some()
    }

    /// Ends the share that runs: this person's tab, or as the host somebody else's.
    pub(super) fn end_share(&mut self, cx: &mut Context<Self>) {
        let Some((session, _, _)) = self.room.screen.live() else {
            return;
        };
        let payload = json!({ "sessionId": session });
        self.expect_the_end_of_the_tab();
        self.ask(STOP, payload, cx);
    }

    /// This person is about to end it, which needs no words afterwards.
    pub(super) fn expect_the_end_of_the_tab(&mut self) {
        self.sharing.ended_here = self.shared_tab().cloned();
    }

    pub(super) fn is_ending_share(&self) -> bool {
        self.is_asking(STOP)
    }

    /// Whether the share sheet explains how to share a tab, instead of what else there is.
    pub(super) fn offer_tab(&mut self, offered: bool, cx: &mut Context<Self>) {
        self.sharing.tab = offered;
        cx.notify();
    }

    /// The tab was chosen in the browser, or its share ended there or for the whole room.
    pub(super) fn follow_tab(&mut self, before: &RoomState, cx: &mut Context<Self>) {
        let was = tab_of(before, &self.me);
        let is = self.shared_tab();
        if was == is {
        } else if is.is_some() {
            // One share at a time, and the browser was first.
            self.give_up_sharing(cx);
        } else if self.sharing.ended_here.take().as_ref() != was {
            self.inform(words::share_over(&self.room, &self.me, "tab"), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::tests::{person, room};

    #[test]
    fn only_the_own_browser_shares_a_tab_of_this_person() {
        let mut room = room(&["Arsal", "Sarah"]);
        let [me, sarah] = [0, 1].map(|index| room.participants[index].id.clone());
        assert_eq!(tab_of(&room, &me), None);
        person::shares(&mut room, 0);
        assert_eq!(tab_of(&room, &me), None, "from the app itself");
        room.screen.presenter_client = Some(ClientKind::Extension);
        assert!(tab_of(&room, &me).is_some());
        assert_eq!(tab_of(&room, &sarah), None, "a share to watch");
    }
}
