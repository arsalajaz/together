//! One video in several places at once, such as two windows.

use crate::frame::{Picture, Rotation};
use crate::stream::{Frame, Shared, VideoStream};
use parking_lot::Mutex;
use std::sync::{Arc, Weak};

/// A frame that several places keep. Only the render thread reads it, so nobody ever waits.
#[derive(Clone)]
struct Held(Arc<Mutex<Box<dyn Frame>>>);

impl Frame for Held {
    fn with_picture(&self, read: &mut dyn FnMut(Picture<'_>)) {
        self.0.lock().with_picture(read);
    }

    fn rotation(&self) -> Rotation {
        self.0.lock().rotation()
    }

    #[cfg(target_os = "macos")]
    fn pixel_buffer(&self) -> Option<crate::PixelBuffer> {
        self.0.lock().pixel_buffer()
    }
}

/// Passes every frame on to all of its places. A place that is gone is forgotten by itself.
#[derive(Default)]
pub struct Broadcast(Mutex<State>);

#[derive(Default)]
struct State {
    places: Vec<Weak<Shared>>,
    /// For a new place: a shared screen can stand still.
    last: Option<Held>,
}

impl Broadcast {
    /// Shows it there too, beginning with the newest frame.
    pub fn show_in(&self, place: &VideoStream) {
        let mut state = self.0.lock();
        let shared = Arc::downgrade(&place.shared);
        if state.places.iter().any(|known| known.ptr_eq(&shared)) {
            return;
        }
        state.places.push(shared);
        if let Some(last) = &state.last {
            place.push(Box::new(last.clone()));
        }
    }

    /// Not there any more. That place is empty afterwards.
    pub fn leave(&self, place: &VideoStream) {
        let mut state = self.0.lock();
        let shared = Arc::downgrade(&place.shared);
        state.places.retain(|known| !known.ptr_eq(&shared));
        place.clear();
    }

    pub fn push(&self, frame: Box<dyn Frame>) {
        let frame = Held(Arc::new(Mutex::new(frame)));
        let mut state = self.0.lock();
        state.each(|place| place.push(Box::new(frame.clone())));
        state.last = Some(frame);
    }

    /// Removes the picture everywhere, for example when a share ends.
    pub fn clear(&self) {
        let mut state = self.0.lock();
        state.last = None;
        state.each(VideoStream::clear);
    }
}

impl State {
    fn each(&mut self, tell: impl Fn(&VideoStream)) {
        self.places.retain(|place| {
            let Some(shared) = place.upgrade() else {
                return false;
            };
            tell(&VideoStream { shared });
            true
        });
    }
}
