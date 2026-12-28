//! The network and media run on Tokio, the interface on GPUI's own executor. This is the bridge.

use futures_util::future::FutureExt;
use gpui::{App, Global};
use tokio::task::JoinSet;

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

    /// Waits until it is done, with the whole interface. Only for the last moment of the app.
    pub fn finish<T>(&self, future: impl Future<Output = T>) -> T {
        self.0.block_on(future)
    }

    /// Runs on Tokio until it is done, or until nobody waits for the result any more.
    pub fn run_while_wanted<T, F>(&self, future: F) -> impl Future<Output = Option<T>> + use<T, F>
    where
        T: Send + 'static,
        F: Future<Output = T> + Send + 'static,
    {
        // It ends its tasks when it is dropped.
        let mut tasks = JoinSet::new();
        tasks.spawn_on(future, &self.0);
        async move { tasks.join_next().await?.ok() }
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

/// Something whose end takes a moment, wherever it is dropped.
pub struct Discarded<T: Send + 'static> {
    runtime: Runtime,
    thing: Option<T>,
}

impl<T: Send + 'static> Discarded<T> {
    pub fn new(runtime: Runtime, thing: T) -> Self {
        Self {
            runtime,
            thing: Some(thing),
        }
    }
}

impl<T: Send + 'static> Drop for Discarded<T> {
    fn drop(&mut self) {
        if let Some(thing) = self.thing.take() {
            self.runtime.discard(thing);
        }
    }
}
