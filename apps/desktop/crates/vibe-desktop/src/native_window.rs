//! What the system can do with a window that GPUI does not offer.

use gpui::{App, Window};

/// Some part of it is on a screen. Pictures for a window that is minimized or covered are only
/// thrown away. In doubt, it is.
pub fn is_in_sight(window: &Window) -> bool {
    #[cfg(feature = "synthetic")]
    if let Some(pretended) = crate::devices::synthetic::sight() {
        return pretended;
    }
    system::is_in_sight(window).unwrap_or(true)
}

/// Takes it off the screen, with everything in it as it is.
pub fn hide(window: &Window, cx: &App) {
    later(window, cx, system::hide);
}

/// Back to where it was, in front of everything else.
pub fn show(window: &Window, cx: &App) {
    later(window, cx, system::show);
    window.activate_window();
}

/// The system tells the window at once what happens to it, and the window asks the app, which is
/// busy as long as this is called.
fn later(window: &Window, cx: &App, act: fn(&system::Native)) {
    if let Some(window) = system::native(window) {
        cx.foreground_executor()
            .spawn(async move { act(&window) })
            .detach();
    }
}

/// Above the windows of all apps, on every desktop, and still there while another app is used.
pub fn keep_on_top(window: &Window) {
    if system::keep_on_top(window).is_none() {
        tracing::warn!("a small window does not stay on top");
    }
}

/// Leaves it out of what others see of this screen. Not every version of macOS honours that.
pub fn hide_from_captures(window: &Window, hidden: bool) {
    if system::hide_from_captures(window, hidden).is_none() {
        tracing::debug!("the window can be seen in captures");
    }
}

/// The buttons that close and resize it, where they lie over what it shows.
pub fn show_buttons(window: &Window, shown: bool) {
    let _ = system::show_buttons(window, shown);
}

#[cfg(target_os = "macos")]
mod system {
    use block2::RcBlock;
    use gpui::Window;
    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{
        NSFloatingWindowLevel, NSView, NSWindow, NSWindowButton, NSWindowCollectionBehavior,
        NSWindowDidExitFullScreenNotification, NSWindowOcclusionState, NSWindowSharingType,
        NSWindowStyleMask,
    };
    use objc2_foundation::NSNotificationCenter;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::cell::RefCell;
    use std::rc::Rc;

    pub type Native = Retained<NSWindow>;

    pub fn native(window: &Window) -> Option<Native> {
        MainThreadMarker::new()?;
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return None;
        };
        // SAFETY: GPUI's window hands out its view, which lives as long as the window does, and
        // this is the main thread.
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        view.window()
    }

    pub fn hide(window: &Native) {
        if !window.styleMask().contains(NSWindowStyleMask::FullScreen) {
            window.orderOut(None);
            return;
        }
        // Hidden at once, it would leave its black screen behind.
        let center = NSNotificationCenter::defaultCenter();
        let waiting = Rc::new(RefCell::new(None::<Retained<AnyObject>>));
        let (hidden, ended) = (window.clone(), waiting.clone());
        let hide = RcBlock::new(move |_| {
            if let Some(waiting) = ended.take() {
                // SAFETY: it is what the same center returned below.
                unsafe { NSNotificationCenter::defaultCenter().removeObserver(&waiting) };
                hidden.orderOut(None);
            }
        });
        // SAFETY: the window is an object that sends this, and without a queue the block runs
        // where that happens: on this thread, which owns everything in it.
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSWindowDidExitFullScreenNotification),
                Some(window),
                None,
                &hide,
            )
        };
        *waiting.borrow_mut() = Some(observer.into());
        window.toggleFullScreen(None);
    }

    pub fn show(window: &Native) {
        if window.isMiniaturized() {
            window.deminiaturize(None);
        }
    }

    pub fn is_in_sight(window: &Window) -> Option<bool> {
        let state = native(window)?.occlusionState();
        Some(state.contains(NSWindowOcclusionState::Visible))
    }

    pub fn keep_on_top(window: &Window) -> Option<()> {
        let window = native(window)?;
        window.setLevel(NSFloatingWindowLevel);
        window.setHidesOnDeactivate(false);
        // Also over an app on a full screen.
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        Some(())
    }

    pub fn hide_from_captures(window: &Window, hidden: bool) -> Option<()> {
        native(window)?.setSharingType(if hidden {
            NSWindowSharingType::None
        } else {
            NSWindowSharingType::ReadOnly
        });
        Some(())
    }

    pub fn show_buttons(window: &Window, shown: bool) -> Option<()> {
        let window = native(window)?;
        for button in [
            NSWindowButton::CloseButton,
            NSWindowButton::MiniaturizeButton,
            NSWindowButton::ZoomButton,
        ] {
            window.standardWindowButton(button)?.setHidden(!shown);
        }
        Some(())
    }
}

#[cfg(target_os = "windows")]
mod system {
    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_TOPMOST, IsIconic, IsWindowVisible, SW_HIDE, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SetWindowDisplayAffinity, SetWindowPos, ShowWindow, WDA_EXCLUDEFROMCAPTURE,
        WDA_NONE,
    };

    pub type Native = HWND;

    pub fn native(window: &Window) -> Option<Native> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        match handle.as_raw() {
            RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
            _ => None,
        }
    }

    pub fn hide(window: &Native) {
        // SAFETY: a window that is gone by now is only an error.
        let _ = unsafe { ShowWindow(*window, SW_HIDE) };
    }

    pub fn show(window: &Native) {
        // SAFETY: as above.
        let _ = unsafe { ShowWindow(*window, SW_SHOW) };
    }

    /// Not hidden, not minimized, and not on another virtual desktop. Windows does not say when
    /// others cover it.
    pub fn is_in_sight(window: &Window) -> Option<bool> {
        let window = native(window)?;
        let mut cloaked = 0u32;
        // SAFETY: these only read, and a handle that is gone is an error. `cloaked` is as large
        // as it is said to be.
        unsafe {
            if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
                return Some(false);
            }
            let place = (&raw mut cloaked).cast();
            DwmGetWindowAttribute(window, DWMWA_CLOAKED, place, size_of::<u32>() as u32).ok()?;
        }
        Some(cloaked == 0)
    }

    pub fn keep_on_top(window: &Window) -> Option<()> {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // SAFETY: only changes the order of a window of this app.
        unsafe { SetWindowPos(native(window)?, Some(HWND_TOPMOST), 0, 0, 0, 0, flags).ok() }
    }

    /// Before version 2004, Windows has no such thing, and says so.
    pub fn hide_from_captures(window: &Window, hidden: bool) -> Option<()> {
        let how = if hidden {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        // SAFETY: the window belongs to this app.
        unsafe { SetWindowDisplayAffinity(native(window)?, how).ok() }
    }

    /// They have a bar of their own.
    pub fn show_buttons(_: &Window, _: bool) -> Option<()> {
        Some(())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod system {
    use gpui::Window;

    pub type Native = ();

    pub fn native(_: &Window) -> Option<Native> {
        None
    }

    pub fn hide(_: &Native) {}

    pub fn show(_: &Native) {}

    pub fn is_in_sight(_: &Window) -> Option<bool> {
        None
    }

    pub fn keep_on_top(_: &Window) -> Option<()> {
        None
    }

    pub fn hide_from_captures(_: &Window, _: bool) -> Option<()> {
        None
    }

    pub fn show_buttons(_: &Window, _: bool) -> Option<()> {
        None
    }
}

/// Whether it is as `keep_on_top` and `hide_from_captures` leave it, for the walkthrough.
#[cfg(all(target_os = "macos", feature = "synthetic"))]
pub fn state(window: &Window) -> Option<(bool, bool)> {
    use objc2_app_kit::{NSFloatingWindowLevel, NSWindowCollectionBehavior, NSWindowSharingType};
    let window = system::native(window)?;
    let everywhere = NSWindowCollectionBehavior::CanJoinAllSpaces;
    let on_top = window.level() == NSFloatingWindowLevel
        && !window.hidesOnDeactivate()
        && window.collectionBehavior().contains(everywhere);
    Some((on_top, window.sharingType() == NSWindowSharingType::None))
}

/// The same for Windows.
#[cfg(all(target_os = "windows", feature = "synthetic"))]
pub fn state(window: &Window) -> Option<(bool, bool)> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowDisplayAffinity, GetWindowLongPtrW, WDA_EXCLUDEFROMCAPTURE,
        WS_EX_TOPMOST,
    };
    let window = system::native(window)?;
    let mut affinity = 0;
    // SAFETY: only reads the state of a window of this app.
    let style = unsafe {
        GetWindowDisplayAffinity(window, &mut affinity).ok()?;
        GetWindowLongPtrW(window, GWL_EXSTYLE)
    };
    let on_top = style as u32 & WS_EX_TOPMOST.0 != 0;
    Some((on_top, affinity == WDA_EXCLUDEFROMCAPTURE.0))
}

/// Whether it is on the screen at all, also covered or minimized, for the walkthrough.
#[cfg(all(target_os = "macos", feature = "synthetic"))]
pub fn is_shown(window: &Window) -> bool {
    system::native(window).is_some_and(|window| window.isVisible() || window.isMiniaturized())
}

/// The same for Windows.
#[cfg(all(target_os = "windows", feature = "synthetic"))]
pub fn is_shown(window: &Window) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    // SAFETY: only reads the state of a window of this app.
    system::native(window).is_some_and(|window| unsafe { IsWindowVisible(window).as_bool() })
}

/// Presses the system's own button, for the walkthrough.
#[cfg(all(target_os = "macos", feature = "synthetic"))]
pub fn press_close(window: &Window) {
    if let Some(window) = system::native(window) {
        // Later, as with a real click: the window tells the app about it.
        let press = block2::RcBlock::new(move || window.performClose(None));
        // SAFETY: the block is run once, on this thread, which owns everything in it.
        unsafe { objc2_foundation::NSRunLoop::mainRunLoop().performBlock(&press) };
    }
}
