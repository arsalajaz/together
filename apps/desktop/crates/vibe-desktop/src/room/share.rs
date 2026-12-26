//! Sharing a window or a display.

use super::{RoomView, Sheet};
use crate::devices::{Choice, Shared};
use crate::words;
use futures_channel::mpsc;
use futures_util::StreamExt;
use futures_util::future::{Either, select};
use futures_util::stream::pending;
use gpui::{Context, Task, Window};
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;
use vibe_capture::{CaptureEnd, CaptureError, SoundScope, SourceKind};
use vibe_media::{MediaError, Presenter, PresenterView, ShareEnd};
use vibe_protocol::ParticipantId;
use vibe_protocol::quality::{PresetId, QualitySettings};

/// Longer than stopping ever takes.
const STOPPING: Duration = Duration::from_secs(2);

/// What a person can choose from, for the content rather than for the technology.
pub const QUALITIES: [(PresetId, &str, &str); 3] = [
    (
        PresetId::P1080F60,
        "Best",
        "1080p, 60 frames a second. For films, games and sport.",
    ),
    (
        PresetId::P1080F30,
        "Lighter",
        "1080p, 30 frames a second. For slower computers.",
    ),
    (
        PresetId::P720F30,
        "Slow internet",
        "720p, 30 frames a second. Needs the least.",
    ),
];

pub struct Live {
    pub presenter: Presenter,
    pub view: PresenterView,
    pub shared: Shared,
    pub sound_on: bool,
    pub stopping: bool,
}

pub enum Phase {
    Off,
    /// The system's chooser is open.
    Choosing,
    Starting,
    Live(Live),
}

pub struct Sharing {
    pub phase: Phase,
    pub with_sound: bool,
    pub quality: PresetId,
    /// Windows has no chooser of its own for this: what the sheet lists.
    #[cfg(target_os = "windows")]
    pub sources: Vec<vibe_capture::ScreenPick>,
    work: Option<Task<()>>,
}

impl Sharing {
    pub fn new() -> Self {
        Self {
            phase: Phase::Off,
            with_sound: true,
            quality: PresetId::P1080F60,
            #[cfg(target_os = "windows")]
            sources: Vec::new(),
            work: None,
        }
    }

    pub fn live(&self) -> Option<&Live> {
        match &self.phase {
            Phase::Live(live) => Some(live),
            _ => None,
        }
    }

    pub fn is_live(&self) -> bool {
        self.live().is_some()
    }

    pub fn is_busy(&self) -> bool {
        !matches!(self.phase, Phase::Off)
    }

    pub fn take(&mut self) -> Option<Presenter> {
        self.work = None;
        match std::mem::replace(&mut self.phase, Phase::Off) {
            Phase::Live(live) => Some(live.presenter),
            _ => None,
        }
    }
}

/// Stops, and returns when the capture has been released.
pub async fn finish(presenter: &Presenter) {
    let mut view = presenter.view();
    presenter.stop(ShareEnd::Stopped);
    let ended = view.wait_for(|view| view.ended.is_some());
    let _ = tokio::time::timeout(STOPPING, ended).await;
}

impl RoomView {
    /// Why this person cannot share now, in words.
    pub(super) fn someone_shares(&self) -> Option<&ParticipantId> {
        let (_, presenter, _) = self.room.screen.live()?;
        (*presenter != self.me).then_some(presenter)
    }

    pub(super) fn is_host(&self) -> bool {
        self.room.owner_id.as_ref() == Some(&self.me)
    }

    pub(super) fn toggle_sharing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sharing.is_live() {
            self.stop_sharing(cx);
        } else if self.sheet == Some(Sheet::Share) {
            self.close_sheet(window, cx);
        } else if self.sheet.is_none() && !self.leaving {
            self.open_sheet(Sheet::Share, window, cx);
        }
    }

    /// The person decided on a window or a display.
    pub(super) fn choose_source(
        &mut self,
        kind: SourceKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sharing.is_busy() {
            return;
        }
        #[cfg(target_os = "windows")]
        if self.core.devices.is_real() {
            self.sharing.sources = vibe_capture::sources(kind);
            if self.sharing.sources.is_empty() {
                self.complain(
                    "There is nothing to share right now. Open a window first.",
                    cx,
                );
            }
            cx.notify();
            return;
        }
        self.sharing.phase = Phase::Choosing;
        let devices = self.core.devices;
        self.sharing.work = Some(cx.spawn_in(window, async move |this, cx| {
            // On the main thread, where the system wants its chooser to be opened.
            let choice = devices.choose(kind).await;
            let _ = this.update_in(cx, |this, window, cx| match choice {
                Ok(choice) => this.share(choice, window, cx),
                Err(error) => this.not_shared(&error, cx),
            });
        }));
        cx.notify();
    }

    fn not_shared(&mut self, error: &CaptureError, cx: &mut Context<Self>) {
        tracing::warn!(%error, "sharing did not start");
        self.sharing.phase = Phase::Off;
        if let Some(text) = words::capture_error(error, "Sharing your screen") {
            self.complain(text, cx);
        }
        cx.notify();
    }

    pub(super) fn share(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        self.sharing.phase = Phase::Starting;
        let core = self.core.clone();
        let quality = QualitySettings::preset(self.sharing.quality);
        let sound = self.sharing.with_sound;
        let (report, ends) = mpsc::unbounded();
        // A capture that is gone has nothing more to say, which is not the same as an end.
        let mut ends = ends.chain(pending());
        let ended = Arc::new(move |reason: CaptureEnd| {
            let _ = report.unbounded_send(reason);
        });
        self.sharing.work = Some(cx.spawn_in(window, async move |this, cx| {
            let engine = core.engine.clone();
            let capturing = core.devices.share(engine, choice, sound, quality, ended);
            let captured = core.runtime.run(capturing).await;
            let (share, shared) = match captured {
                Some(Ok(captured)) => captured,
                failed => {
                    let error = match failed {
                        Some(Err(error)) => error,
                        _ => CaptureError::System("stopped".into()),
                    };
                    let _ = this.update(cx, |this, cx| this.not_shared(&error, cx));
                    return;
                }
            };
            let (engine, client) = (core.engine.clone(), core.client.clone());
            let presenting = core
                .runtime
                .run(async move { Presenter::start(&engine, &client, share).await });
            let presenter = presenting.await.unwrap_or(Err(MediaError::Ended));
            let presenter = match presenter {
                Ok(presenter) => presenter,
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.sharing.phase = Phase::Off;
                        this.complain(words::media_error(&error), cx);
                        this.follow_share(cx);
                    });
                    return;
                }
            };
            let mut views = presenter.view();
            let view = views.borrow_and_update().clone();
            let shown = this.update_in(cx, |this, window, cx| {
                let sound_on = shared.sound;
                this.sharing.phase = Phase::Live(Live {
                    presenter,
                    view,
                    shared,
                    sound_on,
                    stopping: false,
                });
                if this.sheet == Some(Sheet::Share) {
                    this.finish_sheet(window, cx);
                }
                this.update_awake();
                cx.notify();
            });
            if shown.is_err() {
                return;
            }
            let mut end = None;
            loop {
                let next = {
                    let changed = pin!(views.changed());
                    match select(changed, ends.next()).await {
                        Either::Left((changed, _)) => Either::Left(changed),
                        Either::Right((reason, _)) => Either::Right(reason),
                    }
                };
                match next {
                    Either::Left(Ok(())) => {
                        let view = views.borrow_and_update().clone();
                        let over = this.update(cx, |this, cx| this.show_share(view, end, cx));
                        if over.unwrap_or(true) {
                            return;
                        }
                    }
                    Either::Left(Err(_)) => return,
                    Either::Right(Some(reason)) => {
                        end = Some(reason);
                        let _ = this.update(cx, |this, _| {
                            if let Some(live) = this.sharing.live() {
                                live.presenter.stop(ShareEnd::CaptureEnded);
                            }
                        });
                    }
                    Either::Right(None) => return,
                }
            }
        }));
        cx.notify();
    }

    /// Returns whether the share is over.
    fn show_share(
        &mut self,
        view: PresenterView,
        reason: Option<CaptureEnd>,
        cx: &mut Context<Self>,
    ) -> bool {
        cx.notify();
        let Some(ended) = view.ended else {
            if let Phase::Live(live) = &mut self.sharing.phase {
                live.view = view;
            }
            return false;
        };
        self.sharing.phase = Phase::Off;
        self.update_awake();
        self.touch(cx);
        match ended {
            ShareEnd::Stopped => {}
            ShareEnd::CaptureEnded => {
                let reason = reason.unwrap_or(CaptureEnd::SourceGone);
                self.inform(words::share_ended(reason), cx);
            }
            ShareEnd::Room => {
                let next = self.room.screen.invited_presenter_id.as_ref();
                let text = match next.filter(|next| **next != self.me) {
                    Some(next) => {
                        let name = words::name_of(&self.room, next);
                        format!("It’s {name}’s turn to share. Your screen is no longer shared.")
                    }
                    None => "Your share has ended.".into(),
                };
                self.inform(text, cx);
            }
        }
        self.follow_share(cx);
        true
    }

    pub(super) fn stop_sharing(&mut self, cx: &mut Context<Self>) {
        if let Phase::Live(live) = &mut self.sharing.phase {
            live.stopping = true;
            live.presenter.stop(ShareEnd::Stopped);
        }
        cx.notify();
    }

    pub(super) fn toggle_shared_sound(&mut self, cx: &mut Context<Self>) {
        if let Phase::Live(live) = &mut self.sharing.phase {
            live.sound_on = !live.sound_on;
            live.presenter.set_sound(live.sound_on);
        }
        cx.notify();
    }

    /// The host ends somebody else's share.
    pub(super) fn stop_their_share(&mut self, cx: &mut Context<Self>) {
        let Some((session, _, _)) = self.room.screen.live() else {
            return;
        };
        let payload = serde_json::json!({ "sessionId": session });
        self.ask("screen:stop", payload, cx);
    }

    /// Ends this person's share and invites somebody else to go on.
    pub(super) fn hand_over(&mut self, to: &ParticipantId, cx: &mut Context<Self>) {
        let payload = serde_json::json!({ "participantId": to });
        self.ask("screen:presenter:change", payload, cx);
    }

    fn ask(&mut self, event: &'static str, payload: serde_json::Value, cx: &mut Context<Self>) {
        let client = self.core.client.clone();
        let asking = self.core.runtime.run(async move {
            client
                .request::<serde::de::IgnoredAny>(event, payload)
                .await
        });
        cx.spawn(async move |this, cx| {
            if let Some(Err(error)) = asking.await {
                let _ = this.update(cx, |this, cx| this.complain(error.user_message(), cx));
            }
        })
        .detach();
    }

    pub(super) fn sound_of(&self, kind: SourceKind) -> SoundScope {
        self.core.devices.sound_of(kind)
    }
}
