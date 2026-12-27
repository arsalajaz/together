//! The Vibe extension in this person's browser. It does what an app cannot: it keeps Netflix's
//! own player in step, and shares a single tab. It takes part as the same person, who carries a
//! code from here to there: no login, session or link ever leaves the app for it.

use super::RoomView;
use crate::{clipboard, links};
use gpui::{Context, Task};
use serde_json::json;
use std::time::Duration;
use vibe_protocol::playback::PairingCode;
use vibe_protocol::room::RoomState;

const PAIR: &str = "pairing:create";
const END: &str = "pairing:end";
const COPIED: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Companion {
    pub code: Code,
    /// Runs for as long as the interface says that the code was copied.
    copied: Option<Task<()>>,
}

#[derive(Default)]
pub enum Code {
    #[default]
    None,
    Shown {
        code: PairingCode,
        _until: Task<()>,
    },
    RanOut,
}

impl Companion {
    pub fn is_copied(&self) -> bool {
        self.copied.is_some()
    }
}

impl RoomView {
    /// An extension takes part as this person now.
    pub(super) fn has_extension(&self) -> bool {
        self.is_with_extension(&self.room)
    }

    fn is_with_extension(&self, room: &RoomState) -> bool {
        room.participant(&self.me)
            .is_some_and(|me| me.has_extension())
    }

    pub(super) fn is_pairing(&self) -> bool {
        self.is_asking(PAIR)
    }

    /// Asks for a code and shows it. The one before stops working.
    pub(super) fn show_code(&mut self, cx: &mut Context<Self>) {
        self.ask_for::<PairingCode>(PAIR, json!({}), cx, |this, answer, cx| match answer {
            Ok(code) => this.put_code(code, cx),
            Err(error) => this.complain(error.user_message(), cx),
        });
    }

    fn put_code(&mut self, code: PairingCode, cx: &mut Context<Self>) {
        let now = self.core.client.server_now();
        let left = Duration::from_millis(code.expires_at.saturating_sub(now));
        let until = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(left).await;
            let _ = this.update(cx, |this, cx| {
                this.companion.code = Code::RanOut;
                cx.notify();
            });
        });
        self.companion = Companion {
            code: Code::Shown {
                code,
                _until: until,
            },
            copied: None,
        };
    }

    pub(super) fn copy_code(&mut self, cx: &mut Context<Self>) {
        let Code::Shown { code, .. } = &self.companion.code else {
            return;
        };
        if !clipboard::copy(&code.in_parts(), cx) {
            return; // It is on the screen, to be typed.
        }
        self.companion.copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED).await;
            let _ = this.update(cx, |this, cx| {
                this.companion.copied = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn is_disconnecting(&self) -> bool {
        self.is_asking(END)
    }

    /// The extension has to be given another code before it can come back.
    pub(super) fn disconnect_extension(&mut self, cx: &mut Context<Self>) {
        self.ask(END, json!({}), cx);
    }

    /// The page of the web app that explains how to get it.
    pub(super) fn get_extension(&self, cx: &Context<Self>) {
        let mut page = self.core.client.config().web_url.clone();
        page.set_path("extension");
        links::open(page.as_str(), cx);
    }

    pub(super) fn follow_companion(&mut self, before: &RoomState, cx: &mut Context<Self>) {
        if self.has_extension() && !self.is_with_extension(before) {
            // Used, so it is of no use any more.
            let was_shown = !matches!(self.companion.code, Code::None);
            self.companion = Companion::default();
            if was_shown {
                self.inform("Your browser is connected.", cx);
            }
        }
    }
}
