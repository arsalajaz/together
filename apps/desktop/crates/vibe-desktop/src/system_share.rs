//! The system's own way to send something to somebody: Messages, Mail, AirDrop and so on.

use gpui::{Pixels, Point, Window};

/// macOS only. The one of Windows needs an app that is installed as a package.
pub const IS_AVAILABLE: bool = cfg!(target_os = "macos");

#[cfg(target_os = "macos")]
thread_local! {
    /// Lives for as long as its list may be open: until the next one.
    static PICKER: std::cell::RefCell<
        Option<objc2::rc::Retained<objc2_app_kit::NSSharingServicePicker>>,
    > = const { std::cell::RefCell::new(None) };
}

/// Closes the list, for the walkthrough. Returns whether there was one.
#[cfg(all(target_os = "macos", feature = "synthetic"))]
pub fn close() -> bool {
    PICKER.take().map(|picker| picker.close()).is_some()
}

/// Shows the system's list next to `place`. Whatever is chosen there happens outside of Vibe.
#[cfg(target_os = "macos")]
pub fn offer(link: &str, place: Point<Pixels>, window: &Window) -> Option<()> {
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSSharingServicePicker, NSView};
    use objc2_foundation::{
        NSArray, NSPoint, NSRect, NSRectEdge, NSRunLoop, NSSize, NSString, NSURL,
    };
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    MainThreadMarker::new()?;
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // SAFETY: GPUI's window hands out its view, which lives as long as the window does, and
    // this is the main thread. From here on it is retained.
    let view = unsafe { Retained::retain(handle.ns_view.cast::<NSView>().as_ptr())? };
    let url = NSURL::URLWithString(&NSString::from_str(link))?;
    // The view counts from its lower edge.
    let height = view.bounds().size.height;
    let origin = NSPoint::new(
        f64::from(f32::from(place.x)),
        height - f64::from(f32::from(place.y)),
    );
    let show = RcBlock::new(move || {
        let items = NSArray::from_slice(&[&*url]);
        // SAFETY: a URL is one of the things that can be shared.
        let picker = unsafe {
            NSSharingServicePicker::initWithItems(
                NSSharingServicePicker::alloc(),
                items.cast_unchecked(),
            )
        };
        picker.showRelativeToRect_ofView_preferredEdge(
            NSRect::new(origin, NSSize::new(1.0, 1.0)),
            &view,
            NSRectEdge::NSMinYEdge,
        );
        PICKER.set(Some(picker));
    });
    // Later, and not in a task of the app: the list has an event loop of its own, in which the
    // app must go on drawing.
    // SAFETY: the block is run once, on this thread, which owns everything in it.
    unsafe { NSRunLoop::mainRunLoop().performBlock(&show) };
    Some(())
}

#[cfg(not(target_os = "macos"))]
pub fn offer(_: &str, _: Point<Pixels>, _: &Window) -> Option<()> {
    None
}
