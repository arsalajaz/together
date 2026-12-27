//! The person's own settings, and the room's for its host.

use super::{RoomView, Sheet};
use crate::preferences;
use crate::ui::text_input::{TextInput, TextInputEvent};
use gpui::{App, AppContext as _, Context, Entity, SharedString, Window};
use serde::de::IgnoredAny;
use serde_json::json;
use std::ops::RangeInclusive;
use vibe_protocol::limits::DISPLAY_NAME_MAX;
use vibe_protocol::room::{RoomSettings, RoomState, SMALLEST_ROOM};
use vibe_protocol::validate_display_name;

const RENAME: &str = "participant:update";
const LOCK: &str = "room:lock";
const UPDATE: &str = "room:settings:update";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    You,
    /// The host's.
    Room,
    Advanced,
}

pub struct Settings {
    tab: Tab,
    pub name: Entity<TextInput>,
    pub problem: Option<SharedString>,
}

impl Settings {
    pub fn new(cx: &mut App) -> Self {
        let name =
            cx.new(|cx| TextInput::new("What friends call you", "Your name", DISPLAY_NAME_MAX, cx));
        Self {
            tab: Tab::You,
            name,
            problem: None,
        }
    }
}

/// How large the room can be made. What is taken already cannot be taken away.
pub fn sizes(room: &RoomState) -> (RangeInclusive<u32>, u32) {
    let largest = room.participant_limit.max(room.settings.max_participants);
    let taken = room.participants.len() as u32;
    (SMALLEST_ROOM..=largest, taken.max(SMALLEST_ROOM))
}

/// Whether the host can let more people in.
pub fn can_grow(room: &RoomState) -> bool {
    room.settings.max_participants < room.participant_limit
}

/// The fields that `after` changes, and no others: somebody may be changing those elsewhere.
pub fn patch(before: &RoomSettings, after: &RoomSettings) -> Option<serde_json::Value> {
    let mut patch = serde_json::Map::new();
    if before.max_participants != after.max_participants {
        patch.insert("maxParticipants".into(), json!(after.max_participants));
    }
    for (name, before, after) in [
        (
            "hostOnlyControls",
            before.host_only_controls,
            after.host_only_controls,
        ),
        ("syncBuffering", before.sync_buffering, after.sync_buffering),
        ("autoSync", before.auto_sync, after.auto_sync),
    ] {
        if before != after {
            patch.insert(name.into(), json!(after));
        }
    }
    (!patch.is_empty()).then(|| json!({ "settings": patch }))
}

impl RoomView {
    pub(super) fn follow_name_field(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.subscribe_in(
            &self.settings.name,
            window,
            |this, _, event, _, cx| match event {
                TextInputEvent::Changed => {
                    this.settings.problem = None;
                    cx.notify();
                }
                TextInputEvent::Submitted => this.rename(cx),
            },
        )
        .detach();
    }

    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_at(Tab::You, window, cx);
    }

    pub(super) fn open_settings_at(
        &mut self,
        tab: Tab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.tab = tab;
        self.settings.problem = None;
        let name = self.my_name().to_owned();
        self.settings
            .name
            .update(cx, |input, cx| input.set_text(name, cx));
        self.open_sheet(Sheet::Settings, window, cx);
    }

    /// The room's settings are the host's. Whoever is not, or not any more, sees their own.
    pub(super) fn settings_tab(&self) -> Tab {
        match self.settings.tab {
            Tab::Room if !self.is_host() => Tab::You,
            tab => tab,
        }
    }

    pub(super) fn show_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.settings.tab = tab;
        cx.notify();
    }

    fn my_name(&self) -> &str {
        self.room
            .participant(&self.me)
            .map_or("", |me| &me.display_name)
    }

    pub(super) fn may_rename(&self, cx: &App) -> bool {
        let name = self.settings.name.read(cx).text().trim();
        !name.is_empty() && name != self.my_name() && !self.is_asking(RENAME)
    }

    pub(super) fn rename(&mut self, cx: &mut Context<Self>) {
        let name = match validate_display_name(self.settings.name.read(cx).text()) {
            Ok(name) => name,
            Err(message) => {
                self.settings.problem = Some(message.into());
                cx.notify();
                return;
            }
        };
        if !self.may_rename(cx) {
            return;
        }
        let payload = json!({ "displayName": name });
        self.ask_for::<IgnoredAny>(RENAME, payload, cx, move |this, result, cx| match result {
            // For the next room too, but only a name that the server took.
            Ok(_) => {
                preferences::choose(cx, |now| now.display_name = name);
                this.inform("Everyone sees your new name now.", cx);
            }
            Err(error) => this.settings.problem = Some(error.user_message().into()),
        });
    }

    // --- The room ---------------------------------------------------------------------------

    pub(super) fn is_changing_room(&self) -> bool {
        self.is_asking(LOCK) || self.is_asking(UPDATE)
    }

    pub(super) fn toggle_lock(&mut self, cx: &mut Context<Self>) {
        let locked = !self.room.settings.locked;
        self.ask(LOCK, json!({ "locked": locked }), cx);
    }

    /// Shows what the server says rather than what was asked for: the switch moves when it has
    /// happened.
    pub(super) fn change_room(
        &mut self,
        change: impl FnOnce(&mut RoomSettings),
        cx: &mut Context<Self>,
    ) {
        let mut after = self.room.settings.clone();
        change(&mut after);
        if let Some(patch) = patch(&self.room.settings, &after) {
            self.ask(UPDATE, patch, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::tests::room;

    #[test]
    fn sizes_go_from_two_to_what_the_server_allows() {
        let mut room = room(&["Arsal", "Sarah", "李"]);
        assert_eq!(sizes(&room), (2..=8, 3));
        room.participants.truncate(1);
        assert_eq!(sizes(&room), (2..=8, 2));
        // A server that says nothing about its limit still offers the size it has.
        room.participant_limit = 2;
        assert_eq!(sizes(&room), (2..=4, 2));
    }

    #[test]
    fn only_what_changed_is_sent() {
        let before = room(&["Arsal"]).settings;
        let mut after = before.clone();
        assert_eq!(patch(&before, &after), None);
        after.max_participants = 3;
        assert_eq!(
            patch(&before, &after),
            Some(json!({ "settings": { "maxParticipants": 3 } }))
        );
        after.max_participants = before.max_participants;
        after.auto_sync = false;
        after.host_only_controls = true;
        assert_eq!(
            patch(&before, &after),
            Some(json!({ "settings": { "autoSync": false, "hostOnlyControls": true } }))
        );
    }
}
