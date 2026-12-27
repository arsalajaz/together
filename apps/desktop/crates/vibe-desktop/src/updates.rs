//! Newer versions of the app, as the interface sees them. How they come here and take the old
//! one's place is in `vibe-update`.
//!
//! Nothing here interrupts anybody. A new version is fetched while the first screen is open,
//! because in a room the connection belongs to the people in it, and installed when the app is
//! closed.

use crate::preferences::preferences;
use crate::runtime::Runtime;
use gpui::{App, AppContext as _, Context, Entity, Global, Task};
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vibe_update::{Obstacle, Offer, Ready, UpdateError, Updater, Version};

/// How long an answer counts.
const FRESH: Duration = Duration::from_secs(6 * 60 * 60);
/// How soon it is tried again without one, such as after a start without a network.
const AGAIN: Duration = Duration::from_secs(15 * 60);

/// What is installed after everything else has ended, and whether the app opens again.
static LAST: Mutex<Option<(Ready, bool)>> = Mutex::new(None);

pub enum State {
    /// Nothing that anybody has to know.
    Quiet,
    /// Somebody asked, and waits.
    Asking,
    /// The answer for whoever asked: this one is the newest.
    Newest,
    Getting(Version),
    Ready(Ready),
    ByHand {
        version: Version,
        why: Obstacle,
        installer: String,
    },
    NeedsNewerSystem(Version),
    /// The answer for whoever asked: it did not work.
    Failed,
}

pub struct Updates {
    updater: Arc<Updater>,
    runtime: Runtime,
    state: State,
    in_room: bool,
    /// When there was an answer.
    known: Option<Instant>,
    /// Somebody waits for an answer.
    asked: bool,
    /// Somebody asked for the one that is ready, so it is also installed for whoever turned
    /// updates off.
    wanted: bool,
    restarts: bool,
    /// Ends when it is dropped.
    work: Option<Task<()>>,
}

struct Shared(Entity<Updates>);

impl Global for Shared {}

/// `None` in a build that has no address for updates.
pub fn updates(cx: &App) -> Option<Entity<Updates>> {
    cx.try_global::<Shared>().map(|shared| shared.0.clone())
}

/// Must run once, after the choices are there.
pub fn start(updater: Updater, runtime: Runtime, cx: &mut App) {
    let shared = cx.new(|cx| Updates::new(updater, runtime, cx));
    cx.set_global(Shared(shared));
    cx.on_app_quit(|cx| {
        if let Some(updates) = updates(cx) {
            let last = updates.update(cx, Updates::take);
            *LAST.lock() = last;
        }
        // macOS ends the app without returning to `main`, and two apps trade places at once.
        // Windows returns there, and must not start a program from in here.
        if cfg!(target_os = "macos") {
            finish();
        }
        std::future::ready(())
    })
    .detach();
}

/// Installs what is ready. For the end of `main`, when there is no window any more.
pub fn finish() {
    let Some((ready, restart)) = LAST.lock().take() else {
        return;
    };
    let version = ready.version().clone();
    match ready.install(restart) {
        Ok(()) => tracing::info!(%version, "installed an update"),
        Err(error) => tracing::error!(%version, %error, "an update could not be installed"),
    }
}

impl Updates {
    fn new(updater: Updater, runtime: Runtime, cx: &mut Context<Self>) -> Self {
        let updater = Arc::new(updater);
        let (old, blocking) = (updater.clone(), runtime.clone());
        cx.spawn(async move |this, cx| {
            blocking.block(move || old.tidy()).await;
            while this.update(cx, |this, cx| this.look_by_itself(cx)).is_ok() {
                cx.background_executor().timer(AGAIN).await;
            }
        })
        .detach();
        Self {
            updater,
            runtime,
            state: State::Quiet,
            in_room: false,
            known: None,
            asked: false,
            wanted: false,
            restarts: false,
            work: None,
        }
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// From now on, or no longer, the connection belongs to a room.
    pub fn set_in_room(&mut self, in_room: bool, cx: &mut Context<Self>) {
        self.in_room = in_room;
        if in_room {
            if self.work.take().is_some() {
                // What is there of it stays, and it goes on as soon as the room is left.
                self.known = None;
                self.asked = false;
                self.become_(State::Quiet, cx);
            } else if matches!(self.state, State::Newest | State::Failed) {
                // The answer to an old question.
                self.become_(State::Quiet, cx);
            }
        }
        self.look_by_itself(cx);
    }

    fn look_by_itself(&mut self, cx: &mut Context<Self>) {
        let is_known = self.known.is_some_and(|known| known.elapsed() < FRESH);
        if preferences(cx).update_by_itself && !is_known {
            self.look(cx);
        }
    }

    /// Somebody wants to know.
    pub fn ask(&mut self, cx: &mut Context<Self>) {
        if self.in_room || matches!(self.state, State::Getting(_) | State::Ready(_)) {
            return;
        }
        self.asked = true;
        // Also if the app is looking by itself at this moment.
        self.become_(State::Asking, cx);
        self.look(cx);
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        if self.in_room || self.work.is_some() || matches!(self.state, State::Ready(_)) {
            return;
        }
        let (updater, runtime) = (self.updater.clone(), self.runtime.clone());
        self.work = Some(cx.spawn(async move |this, cx| {
            let looking = updater.clone();
            let looking = runtime.run_while_wanted(async move { looking.check().await });
            let found = match looking.await {
                Some(Ok(Offer::Here { version, package })) => {
                    let getting = State::Getting(version.clone());
                    let _ = this.update(cx, |this, cx| this.become_(getting, cx));
                    let getting = async move { updater.prepare(&version, &package).await };
                    let ready = runtime.run_while_wanted(getting).await;
                    ready.map(|ready| ready.map(State::Ready))
                }
                Some(Ok(Offer::Nothing)) => Some(Ok(State::Newest)),
                Some(Ok(Offer::NeedsNewerSystem(version))) => {
                    Some(Ok(State::NeedsNewerSystem(version)))
                }
                Some(Ok(Offer::ByHand {
                    version,
                    why,
                    installer,
                })) => Some(Ok(State::ByHand {
                    version,
                    why,
                    installer,
                })),
                Some(Err(error)) => Some(Err(error)),
                None => None,
            };
            let _ = this.update(cx, |this, cx| this.found(found, cx));
        }));
    }

    fn found(&mut self, found: Option<Result<State, UpdateError>>, cx: &mut Context<Self>) {
        self.work = None;
        let state = match found {
            Some(Ok(state)) => {
                self.known = Some(Instant::now());
                state
            }
            Some(Err(error)) => {
                tracing::warn!(%error, "no update");
                // A file that is wrong now is still wrong in a few minutes.
                let passes = matches!(
                    error,
                    UpdateError::Network(_) | UpdateError::Refused(_) | UpdateError::Busy
                );
                self.known = (!passes).then(Instant::now);
                State::Failed
            }
            None => State::Failed,
        };
        // Only whoever asked hears that there is nothing.
        let asked = std::mem::take(&mut self.asked);
        self.wanted = asked;
        let is_answer = matches!(state, State::Newest | State::Failed);
        let state = if is_answer && !asked {
            State::Quiet
        } else {
            state
        };
        self.become_(state, cx);
    }

    fn become_(&mut self, state: State, cx: &mut Context<Self>) {
        self.state = state;
        cx.notify();
    }

    /// Closes the app, and opens the new one.
    pub fn restart(&mut self, cx: &mut Context<Self>) {
        self.restarts = true;
        cx.quit();
    }

    fn take(&mut self, cx: &mut Context<Self>) -> Option<(Ready, bool)> {
        let wanted = self.restarts || self.wanted || preferences(cx).update_by_itself;
        match std::mem::replace(&mut self.state, State::Quiet) {
            State::Ready(ready) if wanted => Some((ready, self.restarts)),
            _ => None,
        }
    }
}
