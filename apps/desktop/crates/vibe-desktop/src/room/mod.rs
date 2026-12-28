//! The room: what is watched, who talks, and what the person can do about it.
//!
//! This file has the state and follows the session. `share`, `call` and `chat` are its parts,
//! `draw` is how it looks.

mod browser_tab;
mod call;
mod chat;
mod companion;
mod connection;
mod demand;
mod draw;
mod film;
mod gear;
mod invite;
mod modes;
mod netflix;
mod notices;
mod people;
mod photos;
mod popouts;
mod quality;
mod seating;
mod settings;
mod share;
#[cfg(test)]
pub(crate) mod tests;

pub use connection::Level;
pub use draw::appearance_choice;
pub use invite::Obstacle;
pub use quality::Quick;

use crate::core::Core;
use crate::power::StayAwake;
use crate::preferences::preferences;
use crate::ui::video::{ModeChanged, VideoView};
use crate::words;
use call::CallPart;
use chat::Chat;
use companion::Companion;
use connection::Report;
use film::Film;
use gear::Gear;
use gpui::{
    AnyWindowHandle, App, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding, Task,
    Window, actions, prelude::*,
};
use invite::Invitation;
use notices::{Notice, Subject};
use photos::Photos;
use popouts::{Popout, Popouts};
use seating::Seating;
use serde::de::{DeserializeOwned, IgnoredAny};
use settings::Settings;
use share::Sharing;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::watch;
use vibe_client::{ClientEvent, ConnectionStatus};
use vibe_media::{StreamStats, Viewer, ViewerView};
use vibe_protocol::invite::invite_link;
use vibe_protocol::room::{RoomState, ViewingMode};
use vibe_protocol::{AppError, ErrorCode, ParticipantId};

actions!(
    room,
    [
        ToggleMicrophone,
        ToggleCamera,
        ToggleSharing,
        ToggleChat,
        ToggleFullscreen,
        ToggleFilmSound,
        /// Nothing but the film.
        ToggleTheater,
        CopyInvitation,
        ShowShortcuts,
        /// Escape: closes what is open, then leaves full screen.
        Dismiss,
        NextControl,
        PreviousControl,
    ]
);

const CONTEXT: Option<&str> = Some("Room");
/// While the film or one of its controls has the keyboard. Nothing is written there, so its keys
/// are plain letters.
const FILM: Option<&str> = Some("Film");
/// The controls over a film disappear after this long without mouse or keyboard.
const IDLE: Duration = Duration::from_secs(3);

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
        KeyBinding::new("f", ToggleFullscreen, FILM),
        KeyBinding::new("m", ToggleFilmSound, FILM),
        KeyBinding::new("t", ToggleTheater, FILM),
        KeyBinding::new("?", ShowShortcuts, Some("Room && !TextInput")),
        KeyBinding::new("escape", Dismiss, CONTEXT),
        KeyBinding::new("tab", NextControl, CONTEXT),
        KeyBinding::new("shift-tab", PreviousControl, CONTEXT),
        KeyBinding::new("down", NextControl, Some("Menu")),
        KeyBinding::new("up", PreviousControl, Some("Menu")),
        KeyBinding::new("f11", ToggleFullscreen, CONTEXT),
        #[cfg(target_os = "macos")]
        KeyBinding::new("ctrl-cmd-f", ToggleFullscreen, CONTEXT),
    ]);
    popouts::bind_keys(cx);
}

pub enum RoomEvent {
    /// Not in the room any more: left (`None`), or why it ended.
    Ended(Option<ErrorCode>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sheet {
    /// What is under "More". Small, and next to its button.
    Menu,
    Invite,
    Settings,
    Shortcuts,
    /// What to share: first, or instead of what is shared now.
    Share,
    /// The sound and quality of this person's share, and who gets it.
    Stream,
    /// Before a call: a look at oneself, and what is on.
    Lobby,
    /// The same devices during a call.
    Devices,
    /// Who is where during a call. Small, and above its button.
    Layout,
    /// Asks before something else is watched, because that ends this person's share.
    Mode(ViewingMode),
    /// One of the photos that this person took, large.
    Photo(u64),
    /// Asks before leaving while something is running.
    Leave {
        and_quit: bool,
    },
}

/// What stands beside the stage, or over its right edge in a narrow window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Panel {
    Chat,
    People,
}

struct Watching {
    viewer: Viewer,
    view: ViewerView,
    /// How it arrives.
    readings: Option<StreamStats>,
    _follow: [Task<()>; 2],
}

pub struct RoomView {
    core: Core,
    /// The one that all of this is in. Only what `popouts` has is in others.
    window: AnyWindowHandle,
    me: ParticipantId,
    room: Arc<RoomState>,
    status: ConnectionStatus,
    focus: FocusHandle,

    stage: Entity<VideoView>,
    watching: Option<Watching>,
    film: Film,
    sharing: Sharing,
    call: CallPart,
    gear: Gear,
    seating: Seating,
    photos: Photos,
    popouts: Popouts,
    /// Nothing but moving pictures, over the whole window: the controls may go away.
    pictures_only: bool,
    chat: Entity<Chat>,
    unread: usize,
    panel: Option<Panel>,
    panel_focus: FocusHandle,
    /// The buttons that open the panels. The keyboard goes back to them.
    chat_button: FocusHandle,
    people_button: FocusHandle,
    /// Whose actions are shown among the people.
    person_open: Option<ParticipantId>,

    sheet: Option<Sheet>,
    sheet_focus: FocusHandle,
    /// Where the keyboard was before a sheet opened.
    focus_before: Option<FocusHandle>,
    /// The newest comes last.
    notices: Vec<Notice>,
    invitation: Invitation,
    companion: Companion,
    /// Draws the time of what plays on Netflix again and again.
    ticking: Option<Task<()>>,
    settings: Settings,
    report: Report,
    /// Requests that the server has not answered yet.
    asking: HashSet<&'static str>,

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
        let link = invite_link(&core.client.config().web_url, &room.id);
        let view = cx.new(|cx: &mut Context<Self>| {
            let stage = cx.new(|cx| VideoView::stage(&core.renderer, cx));
            cx.subscribe(&stage, |_, _, _: &ModeChanged, cx| cx.notify())
                .detach();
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
            cx.on_release(|this, cx| this.photos.clear(cx)).detach();
            cx.on_app_quit(|this, _| {
                this.leave_at_last();
                std::future::ready(())
            })
            .detach();
            let codecs = core.engine.codecs();
            let film = Film::new(preferences(cx), cx);
            film.picture.show_in(stage.read(cx).stream());
            let mut this = Self {
                call: CallPart::new(),
                gear: Gear::new(&core, cx),
                seating: Seating::new(cx),
                photos: Photos::default(),
                popouts: Popouts::default(),
                window: window.window_handle(),
                pictures_only: false,
                status: core.client.status(),
                core,
                me,
                room,
                focus: cx.focus_handle(),
                stage,
                watching: None,
                film,
                sharing: Sharing::new(preferences(cx), codecs),
                chat,
                unread: 0,
                panel: None,
                panel_focus: cx.focus_handle(),
                chat_button: cx.focus_handle().tab_index(0).tab_stop(true),
                people_button: cx.focus_handle().tab_index(0).tab_stop(true),
                person_open: None,
                sheet: None,
                sheet_focus: cx.focus_handle(),
                focus_before: None,
                notices: Vec::new(),
                invitation: Invitation::new(link, cx),
                companion: Companion::default(),
                ticking: None,
                settings: Settings::new(cx),
                report: Report::default(),
                asking: HashSet::new(),
                controls_shown: true,
                last_used: Instant::now(),
                hiding: None,
                leaving: false,
                awake: None,
                _events: following,
            };
            this.follow_name_field(window, cx);
            this.follow_share(cx);
            this.follow_playback(cx);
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
                self.follow_mode(&before, cx);
                self.follow_people(&before, cx);
                self.follow_companion(&before, cx);
                self.follow_playback(cx);
                self.follow_tab(&before, cx);
                self.follow_share(cx);
            }
            ClientEvent::Chat => {
                let news = self.chat.update(cx, |chat, cx| chat.refresh(cx));
                if let Some(news) = news
                    && self.panel_shown() != Some(Panel::Chat)
                {
                    self.unread += news.count;
                    self.announce_message(news.last, cx);
                }
            }
            ClientEvent::Ended(reason) => cx.emit(RoomEvent::Ended(reason)),
            ClientEvent::Clock => {}
            // The media sessions listen for themselves.
            ClientEvent::Resumed | ClientEvent::Signal(_) | ClientEvent::CallQuality(_) => return,
        }
        cx.notify();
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

    /// Asks the server for something, and says so when it refuses. Asking again does nothing
    /// until it has answered.
    fn ask(&mut self, event: &'static str, payload: serde_json::Value, cx: &mut Context<Self>) {
        self.ask_then(event, payload, cx, |_, _| {});
    }

    fn ask_then(
        &mut self,
        event: &'static str,
        payload: serde_json::Value,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        self.ask_for::<IgnoredAny>(event, payload, cx, |this, result, cx| match result {
            Ok(_) => done(this, cx),
            Err(error) => this.complain(error.user_message(), cx),
        });
    }

    fn ask_for<T: DeserializeOwned + Send + 'static>(
        &mut self,
        event: &'static str,
        payload: serde_json::Value,
        cx: &mut Context<Self>,
        answered: impl FnOnce(&mut Self, Result<T, AppError>, &mut Context<Self>) + 'static,
    ) {
        if self.leaving || !self.asking.insert(event) {
            return;
        }
        let client = self.core.client.clone();
        let asking = async move { client.request::<T>(event, payload).await };
        let answer = self.core.runtime.run(asking);
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let answer = answer.unwrap_or_else(|| Err(ErrorCode::InternalError.into()));
            let _ = this.update(cx, |this, cx| {
                this.asking.remove(event);
                answered(this, answer, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn is_asking(&self, event: &'static str) -> bool {
        self.asking.contains(event)
    }

    /// Hears of everything that a session publishes, for as long as the task is kept.
    fn mirror<T: Clone + 'static>(
        mut from: watch::Receiver<T>,
        cx: &mut Context<Self>,
        put: impl Fn(&mut Self, T, &mut Context<Self>) + 'static,
    ) -> Task<()> {
        cx.spawn(async move |this, cx| {
            while from.changed().await.is_ok() {
                let news = from.borrow_and_update().clone();
                let put = this.update(cx, |this, cx| {
                    put(this, news, cx);
                    cx.notify();
                });
                if put.is_err() {
                    return;
                }
            }
        })
    }

    fn update_awake(&mut self) {
        let needed = self.watching.is_some() || self.is_sharing() || self.call.is_in();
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

    /// Only over a film that runs well, or cameras that fill the screen. Never while sharing:
    /// Stop must stay in reach.
    fn may_hide(&self, cx: &App) -> bool {
        self.pictures_only
            && (self.watching.is_none() || self.is_film_running(cx))
            && self.sheet.is_none()
            && !self
                .notices
                .iter()
                .any(|notice| notice.about == Subject::Room)
            && !self.sharing.is_busy()
            && self.shared_tab().is_none()
            && self.status == ConnectionStatus::Connected
    }

    fn open_sheet(&mut self, sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet.is_none() {
            self.focus_before = window.focused(cx);
        }
        self.put_sheet(Some(sheet), cx);
        window.focus(&self.sheet_focus, cx);
    }

    /// Closed without doing anything: the keyboard goes back to where it was.
    fn close_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.put_sheet(None, cx);
        let before = self.focus_before.take();
        window.focus(before.as_ref().unwrap_or(&self.focus), cx);
    }

    /// Closed because what it was for has begun. The control that opened it is another one now,
    /// so the keyboard only goes back to a message that was being written. Focusing a control
    /// that is gone can leave the window without any shortcut.
    fn finish_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.put_sheet(None, cx);
        let writing = self.chat.focus_handle(cx);
        let before = self.focus_before.take();
        let next = match before {
            Some(before) if self.panel == Some(Panel::Chat) && before == writing => writing,
            _ => self.focus.clone(),
        };
        window.focus(&next, cx);
    }

    fn toggle_panel(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel_shown() == Some(panel) {
            self.panel = None;
            self.person_open = None;
            let button = match panel {
                Panel::Chat => &self.chat_button,
                Panel::People => &self.people_button,
            };
            window.focus(button, cx);
            cx.notify();
        } else {
            self.open_panel(panel, window, cx);
        }
    }

    fn open_panel(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Self>) {
        self.panel = Some(panel);
        self.film.theater = false;
        if panel == Panel::Chat {
            self.unread = 0;
            self.dismiss_notice(Subject::Chat, cx);
            self.chat.read(cx).show_latest();
            window.focus(&self.chat.focus_handle(cx), cx);
        } else {
            window.focus(&self.panel_focus, cx);
        }
        cx.notify();
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet.is_some() {
            self.close_sheet(window, cx);
        } else if let Some(notice) = self.notices.last() {
            self.dismiss_notice(notice.about, cx);
        } else if window.is_fullscreen() {
            window.toggle_fullscreen();
        } else if self.film.theater {
            self.toggle_theater(cx);
        } else if let Some(panel) = self.panel
            && self.panel_focus.contains_focused(window, cx)
        {
            self.toggle_panel(panel, window, cx);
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

    /// Leaves, after asking when that ends a call or a share. Returns whether it asks.
    pub fn ask_to_leave(
        &mut self,
        and_quit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let asks = self.is_sharing() || self.call.is_in();
        if asks {
            self.open_sheet(Sheet::Leave { and_quit }, window, cx);
        } else {
            self.leave(and_quit, cx);
        }
        asks
    }

    /// Releases the devices, tells the room, and forgets the session, in this order.
    fn leave(&mut self, and_quit: bool, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        self.leaving = true;
        self.put_sheet(None, cx);
        self.close_popout(Popout::Film, cx);
        self.close_popout(Popout::Call, cx);
        self.watching = None;
        let share = self.sharing.take();
        let call = self.call.take();
        self.release_gear();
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

    /// macOS ends the app without asking it when somebody quits in the Dock or logs out. The
    /// others must not wait for a person who is gone; the devices end with the app.
    fn leave_at_last(&mut self) {
        if !std::mem::replace(&mut self.leaving, true) {
            let client = self.core.client.clone();
            self.core
                .runtime
                .finish(async move { client.leave().await });
        }
    }
}
