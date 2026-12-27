//! Where the controls are on the window, for the walkthrough that uses them like a person.
//! Development builds only.

use gpui::{AnyElement, SharedString};

#[cfg(feature = "synthetic")]
mod known {
    use super::{AnyElement, SharedString};
    use gpui::{Bounds, Pixels, Window, WindowId, canvas, prelude::*};
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    struct Place {
        bounds: Bounds<Pixels>,
        seen: bool,
        text: Option<String>,
    }

    thread_local! {
        static PLACES: RefCell<HashMap<(WindowId, SharedString), Place>> = RefCell::default();
        /// The window that is asked about. Others are drawn meanwhile, with the same controls.
        static HERE: Cell<Option<WindowId>> = const { Cell::new(None) };
    }

    fn remember(id: SharedString, place: Place, window: &Window) {
        let id = (window.window_handle().window_id(), id);
        PLACES.with_borrow_mut(|places| places.insert(id, place));
    }

    fn look<T>(id: &str, at: impl FnOnce(&Place) -> T) -> Option<T> {
        let id = (HERE.get()?, id.to_owned().into());
        PLACES.with_borrow(|places| places.get(&id).map(at))
    }

    fn marked(id: SharedString, text: Option<String>) -> Option<AnyElement> {
        let place = canvas(
            move |bounds, window, _| {
                let seen = window.content_mask().bounds.contains(&bounds.center());
                remember(id, Place { bounds, seen, text }, window);
            },
            |_, (), _, _| (),
        );
        Some(place.absolute().inset_0().into_any_element())
    }

    /// Also remembers what its parent says.
    pub fn mark_text(id: impl Into<SharedString>, text: impl AsRef<str>) -> Option<AnyElement> {
        marked(id.into(), Some(text.as_ref().to_owned()))
    }

    /// Remembers where its parent was drawn last.
    pub fn mark(id: impl Into<SharedString>) -> Option<AnyElement> {
        marked(id.into(), None)
    }

    /// Remembers where something was painted that is no element of its own.
    pub fn put(id: &'static str, bounds: Bounds<Pixels>, window: &Window) {
        let (seen, text) = (true, None);
        remember(id.into(), Place { bounds, seen, text }, window);
    }

    /// What an element that is on the window says.
    pub fn text(id: &str) -> Option<String> {
        look(id, |place| place.text.clone())?
    }

    pub fn find(id: &str) -> Option<Bounds<Pixels>> {
        look(id, |place| place.bounds)
    }

    /// Its middle is not scrolled out of sight.
    pub fn is_seen(id: &str) -> bool {
        look(id, |place| place.seen).unwrap_or(false)
    }

    /// Before drawing this window again: afterwards only what is there now can be found, and
    /// only on this one.
    pub fn look_at(window: WindowId) {
        HERE.set(Some(window));
        PLACES.with_borrow_mut(|places| places.retain(|(whose, _), _| *whose != window));
    }
}

#[cfg(feature = "synthetic")]
pub use known::{find, is_seen, look_at, mark, mark_text, put, text};

#[cfg(not(feature = "synthetic"))]
pub fn mark(_: impl Into<SharedString>) -> Option<AnyElement> {
    None
}

#[cfg(not(feature = "synthetic"))]
pub fn put(_: &'static str, _: gpui::Bounds<gpui::Pixels>, _: &gpui::Window) {}

#[cfg(not(feature = "synthetic"))]
pub fn mark_text(_: impl Into<SharedString>, _: impl AsRef<str>) -> Option<AnyElement> {
    None
}
