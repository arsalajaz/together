//! The invitation: a link that others only need to open.

use super::{RoomView, Sheet};
use crate::clipboard;
use crate::system_share;
use crate::ui::text_input::TextInput;
use gpui::{App, AppContext as _, Context, Entity, Focusable as _, Pixels, Point, Task, Window};
use std::time::Duration;
use vibe_protocol::invite::invite_link;
use vibe_protocol::room::RoomState;

const COPIED: Duration = Duration::from_secs(2);

/// Why somebody with the link cannot come in now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Obstacle {
    Locked,
    Full,
}

pub struct Invitation {
    pub link: Entity<TextInput>,
    /// Runs for as long as the interface says that the link was copied.
    copied: Option<Task<()>>,
    /// The clipboard could not be used.
    pub failed: bool,
}

impl Invitation {
    pub fn new(link: String, cx: &mut App) -> Self {
        Self {
            link: cx.new(|cx| TextInput::fixed(link, "Invitation link", cx)),
            copied: None,
            failed: false,
        }
    }

    pub fn is_copied(&self) -> bool {
        self.copied.is_some()
    }
}

pub fn obstacle(room: &RoomState) -> Option<Obstacle> {
    if room.settings.locked {
        Some(Obstacle::Locked)
    } else if room.participants.len() as u32 >= room.settings.max_participants {
        Some(Obstacle::Full)
    } else {
        None
    }
}

impl RoomView {
    pub(super) fn link(&self) -> String {
        invite_link(&self.core.client.config().web_url, &self.room.id)
    }

    /// Copies the link and shows it, with other ways to send it.
    pub(super) fn invite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.invitation.failed = false;
        self.open_sheet(Sheet::Invite, window, cx);
        // A link that lets nobody in should not be sent by accident.
        if obstacle(&self.room).is_some() {
            self.invitation.copied = None;
        } else {
            self.copy_link(window, cx);
        }
    }

    /// Without a look at it, unless there is something to know.
    pub(super) fn copy_invitation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.invitation.failed = false;
        if obstacle(&self.room).is_some() || !self.copy_link(window, cx) {
            self.open_sheet(Sheet::Invite, window, cx);
            self.select_link(window, cx);
        }
        self.touch(cx);
    }

    pub(super) fn copy_link(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let copied = clipboard::copy(&self.link(), cx);
        self.invitation.failed = !copied;
        self.invitation.copied = copied.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(COPIED).await;
                let _ = this.update(cx, |this, cx| {
                    this.invitation.copied = None;
                    cx.notify();
                });
            })
        });
        if !copied {
            self.select_link(window, cx);
        }
        cx.notify();
        copied
    }

    /// So that it can be copied by hand.
    fn select_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = &self.invitation.link;
        window.focus(&link.focus_handle(cx), cx);
        link.update(cx, |link, cx| link.select_everything(window, cx));
    }

    pub(super) fn send_link(
        &mut self,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if system_share::offer(&self.link(), place, window).is_none() {
            self.copy_link(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::tests::room;

    #[test]
    fn a_link_that_lets_nobody_in_says_why() {
        let mut room = room(&["Arsal", "Sarah"]);
        assert_eq!(obstacle(&room), None);
        room.settings.max_participants = 2;
        assert_eq!(obstacle(&room), Some(Obstacle::Full));
        // Making room would not help while it is locked.
        room.settings.locked = true;
        assert_eq!(obstacle(&room), Some(Obstacle::Locked));
    }
}
