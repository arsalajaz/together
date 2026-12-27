//! Sharing a window or a display.

use super::{RoomView, Sheet};
use crate::devices::{Choice, Preview, Shared};
use crate::preferences::{self, Preferences};
use crate::ui::video::VideoView;
use crate::words;
use futures_channel::mpsc;
use futures_util::StreamExt;
use futures_util::future::{Either, select};
use futures_util::stream::pending;
use gpui::{AppContext as _, Context, Entity, Task, Window};
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;
use vibe_capture::{CaptureEnd, CaptureError, SoundScope, SourceKind};
use vibe_media::{MediaError, Presenter, PresenterView, Share, ShareEnd, StreamStats};
use vibe_protocol::quality::{Codec, QualitySettings};
use vibe_protocol::room::ViewingMode;
use vibe_protocol::{ParticipantId, SessionId};
use vibe_render::Broadcast;

/// Longer than stopping ever takes.
pub const STOPPING: Duration = Duration::from_secs(2);

/// Hears when a capture ends by itself, and which.
type Report = mpsc::UnboundedSender<(u64, CaptureEnd)>;

pub struct Live {
    pub presenter: Presenter,
    pub view: PresenterView,
    pub source: Source,
    pub stopping: bool,
    /// What goes out to everybody now.
    readings: Vec<(ParticipantId, StreamStats)>,
    report: Report,
    end: Option<CaptureEnd>,
    _measuring: Task<()>,
}

impl Live {
    pub fn readings_of(&self, id: &ParticipantId) -> Option<&StreamStats> {
        let found = self.readings.iter().find(|(whose, _)| whose == id);
        found.map(|(_, stats)| stats)
    }
}

/// A capture that runs, as this person sees it.
pub struct Source {
    /// Later captures have higher ones.
    number: u64,
    pub shared: Shared,
    pub choice: Choice,
    pub picture: Entity<VideoView>,
    pub preview: Arc<Preview>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The system's chooser is open.
    Choosing,
    Starting,
}

pub enum Phase {
    Off,
    Beginning(Step),
    Live(Box<Live>),
}

pub struct Sharing {
    pub phase: Phase,
    /// On the way to another source, while the present one goes on.
    change: Option<Step>,
    /// The next source would let everybody hear more than now: asks first.
    pub hears_more: bool,
    /// The sheet explains how to share a browser tab.
    pub tab: bool,
    /// The share of a tab that this person ended with this app.
    pub ended_here: Option<SessionId>,
    pub with_sound: bool,
    pub quality: QualitySettings,
    pub details: bool,
    pub codecs: Vec<Codec>,
    /// Windows has no chooser of its own for this: what the sheet lists.
    #[cfg(target_os = "windows")]
    pub sources: Vec<vibe_capture::ScreenPick>,
    captures: u64,
    /// A capture that ended before it was shared.
    lost: Option<(u64, CaptureEnd)>,
    work: Option<Task<()>>,
    changing: Option<Task<()>>,
}

impl Sharing {
    pub fn new(chosen: &Preferences, codecs: Vec<Codec>) -> Self {
        Self {
            phase: Phase::Off,
            change: None,
            hears_more: false,
            tab: false,
            ended_here: None,
            with_sound: chosen.share_sound,
            quality: chosen.quality,
            details: false,
            codecs,
            #[cfg(target_os = "windows")]
            sources: Vec::new(),
            captures: 0,
            lost: None,
            work: None,
            changing: None,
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

    /// How far a source is that is not shared yet.
    pub fn step(&self) -> Option<Step> {
        match self.phase {
            Phase::Beginning(step) => Some(step),
            _ => self.change,
        }
    }

    pub fn take(&mut self) -> Option<Presenter> {
        self.work = None;
        self.changing = None;
        self.change = None;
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

/// Whether everybody would hear more of this computer than they do now. The sound of one app
/// instead of another's is not more, and neither is what was just switched on for a window.
fn hears_more(now: Option<SourceKind>, next: SourceKind) -> bool {
    next == SourceKind::Display && now != Some(SourceKind::Display)
}

impl RoomView {
    /// Why nobody can start to share now, in words. Asked again at every step between the button
    /// and the finished capture, because the room goes on while somebody chooses.
    pub(super) fn cannot_share(&self) -> Option<&'static str> {
        match self.room.mode {
            ViewingMode::Screen if self.shared_tab().is_some() => Some(words::TAB_IS_SHARED),
            ViewingMode::Screen => None,
            _ => Some(words::NO_SHARING_HERE),
        }
    }

    /// Gives up on a share that has not begun: closes the system's chooser, and releases a
    /// capture that is still starting. Whatever these answer later finds nobody waiting. Returns
    /// whether there was one, or a sheet about it.
    pub(super) fn give_up_sharing(&mut self, cx: &mut Context<Self>) -> bool {
        let chosen = matches!(self.sharing.phase, Phase::Beginning(_));
        if chosen {
            self.sharing.work = None;
            self.sharing.phase = Phase::Off;
        }
        cx.notify();
        self.close_share_sheets(cx) || chosen
    }

    /// The same, because the room watches something else now.
    pub(super) fn abandon_share(&mut self, cx: &mut Context<Self>) {
        if self.give_up_sharing(cx) {
            self.inform(words::SHARING_ENDED_BY_MODE, cx);
        }
    }

    /// Returns whether there was one. The keyboard goes back to the room by itself.
    fn close_share_sheets(&mut self, cx: &mut Context<Self>) -> bool {
        #[cfg(target_os = "windows")]
        self.sharing.sources.clear();
        self.sharing.hears_more = false;
        self.sharing.tab = false;
        let open = matches!(self.sheet, Some(Sheet::Share | Sheet::Stream));
        if open {
            self.put_sheet(None, cx);
            self.focus_before = None;
        }
        open
    }

    /// Somebody else's share that runs now.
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
        } else if self.shared_tab().is_some() {
            self.end_share(cx);
        } else if self.sheet == Some(Sheet::Share) {
            self.close_sheet(window, cx);
        } else if self.sheet.is_some() || self.leaving {
            // One thing at a time.
        } else if let Some(why) = self.cannot_share() {
            self.inform(why, cx);
        } else {
            self.sharing.tab = false;
            self.open_sheet(Sheet::Share, window, cx);
        }
    }

    pub(super) fn toggle_sound_choice(&mut self, cx: &mut Context<Self>) {
        self.sharing.with_sound = !self.sharing.with_sound;
        let on = self.sharing.with_sound;
        preferences::choose(cx, |now| now.share_sound = on);
        cx.notify();
    }

    // --- Choosing ---------------------------------------------------------------------------

    /// Offers other sources while the present one goes on.
    pub(super) fn open_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = self.sharing.live() else {
            return;
        };
        // What everybody hears now, not what was chosen some other time.
        self.sharing.with_sound = live.view.sound;
        self.sharing.hears_more = false;
        self.sharing.tab = false;
        self.open_sheet(Sheet::Share, window, cx);
    }

    /// The person decided on a window or a display.
    pub(super) fn choose_source(
        &mut self,
        kind: SourceKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sharing.step().is_some() || self.cannot_share().is_some() {
            return;
        }
        if let Some(live) = self.sharing.live() {
            let now = live.view.sound.then_some(live.source.shared.kind);
            let sound = self.sharing.with_sound && self.sound_of(kind) != SoundScope::Unavailable;
            if sound && hears_more(now, kind) {
                self.sharing.hears_more = true;
                cx.notify();
                return;
            }
        }
        self.open_chooser(kind, window, cx);
    }

    /// The answer to whether everybody may hear the whole computer.
    pub(super) fn let_hear_more(
        &mut self,
        sound: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sharing.hears_more = false;
        self.sharing.with_sound = sound;
        self.open_chooser(SourceKind::Display, window, cx);
    }

    pub(super) fn ask_no_more(&mut self, cx: &mut Context<Self>) {
        self.sharing.hears_more = false;
        cx.notify();
    }

    fn open_chooser(&mut self, kind: SourceKind, window: &mut Window, cx: &mut Context<Self>) {
        if self.sharing.step().is_some() {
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
        let devices = self.core.devices;
        let choosing = cx.spawn_in(window, async move |this, cx| {
            // On the main thread, where the system wants its chooser to be opened.
            let choice = devices.choose(kind).await;
            let _ = this.update_in(cx, |this, window, cx| match choice {
                Ok(choice) => this.chosen(choice, window, cx),
                Err(error) => this.not_shared(error.into(), cx),
            });
        });
        if self.sharing.is_live() {
            self.sharing.change = Some(Step::Choosing);
            self.sharing.changing = Some(choosing);
        } else {
            self.sharing.phase = Phase::Beginning(Step::Choosing);
            self.sharing.work = Some(choosing);
        }
        cx.notify();
    }

    pub(super) fn chosen(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        let sound = self.sharing.with_sound;
        if self.sharing.is_live() {
            self.change_source(choice, sound, window, cx);
        } else {
            self.share(choice, window, cx);
        }
    }

    /// Whatever was shared before still is.
    fn not_shared(&mut self, error: MediaError, cx: &mut Context<Self>) {
        tracing::warn!(%error, "the source is not shared");
        let live = self.sharing.is_live();
        if live {
            self.sharing.change = None;
        } else {
            self.sharing.phase = Phase::Off;
        }
        let text = match &error {
            MediaError::Capture(CaptureError::NotFound) => {
                Some("What you chose isn’t there any more. Try again.".into())
            }
            MediaError::Capture(error) => words::capture_error(error, "Sharing your screen"),
            error => Some(words::media_error(error)),
        };
        if let Some(text) = text {
            let and = if live {
                " What you shared before goes on."
            } else {
                ""
            };
            self.complain(format!("{text}{and}"), cx);
        }
        self.follow_share(cx);
        cx.notify();
    }

    // --- Capturing --------------------------------------------------------------------------

    fn capture(
        &mut self,
        choice: Choice,
        sound: bool,
        report: &Report,
        cx: &mut Context<Self>,
    ) -> impl Future<Output = Result<(Share, Source), MediaError>> + use<> {
        self.sharing.captures += 1;
        let number = self.sharing.captures;
        let picture = cx.new(|cx| VideoView::stage(&self.core.renderer, cx));
        // A display shows this window too, and in it the preview, and in that this window…
        let shown = choice.kind() == SourceKind::Window || !self.core.devices.is_real();
        let pictures = Arc::new(Broadcast::default());
        pictures.show_in(picture.read(cx).stream());
        let preview = Arc::new(Preview::new(pictures, shown));
        let report = report.clone();
        let ended = Arc::new(move |reason| {
            let _ = report.unbounded_send((number, reason));
        });
        let (devices, engine) = (self.core.devices, self.core.engine.clone());
        let capturing = self.core.runtime.run(devices.share(
            engine,
            choice.clone(),
            sound,
            self.sharing.quality,
            preview.clone(),
            ended,
        ));
        async move {
            let stopped = || Err(CaptureError::System("stopped".into()));
            let (share, shared) = capturing.await.unwrap_or_else(stopped)?;
            let source = Source {
                number,
                shared,
                choice,
                picture,
                preview,
            };
            Ok((share, source))
        }
    }

    fn share(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        if self.leaving || self.cannot_share().is_some() {
            if self.shared_tab().is_some() {
                self.give_up_sharing(cx);
            } else {
                self.abandon_share(cx);
            }
            return;
        }
        self.sharing.phase = Phase::Beginning(Step::Starting);
        let core = self.core.clone();
        let (report, ends) = mpsc::unbounded();
        // Captures that are gone have nothing more to say, which is not the same as an end.
        let mut ends = ends.chain(pending());
        let capturing = self.capture(choice, self.sharing.with_sound, &report, cx);
        self.sharing.work = Some(cx.spawn_in(window, async move |this, cx| {
            let presenting = async {
                let (share, source) = capturing.await?;
                let (engine, client) = (core.engine.clone(), core.client.clone());
                let presenting = core
                    .runtime
                    .run(async move { Presenter::start(&engine, &client, share).await });
                let presenter = presenting.await.unwrap_or(Err(MediaError::Ended))?;
                Ok((presenter, source))
            };
            let (presenter, source) = match presenting.await {
                Ok(presenting) => presenting,
                Err(error) => {
                    let _ = this.update(cx, |this, cx| this.not_shared(error, cx));
                    return;
                }
            };
            let mut views = presenter.view();
            let view = views.borrow_and_update().clone();
            let shown = this.update_in(cx, |this, window, cx| {
                let started_with = view.quality;
                let measuring = Self::mirror(presenter.readings(), cx, |this, readings, _| {
                    if let Phase::Live(live) = &mut this.sharing.phase {
                        live.readings = readings;
                    }
                });
                // If the room has moved on meanwhile it ends this share, and that is shown below.
                this.sharing.phase = Phase::Live(Box::new(Live {
                    presenter,
                    view,
                    source,
                    stopping: false,
                    readings: Vec::new(),
                    report,
                    end: None,
                    _measuring: measuring,
                }));
                if this.sheet == Some(Sheet::Share) {
                    this.finish_sheet(window, cx);
                }
                if this.sharing.quality != started_with {
                    this.choose_quality(this.sharing.quality, cx);
                }
                this.end_if_lost();
                this.withdraw_complaint(cx);
                this.update_awake();
                cx.notify();
            });
            if shown.is_err() {
                return;
            }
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
                        let over = this.update(cx, |this, cx| this.show_share(view, cx));
                        if over.unwrap_or(true) {
                            return;
                        }
                    }
                    Either::Right(Some(end)) => {
                        let _ = this.update(cx, |this, _| {
                            this.sharing.lost = Some(end);
                            this.end_if_lost();
                        });
                    }
                    Either::Left(Err(_)) | Either::Right(None) => return,
                }
            }
        }));
        cx.notify();
    }

    /// Ends the share when its capture has ended by itself. One that is not shared yet counts
    /// once it is, and one that was replaced does not count any more.
    fn end_if_lost(&mut self) {
        if let Phase::Live(live) = &mut self.sharing.phase
            && let Some((number, reason)) = self.sharing.lost
            && number == live.source.number
        {
            live.end = Some(reason);
            live.presenter.stop(ShareEnd::CaptureEnded);
        }
    }

    /// Shares something else over the same connections. The present source goes on until the
    /// new one has taken over.
    fn change_source(
        &mut self,
        choice: Choice,
        sound: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.sharing.live() else {
            return;
        };
        let report = live.report.clone();
        let capturing = self.capture(choice, sound, &report, cx);
        self.sharing.change = Some(Step::Starting);
        let runtime = self.core.runtime.clone();
        self.sharing.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let changing = async {
                let (share, source) = capturing.await?;
                let replacing = this.update(cx, |this, _| {
                    let live = this.sharing.live()?;
                    Some(runtime.run(live.presenter.replace(share)))
                });
                let Ok(Some(replacing)) = replacing else {
                    return Err(MediaError::Ended);
                };
                replacing.await.unwrap_or(Err(MediaError::Ended))?;
                Ok(source)
            };
            let changed = changing.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let source = match changed {
                    Ok(source) => source,
                    // Over already, for a reason that was shown.
                    Err(_) if !this.sharing.is_live() => return,
                    Err(error) => return this.not_shared(error, cx),
                };
                this.sharing.change = None;
                if let Phase::Live(live) = &mut this.sharing.phase {
                    live.source = source;
                }
                this.end_if_lost();
                this.withdraw_complaint(cx);
                if this.sheet == Some(Sheet::Share) {
                    this.finish_sheet(window, cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Returns whether the share is over.
    fn show_share(&mut self, view: PresenterView, cx: &mut Context<Self>) -> bool {
        cx.notify();
        let Some(ended) = view.ended else {
            if let Phase::Live(live) = &mut self.sharing.phase {
                live.view = view;
            }
            return false;
        };
        let reason = self.sharing.live().and_then(|live| live.end);
        self.sharing.phase = Phase::Off;
        self.sharing.change = None;
        self.sharing.changing = None;
        self.sharing.with_sound = preferences::preferences(cx).share_sound;
        // Stopped to make way for a tab, which the sheet goes on to explain.
        if !(self.sharing.tab && ended == ShareEnd::Stopped) {
            self.close_share_sheets(cx);
        }
        self.update_awake();
        self.touch(cx);
        match ended {
            ShareEnd::Stopped => {}
            ShareEnd::CaptureEnded => {
                let reason = reason.unwrap_or(CaptureEnd::SourceGone);
                self.inform(words::share_ended(reason), cx);
            }
            ShareEnd::Room => {
                // The newest state: this may be told before the room's own change is.
                let newest = self.core.client.room();
                let room = newest.as_ref().unwrap_or(&self.room);
                self.inform(words::share_over(room, &self.me, "screen"), cx);
            }
        }
        self.follow_share(cx);
        true
    }

    // --- While it runs ----------------------------------------------------------------------

    pub(super) fn stop_sharing(&mut self, cx: &mut Context<Self>) {
        if let Phase::Live(live) = &mut self.sharing.phase {
            live.stopping = true;
            live.presenter.stop(ShareEnd::Stopped);
        }
        cx.notify();
    }

    /// Off: sends silence. On again, or for the first time: the same source is captured once
    /// more, now with its sound.
    pub(super) fn toggle_shared_sound(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = self.sharing.live() else {
            return;
        };
        if live.source.shared.sound {
            live.presenter.set_sound(!live.view.sound);
        } else if self.sharing.change.is_none() {
            let choice = live.source.choice.clone();
            self.change_source(choice, true, window, cx);
        }
    }

    pub(super) fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self.sharing.live() {
            live.source.preview.show(!live.source.preview.is_shown());
        }
        cx.notify();
    }

    pub(super) fn open_stream(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sharing.is_live() {
            self.open_sheet(Sheet::Stream, window, cx);
        }
    }

    pub(super) fn sound_of(&self, kind: SourceKind) -> SoundScope {
        self.core.devices.sound_of(kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_computer_is_more_than_an_app() {
        use SourceKind::{Display, Window};
        assert!(hears_more(None, Display));
        assert!(hears_more(Some(Window), Display));
        assert!(!hears_more(Some(Display), Display));
        for now in [None, Some(Window), Some(Display)] {
            assert!(!hears_more(now, Window));
        }
    }
}
