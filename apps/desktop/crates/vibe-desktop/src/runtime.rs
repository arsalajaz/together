//! The network and media run on Tokio, the interface on GPUI's own executor. This is the bridge.

use futures_util::future::FutureExt;
use gpui::{App, Global};

#[derive(Clone)]
pub struct Runtime(tokio::runtime::Handle);

impl Global for Runtime {}

impl Runtime {
    pub fn new(handle: tokio::runtime::Handle) -> Self {
        Self(handle)
    }

    pub fn of(cx: &App) -> Self {
        cx.global::<Self>().clone()
    }

    /// Runs on Tokio, and goes on even when nobody waits for the result any more: leaving a
    /// room must reach the server although its window is gone. `None` when it panicked.
    pub fn run<T, F>(&self, future: F) -> impl Future<Output = Option<T>> + use<T, F>
    where
        T: Send + 'static,
        F: Future<Output = T> + Send + 'static,
    {
        self.0.spawn(future).map(Result::ok)
    }

    /// For work that blocks, like opening a camera.
    pub fn block<T, F>(&self, work: F) -> impl Future<Output = Option<T>> + use<T, F>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        self.0.spawn_blocking(work).map(Result::ok)
    }

    /// Drops something whose end takes a moment, away from the interface.
    pub fn discard(&self, thing: impl Send + 'static) {
        self.0.spawn_blocking(move || drop(thing));
    }

    /// The media engine expects to be used inside of Tokio.
    pub fn enter(&self) -> tokio::runtime::EnterGuard<'_> {
        self.0.enter()
    }
}
