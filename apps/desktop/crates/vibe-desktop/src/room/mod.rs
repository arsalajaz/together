//! The room: what is watched, who talks, and what the person can do about it.
//!
//! This file has the state and follows the session. `share`, `call` and `chat` are its parts,
//! `draw` is how it looks.

mod call;
mod chat;
mod draw;
mod share;

use crate::core::Core;
use crate::power::StayAwake;
use crate::ui::video::VideoView;
use crate::words;
use call::CallPart;
use chat::Chat;
use gpui::{
    App, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    SharedString, Task, Window, actions, prelude::*,
};
use share::Sharing;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vibe_client::{ClientEvent, ConnectionStatus};
use vibe_media::{Viewer, ViewerPhase, ViewerView};
use vibe_protocol::invite::invite_link;
use vibe_protocol::room::{RoomState, ViewingMode};
use vibe_protocol::signaling::PeerAddress;
use vibe_protocol::{ErrorCode, ParticipantId};

actions!(
    room,
    [
        ToggleMicrophone,
        ToggleCamera,
        ToggleSharing,
        ToggleChat,
        ToggleFullscreen,
        CopyInvitation,
        /// Escape: closes what is open, then leaves full screen.
        Dismiss,
        NextControl,
        PreviousControl,
    ]
);

const CONTEXT: Option<&str> = Some("Room");
/// The controls over a film disappear after this long without mouse or keyboard.
const IDLE: Duration = Duration::from_secs(3);
const NOTICE: Duration = Duration::from_secs(6);
const COPIED: Duration = Duration::from_secs(2);

/// Must run once, before the first room.
pub fn bind_keys(cx: &mut App) {
    macro_rules! primary {
        ($key:literal) => {
            if cfg!(target_os = "macos") {
                concat!("cmd-", $key)
            } else {
                concat!("ctrl-", $key)
            }
        };
    }
    cx.bind_keys([
        KeyBinding::new(primary!("d"), ToggleMicrophone, CONTEXT),
        KeyBinding::new(primary!("e"), ToggleCamera, CONTEXT),
        KeyBinding::new(primary!("shift-s"), ToggleSharing, CONTEXT),
        KeyBinding::new(primary!("shift-c"), ToggleChat, CONTEXT),
        KeyBinding::new(primary!("shift-i"), CopyInvitation, CONTEXT),
        KeyBinding::new("escape", Dismiss, CONTEXT),
        KeyBinding::new("tab", NextControl, CONTEXT),
        KeyBinding::new("shift-tab", PreviousControl, CONTEXT),
        KeyBinding::new("f11", ToggleFullscreen, CONTEXT),
        #[cfg(target_os = "macos")]
        KeyBinding::new("ctrl-cmd-f", ToggleFullscreen, CONTEXT),
    ]);
}

pub enum RoomEvent {
    /// Not in the room any more: left (`None`), or why it ended.
    Ended(Option<ErrorCode>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sheet {
    Share,
    /// Before a call: a look at oneself, and what is on.
    Lobby,
    /// Asks before leaving while something is running.
    Leave {
        and_quit: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Notice {
    text: SharedString,
    problem: bool,
    /// A page of the system's settings that helps.
    settings: Option<&'static str>,
}

struct Watching {
    viewer: Viewer,
    view: ViewerView,
    _follow: Task<()>,
}

pub struct RoomView {
    core: Core,
    me: ParticipantId,
    room: Arc<RoomState>,
    status: ConnectionStatus,
    focus: FocusHandle,

    stage: Entity<VideoView>,
    watching: Option<Watching>,
    film_muted: bool,
    sharing: Sharing,
    call: CallPart,
    chat: Entity<Chat>,
    chat_open: bool,
    unread: usize,

    sheet: Option<Sheet>,
    sheet_focus: FocusHandle,
    /// Where the keyboard was before a sheet opened.
    focus_before: Option<FocusHandle>,
    notice: Option<Notice>,
    notice_timer: Option<Task<()>>,
    copied: Option<Task<()>>,

    controls_shown: bool,
    last_used: Instant,
    hiding: Option<Task<()>>,
    leaving: bool,
    awake: Option<StayAwake>,
    _events: Task<()>,
}

impl EventEmitter<RoomEvent> for RoomView {}

impl Focusable for RoomView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl RoomView {
    /// `None` when the session is over already.
    pub fn new(core: Core, window: &mut Window, cx: &mut App) -> Option<Entity<Self>> {
        // Before reading the room, so that no change is missed in between.
        let mut events = core.client.subscribe();
        let room = core.client.room()?;
        let me = core.client.participant_id()?;
        let view = cx.new(|cx: &mut Context<Self>| {
            let stage = cx.new(|cx| VideoView::stage(&core.renderer, cx));
            let chat = cx.new(|cx| Chat::new(core.clone(), me.clone(), cx));
            let following = cx.spawn(async move |this, cx| {
                while let Some(event) = events.recv().await {
                    if this.update(cx, |this, cx| this.follow(event, cx)).is_err() {
                        return;
                    }
                }
            });
            // The control that had the keyboard is gone, as "Start a call" is once the call has
            // begun. Without this no shortcut would work until the next click.
            cx.on_focus_lost(window, |this, window, cx| {
                let next = match this.sheet {
                    Some(_) => &this.sheet_focus,
                    None => &this.focus,
                };
                window.focus(next, cx);
            })
            .detach();
            let mut this = Self {
                call: CallPart::new(&core, cx),
                status: core.client.status(),
                core,
                me,
                room,
                focus: cx.focus_handle(),
                stage,
                watching: None,
                film_muted: false,
                sharing: Sharing::new(),
                chat,
                chat_open: false,
                unread: 0,
                sheet: None,
                sheet_focus: cx.focus_handle(),
                focus_before: None,
                notice: None,
                notice_timer: None,
                copied: None,
                controls_shown: true,
                last_used: Instant::now(),
                hiding: None,
                leaving: false,
                awake: None,
                _events: following,
            };
            this.follow_share(cx);
            this
        });
        window.focus(&view.focus_handle(cx), cx);
        Some(view)
    }

    pub fn title(&self) -> String {
        words::room_title(&self.room)
    }

    // --- The session ------------------------------------------------------------------------

    fn follow(&mut self, event: ClientEvent, cx: &mut Context<Self>) {
        match event {
            ClientEvent::Status(status) => self.status = status,
            ClientEvent::Room => {
                let Some(room) = self.core.client.room() else {
                    return;
                };
                let before = std::mem::replace(&mut self.room, room);
                self.announce(&before, cx);
                self.follow_share(cx);
            }
            ClientEvent::Chat => {
                let new = self.chat.update(cx, |chat, cx| chat.refresh(cx));
                if !self.chat_open {
                    self.unread += new;
                }
            }
            ClientEvent::Ended(reason) => cx.emit(RoomEvent::Ended(reason)),
            // The media sessions listen for themselves.
            ClientEvent::Resumed | ClientEvent::Signal(_) | ClientEvent::CallQuality(_) => return,
        }
        cx.notify();
    }

    /// Says what others did, where it is not obvious from the picture.
    fn announce(&mut self, before: &RoomState, cx: &mut Context<Self>) {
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
        if room.mode != ViewingMode::Screen && self.sheet == Some(Sheet::Share) {
            self.sheet = None;
        }
    }

    fn others(&self) -> usize {
        self.room
            .participants
            .iter()
            .filter(|p| p.id != self.me)
            .count()
    }

    /// "Sarah", or "the others".
    fn others_names(&self) -> String {
        let mut others = self.room.participants.iter().filter(|p| p.id != self.me);
        match (others.next(), others.next()) {
            (Some(one), None) => one.display_name.clone(),
            _ => "the others".into(),
        }
    }

    // --- Watching ---------------------------------------------------------------------------

    /// Watches whatever the room shares now, unless this person shares it.
    fn follow_share(&mut self, cx: &mut Context<Self>) {
        let live = (self.room.mode == ViewingMode::Screen)
            .then(|| self.room.screen.live())
            .flatten()
            .filter(|(_, presenter, _)| **presenter != self.me);
        let Some((session, presenter, client)) = live else {
            self.watching = None;
            self.update_awake();
            return;
        };
        if self
            .watching
            .as_ref()
            .is_some_and(|watching| watching.viewer.session() == session)
        {
            return;
        }
        let address = PeerAddress {
            participant_id: presenter.clone(),
            client,
        };
        self.watch(session.clone(), address, cx);
    }

    fn watch(
        &mut self,
        session: vibe_protocol::SessionId,
        presenter: PeerAddress,
        cx: &mut Context<Self>,
    ) {
        // The old one first: it clears the stage when it goes.
        self.watching = None;
        let sink = Arc::new(self.stage.read(cx).stream().clone());
        let viewer = {
            let _tokio = self.core.runtime.enter();
            let (engine, client) = (&self.core.engine, &self.core.client);
            Viewer::start(engine, client, session, presenter, sink, None)
        };
        viewer.set_muted(self.film_muted);
        let mut views = viewer.view();
        let view = views.borrow().clone();
        self.watching = Some(Watching {
            viewer,
            view,
            _follow: cx.spawn(async move |this, cx| {
                while views.changed().await.is_ok() {
                    let view = views.borrow_and_update().clone();
                    let updated = this.update(cx, |this, cx| {
                        if let Some(watching) = &mut this.watching {
                            watching.view = view;
                        }
                        this.touch(cx);
                        cx.notify();
                    });
                    if updated.is_err() {
                        return;
                    }
                }
            }),
        });
        self.touch(cx);
        self.update_awake();
    }

    fn watch_again(&mut self, cx: &mut Context<Self>) {
        self.watching = None;
        self.follow_share(cx);
        cx.notify();
    }

    fn toggle_film_sound(&mut self, cx: &mut Context<Self>) {
        self.film_muted = !self.film_muted;
        if let Some(watching) = &self.watching {
            watching.viewer.set_muted(self.film_muted);
        }
        cx.notify();
    }

    /// The film is on the stage and nothing is wrong with it.
    fn is_film_running(&self, cx: &App) -> bool {
        self.watching
            .as_ref()
            .is_some_and(|w| w.view.phase == ViewerPhase::Connected)
            && self.stage.read(cx).is_showing()
    }

    fn update_awake(&mut self) {
        let needed = self.watching.is_some() || self.sharing.is_live() || self.call.is_in();
        if !needed {
            self.awake = None;
        } else if self.awake.is_none() {
            self.awake = Some(StayAwake::new("Watching together"));
        }
    }

    // --- Controls ---------------------------------------------------------------------------

    /// The person is here: show the controls, and hide them again later.
    fn touch(&mut self, cx: &mut Context<Self>) {
        self.last_used = Instant::now();
        if !self.controls_shown {
            self.controls_shown = true;
            cx.notify();
        }
        if self.hiding.is_none() {
            self.hiding = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(IDLE / 6).await;
                    let more = this.update(cx, |this, cx| {
                        if this.last_used.elapsed() < IDLE {
                            return true;
                        }
                        this.hiding = None;
                        if this.may_hide(cx) {
                            this.controls_shown = false;
                            cx.notify();
                        }
                        false
                    });
                    if !more.unwrap_or(false) {
                        return;
                    }
                }
            }));
        }
    }

    /// Only over a film that runs well. Never while sharing: Stop must stay in reach.
    fn may_hide(&self, cx: &App) -> bool {
        self.is_film_running(cx)
            && self.sheet.is_none()
            && self.notice.is_none()
            && !self.sharing.is_busy()
            && self.status == ConnectionStatus::Connected
    }

    fn inform(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.show_notice(text.into(), false, None, cx);
    }

    fn complain(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.show_notice(text.into(), true, None, cx);
    }

    fn show_notice(
        &mut self,
        text: SharedString,
        problem: bool,
        settings: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        self.notice = Some(Notice {
            text,
            problem,
            settings,
        });
        let time = if problem { NOTICE * 2 } else { NOTICE };
        self.notice_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(time).await;
            let _ = this.update(cx, |this, cx| this.dismiss_notice(cx));
        }));
        self.touch(cx);
        cx.notify();
    }

    fn dismiss_notice(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        self.touch(cx);
        cx.notify();
    }

    fn open_sheet(&mut self, sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet.is_none() {
            self.focus_before = window.focused(cx);
        }
        self.sheet = Some(sheet);
        window.focus(&self.sheet_focus, cx);
        cx.notify();
    }

    /// Closed without doing anything: the keyboard goes back to where it was.
    fn close_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet.take() == Some(Sheet::Lobby) {
            self.leave_lobby(cx);
        }
        let before = self.focus_before.take();
        window.focus(before.as_ref().unwrap_or(&self.focus), cx);
        cx.notify();
    }

    /// Closed because what it was for has begun. The control that opened it is another one now,
    /// so the keyboard only goes back to a message that was being written. Focusing a control
    /// that is gone can leave the window without any shortcut.
    fn finish_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sheet = None;
        let writing = self.chat.focus_handle(cx);
        let before = self.focus_before.take();
        let next = match before {
            Some(before) if self.chat_open && before == writing => writing,
            _ => self.focus.clone(),
        };
        window.focus(&next, cx);
        cx.notify();
    }

    fn copy_invitation(&mut self, cx: &mut Context<Self>) {
        let link = invite_link(&self.core.client.config().web_url, &self.room.id);
        cx.write_to_clipboard(ClipboardItem::new_string(link));
        self.copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED).await;
            let _ = this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            });
        }));
        self.touch(cx);
        cx.notify();
    }

    fn toggle_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_open = !self.chat_open;
        if self.chat_open {
            self.unread = 0;
            self.chat.read(cx).show_latest();
            window.focus(&self.chat.focus_handle(cx), cx);
        } else {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet.is_some() {
            self.close_sheet(window, cx);
        } else if self.notice.is_some() {
            self.dismiss_notice(cx);
        } else if window.is_fullscreen() {
            window.toggle_fullscreen();
        } else if self.chat_open && self.chat.focus_handle(cx).contains_focused(window, cx) {
            self.toggle_chat(window, cx);
        }
    }

    /// Tab: an open sheet keeps the keyboard to itself.
    fn move_focus(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.touch(cx);
        // Bounded, in case the sheet has nothing to focus.
        for _ in 0..64 {
            if forward {
                window.focus_next(cx);
            } else {
                window.focus_prev(cx);
            }
            if self.sheet.is_none() || self.sheet_focus.contains_focused(window, cx) {
                return;
            }
        }
        window.focus(&self.sheet_focus, cx);
    }

    // --- Leaving ----------------------------------------------------------------------------

    /// Leaves, after asking when that ends a call or a share.
    pub fn ask_to_leave(&mut self, and_quit: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.sharing.is_live() || self.call.is_in() {
            if self.sheet == Some(Sheet::Lobby) {
                self.leave_lobby(cx);
            }
            self.open_sheet(Sheet::Leave { and_quit }, window, cx);
        } else {
            self.leave(and_quit, cx);
        }
    }

    /// Releases the devices, tells the room, and forgets the session, in this order.
    fn leave(&mut self, and_quit: bool, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        self.leaving = true;
        self.sheet = None;
        self.watching = None;
        let share = self.sharing.take();
        let call = self.call.take();
        let client = self.core.client.clone();
        let left = self.core.runtime.run(async move {
            if let Some(presenter) = share {
                share::finish(&presenter).await;
            }
            if let Some(call) = call {
                call.leave().await;
            }
            // `Ended` follows, and with it the first screen.
            client.leave().await;
        });
        cx.spawn(async move |_, cx| {
            left.await;
            if and_quit {
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.notify();
    }
}
