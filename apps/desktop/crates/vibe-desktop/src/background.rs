//! Vibe goes on without its window. Closing it only takes it off the screen: a call, a share and
//! the chat stay as they are until somebody opens it again, or quits.
//!
//! On macOS the way back is a click in the Dock, on Windows an icon beside the clock. Where there
//! is no way back, closing the window quits.

use crate::app::Root;
use crate::native_window;
use gpui::{App, Global, Window, WindowHandle};

struct Background {
    window: WindowHandle<Root>,
    #[cfg(target_os = "windows")]
    tray: Option<crate::tray::Tray>,
}

impl Global for Background {}

/// Must run once, when the window opens. The label tells several test profiles apart.
pub fn start(window: &Window, label: Option<&str>, cx: &mut App) {
    let Some(window) = window.window_handle().downcast::<Root>() else {
        return;
    };
    #[cfg(not(target_os = "windows"))]
    let _ = label;
    #[cfg(target_os = "windows")]
    let tray = put_into_tray(label, cx);
    cx.set_global(Background {
        window,
        #[cfg(target_os = "windows")]
        tray,
    });
    // Otherwise the icon stays beside the clock until somebody points at it.
    #[cfg(target_os = "windows")]
    cx.on_app_quit(|cx| {
        cx.global_mut::<Background>().tray = None;
        std::future::ready(())
    })
    .detach();
}

#[cfg(target_os = "windows")]
fn put_into_tray(label: Option<&str>, cx: &mut App) -> Option<crate::tray::Tray> {
    use crate::tray::{Tray, Wish};
    use futures_util::StreamExt as _;

    let (tray, mut wishes) = match Tray::new(label) {
        Ok(both) => both,
        Err(error) => {
            tracing::warn!(%error, "no icon beside the clock");
            return None;
        }
    };
    cx.spawn(async move |cx| {
        while let Some(wish) = wishes.next().await {
            cx.update(|cx| match wish {
                Wish::Open => show(cx),
                Wish::Quit => quit(cx),
            });
        }
    })
    .detach();
    Some(tray)
}

/// Whether there is a way back to a window that is closed.
pub fn has_way_back(cx: &App) -> bool {
    #[cfg(target_os = "windows")]
    return cx
        .try_global::<Background>()
        .is_some_and(|background| background.tray.is_some());
    #[cfg(not(target_os = "windows"))]
    return cfg!(target_os = "macos") && cx.has_global::<Background>();
}

/// Takes the window off the screen, and nothing else.
pub fn hide(window: &Window, in_room: bool, cx: &App) {
    native_window::hide(window, cx);
    // Others may still hear and see this person. On macOS, the menu bar says so itself.
    #[cfg(target_os = "windows")]
    if in_room && let Some(tray) = &cx.global::<Background>().tray {
        tray.say(
            "You’re still in the room",
            "Vibe goes on in the background. Click its icon to open it, or right-click to quit.",
        );
    }
    #[cfg(not(target_os = "windows"))]
    let _ = in_room;
}

/// The window, in front of everything else, wherever it was.
pub fn show(cx: &mut App) {
    let Some(window) = window(cx) else { return };
    cx.activate(true);
    let _ = window.update(cx, |_, window, cx| native_window::show(window, cx));
}

/// Quits from anywhere but the window, which may have to ask something first.
pub fn quit(cx: &mut App) {
    let quitting =
        window(cx).map(|window| window.update(cx, |root, window, cx| root.quit(window, cx)));
    match quitting {
        Some(Ok(asks)) if asks => show(cx),
        Some(Ok(_)) => {}
        _ => cx.quit(),
    }
}

fn window(cx: &App) -> Option<WindowHandle<Root>> {
    cx.try_global::<Background>()
        .map(|background| background.window)
}
