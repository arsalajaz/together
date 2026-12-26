//! Where the controls are on the window, for the walkthrough that uses them like a person.
//! Development builds only.

use gpui::AnyElement;

#[cfg(feature = "synthetic")]
mod known {
    use super::AnyElement;
    use gpui::{Bounds, Pixels, canvas, prelude::*};
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        static PLACES: RefCell<HashMap<&'static str, Bounds<Pixels>>> = RefCell::default();
    }

    /// Remembers where its parent was drawn last.
    pub fn mark(id: &'static str) -> Option<AnyElement> {
        let place = canvas(
            move |bounds, _, _| {
                PLACES.with_borrow_mut(|places| places.insert(id, bounds));
            },
            |_, (), _, _| (),
        );
        Some(place.absolute().inset_0().into_any_element())
    }

    pub fn find(id: &str) -> Option<Bounds<Pixels>> {
        PLACES.with_borrow(|places| places.get(id).copied())
    }

    /// Before drawing again: afterwards only what is there now can be found.
    pub fn forget() {
        PLACES.with_borrow_mut(HashMap::clear);
    }
}

#[cfg(feature = "synthetic")]
pub use known::{find, forget, mark};

#[cfg(not(feature = "synthetic"))]
pub fn mark(_: &'static str) -> Option<AnyElement> {
    None
}
