//! What the room watches: somebody's screen, or Netflix.

use super::{RoomView, Sheet, share};
use crate::words;
use gpui::{Context, Window};
use vibe_media::ShareEnd;
use vibe_protocol::room::{RoomState, ViewingMode};

const CHANGE: &str = "room:mode:change";

impl RoomView {
    /// Whether this person decides what is on. The host may have kept that to themselves.
    pub(super) fn can_control(&self) -> bool {
        self.is_host() || !self.room.settings.host_only_controls
    }

    pub(super) fn is_changing_mode(&self) -> bool {
        self.is_asking(CHANGE)
    }

    /// Asks first when that ends this person's share.
    pub(super) fn change_mode(
        &mut self,
        mode: ViewingMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.room.mode == mode || self.leaving {
            return;
        }
        if !self.can_control() {
            self.inform(words::only_host_switches(&self.room), cx);
        } else if self.is_sharing() {
            self.open_sheet(Sheet::Mode(mode), window, cx);
        } else {
            self.switch_mode(mode, cx);
        }
    }

    /// Stops the share, as agreed in the sheet, before the room is asked: it ends as something
    /// this person did rather than as something that was cut off.
    pub(super) fn confirm_mode(
        &mut self,
        mode: ViewingMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_sheet(window, cx);
        let Some(live) = self.sharing.live() else {
            self.expect_the_end_of_the_tab();
            self.switch_mode(mode, cx);
            return;
        };
        let mut view = live.presenter.view();
        live.presenter.stop(ShareEnd::Stopped);
        let stopped = self.core.runtime.run(async move {
            let ended = view.wait_for(|view| view.ended.is_some());
            let _ = tokio::time::timeout(share::STOPPING, ended).await;
        });
        cx.spawn(async move |this, cx| {
            stopped.await;
            let _ = this.update(cx, |this, cx| this.switch_mode(mode, cx));
        })
        .detach();
        cx.notify();
    }

    fn switch_mode(&mut self, mode: ViewingMode, cx: &mut Context<Self>) {
        self.ask(CHANGE, serde_json::json!({ "mode": mode }), cx);
    }

    /// Somebody switched what the room watches. A share that runs ends by itself, because the
    /// room ends it. The call goes on.
    pub(super) fn follow_mode(&mut self, before: &RoomState, cx: &mut Context<Self>) {
        if self.room.mode == before.mode {
            return;
        }
        if self.cannot_share().is_some() {
            self.abandon_share(cx);
        }
        // What it asked about has been decided, by this person or by somebody else.
        if matches!(self.sheet, Some(Sheet::Mode(_))) {
            self.put_sheet(None, cx);
            self.focus_before = None;
        }
    }
}
