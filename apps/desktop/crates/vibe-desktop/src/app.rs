//! The window: either the first screen or a room.

use crate::background;
use crate::core::Core;
use crate::home::{Home, HomeEvent};
use crate::native_window::hide_from_captures;
use crate::preferences::{self, Store, preferences};
use crate::room::{self, RoomEvent, RoomView};
use crate::theme::{Theme, theme};
use crate::ui::text_input;
use crate::updates::updates;
use crate::words;
use gpui::{
    AnyElement, App, Context, Entity, KeyBinding, Menu, MenuItem, OsAction, Render, Window,
    actions, div, prelude::*, px,
};

actions!(
    vibe,
    [
        Quit,
        CloseWindow,
        ShowWindow,
        Next,
        Previous,
        CheckForUpdates
    ]
);

/// What the app was started with.
#[derive(Debug, Clone, Default)]
pub struct Start {
    /// Prefills the invitation. Never joins by itself.
    pub invite: String,
    /// Tells windows of several test profiles apart.
    pub label: Option<String>,
}

enum Screen {
    Home(Entity<Home>),
    Room(Entity<RoomView>),
    /// The app cannot work at all on this computer, or is set up wrongly.
    Broken(String),
}

pub struct Root {
    core: Option<Core>,
    start: Start,
    screen: Screen,
}

/// Must run once, before the window opens.
pub fn prepare(choices: Store, cx: &mut App) {
    preferences::start(cx, choices);
    cx.set_global(Theme::chosen(
        preferences(cx).appearance,
        cx.window_appearance(),
    ));
    text_input::bind_keys(cx);
    room::bind_keys(cx);
    let quit = if cfg!(target_os = "macos") {
        "cmd-q"
    } else {
        "ctrl-q"
    };
    let close = if cfg!(target_os = "macos") {
        "cmd-w"
    } else {
        "alt-f4"
    };
    cx.bind_keys([
        KeyBinding::new(quit, Quit, None),
        KeyBinding::new(close, CloseWindow, None),
        KeyBinding::new("tab", Next, Some("Home")),
        KeyBinding::new("shift-tab", Previous, Some("Home")),
    ]);
    // While the window is closed.
    cx.on_action(|_: &Quit, cx| background::quit(cx));
    cx.on_action(|_: &ShowWindow, cx| background::show(cx));
    cx.set_menus([
        Menu::new("Vibe").items([
            // Can only be chosen where something listens to it.
            MenuItem::action("Check for Updates…", CheckForUpdates),
            MenuItem::separator(),
            MenuItem::action("Quit Vibe", Quit),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Cut", text_input::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", text_input::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", text_input::Paste, OsAction::Paste),
            MenuItem::os_action("Select All", text_input::SelectAll, OsAction::SelectAll),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Full Screen", room::ToggleFullscreen),
            MenuItem::action("Close", CloseWindow),
            MenuItem::separator(),
            MenuItem::action("Show Vibe", ShowWindow),
        ]),
    ]);
}

impl Root {
    pub fn new(
        core: anyhow::Result<Core>,
        start: Start,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_window_appearance(window, |this, window, cx| {
            this.follow_theme(window, cx);
        })
        .detach();
        cx.observe_global_in::<Store>(window, |this, window, cx| {
            this.follow_theme(window, cx);
        })
        .detach();
        let root = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let handled = root.update(cx, |root, cx| root.close(window, cx));
            // It is only hidden, or the room is left first and then the app quits by itself.
            handled.is_err()
        });
        background::start(window, start.label.as_deref(), cx);
        let (core, screen) = match core {
            Ok(core) => {
                let screen = Self::home(&core, &start, None, window, cx);
                (Some(core), screen)
            }
            Err(error) => (None, Screen::Broken(error.to_string())),
        };
        let this = Self {
            core,
            start,
            screen,
        };
        this.follow_theme(window, cx);
        this
    }

    fn follow_theme(&self, window: &Window, cx: &mut Context<Self>) {
        let theme = Theme::chosen(preferences(cx).appearance, window.appearance());
        cx.set_global(theme);
        cx.refresh_windows();
    }

    fn home(
        core: &Core,
        start: &Start,
        notice: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Screen {
        let home = cx.new(|cx| Home::new(core.clone(), &start.invite, notice, window, cx));
        cx.subscribe_in(&home, window, |this, home, event, window, cx| {
            let HomeEvent::Entered = event;
            // Typed once, kept for the next time.
            let name = home.read(cx).name(cx);
            preferences::choose(cx, |now| now.display_name = name);
            this.start.invite.clear();
            this.enter(window, cx);
        })
        .detach();
        Screen::Home(home)
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let Some(room) = RoomView::new(core, window, cx) else {
            return;
        };
        cx.subscribe_in(&room, window, |this, _, event, window, cx| {
            let RoomEvent::Ended(reason) = event;
            this.show_home(words::ended(*reason), window, cx);
        })
        .detach();
        cx.observe_in(&room, window, |this, _, window, cx| {
            this.set_title(window, cx)
        })
        .detach();
        self.screen = Screen::Room(room);
        self.tell_updates(true, cx);
        self.set_title(window, cx);
        cx.notify();
    }

    fn show_home(&mut self, notice: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        // A share that ended with the room may have left it out.
        hide_from_captures(window, false);
        if let Some(core) = self.core.clone() {
            self.screen = Self::home(&core, &self.start, notice, window, cx);
            self.tell_updates(false, cx);
            self.set_title(window, cx);
            cx.notify();
        }
    }

    fn tell_updates(&self, in_room: bool, cx: &mut Context<Self>) {
        if let Some(updates) = updates(cx) {
            updates.update(cx, |updates, cx| updates.set_in_room(in_room, cx));
        }
    }

    fn set_title(&self, window: &mut Window, cx: &App) {
        let title = match &self.screen {
            Screen::Room(room) => format!("{} – Vibe", room.read(cx).title()),
            _ => "Vibe".into(),
        };
        window.set_window_title(&match &self.start.label {
            Some(label) => format!("{title} ({label})"),
            None => title,
        });
    }

    /// The app goes on without its window, if it can do anything and there is a way back.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_broken = matches!(self.screen, Screen::Broken(_));
        if is_broken || !background::has_way_back(cx) {
            self.quit(window, cx);
        } else {
            background::hide(window, self.room().is_some(), cx);
        }
    }

    /// Returns whether it asks first.
    pub(crate) fn quit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match &self.screen {
            Screen::Room(room) => {
                let room = room.clone();
                room.update(cx, |room, cx| room.ask_to_leave(true, window, cx))
            }
            Screen::Home(_) | Screen::Broken(_) => {
                cx.quit();
                false
            }
        }
    }

    pub fn room(&self) -> Option<&Entity<RoomView>> {
        match &self.screen {
            Screen::Room(room) => Some(room),
            _ => None,
        }
    }
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let screen: AnyElement = match &self.screen {
            Screen::Home(home) => div()
                .size_full()
                .key_context("Home")
                .on_action(|_: &Next, window, cx| window.focus_next(cx))
                .on_action(|_: &Previous, window, cx| window.focus_prev(cx))
                .when_some(updates(cx), |this, updates| {
                    this.on_action(move |_: &CheckForUpdates, _, cx| {
                        updates.update(cx, |updates, cx| updates.ask(cx));
                    })
                })
                .child(home.clone())
                .into_any_element(),
            Screen::Room(room) => room.clone().into_any_element(),
            Screen::Broken(text) => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .child(div().max_w(px(480.0)).text_center().child(text.clone()))
                .into_any_element(),
        };
        div()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .text_size(px(14.0))
            .on_action(cx.listener(|this, _: &Quit, window, cx| {
                this.quit(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| this.close(window, cx)))
            .child(screen)
    }
}
