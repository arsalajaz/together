//! An evening with Vibe, from the first screen to leaving: the real window and the real server,
//! used by mouse and keyboard events, with test pictures and tones in place of devices. The
//! other person takes part through the same media engine, without a window.
//!
//! ```text
//! cargo run -p vibe-desktop --features synthetic --example walkthrough -- [--dark]
//!     [--narrow] [--pictures <folder>]
//! ```
//!
//! Stops at the first thing that is not as it should be. `--pictures` saves what is drawn at
//! every step.

#![allow(clippy::print_stdout, clippy::print_stderr)] // A command-line tool.

#[path = "../../vibe-media/tests/common/mod.rs"]
mod common;

use anyhow::{Context as _, ensure};
use common::{Devices as Running, Eye, Others};
use gpui::{
    AsyncApp, Bounds, Entity, InputEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, WindowBounds, WindowHandle, WindowOptions, point, prelude::*, px,
    size,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use vibe_client::RoomClient;
use vibe_desktop::app::{Root, Start, prepare};
use vibe_desktop::assets::Assets;
use vibe_desktop::core::Core;
use vibe_desktop::devices::Devices;
use vibe_desktop::runtime::Runtime;
use vibe_desktop::theme::Theme;
use vibe_desktop::ui::places;
use vibe_media::{Engine, Presenter, ShareEnd};
use vibe_protocol::room::RoomState;
use vibe_testkit::TestServer;

/// Longer than anything here takes when it works.
const PATIENCE: Duration = Duration::from_secs(15);

/// For everything together. It takes about 40 seconds.
const LIMIT: Duration = Duration::from_secs(90);

struct Walk<'a> {
    window: WindowHandle<Root>,
    core: Core,
    pictures: Option<PathBuf>,
    step: usize,
    cx: &'a mut AsyncApp,
}

/// Takes part like somebody on another computer.
struct Friend {
    client: RoomClient,
    engine: Engine,
    running: Running,
    runtime: Runtime,
}

impl Friend {
    async fn run<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> anyhow::Result<T> {
        self.runtime.run(work).await.context("the friend failed")
    }

    async fn share(&self) -> anyhow::Result<Presenter> {
        let (engine, client) = (self.engine.clone(), self.client.clone());
        let running = self.running.clone();
        let presenter = self
            .run(async move {
                let share = common::share(&engine, &running, Some(440.0));
                Presenter::start(&engine, &client, share).await
            })
            .await?;
        Ok(presenter?)
    }

    async fn say(&self, text: &'static str) -> anyhow::Result<()> {
        let client = self.client.clone();
        Ok(self
            .run(async move { client.send_chat(text).await })
            .await??)
    }
}

impl Walk<'_> {
    async fn pause(&self, ms: u64) {
        let timer = self
            .cx
            .background_executor()
            .timer(Duration::from_millis(ms));
        timer.await;
    }

    async fn until(
        &mut self,
        what: &str,
        mut check: impl FnMut(&mut Self) -> bool,
    ) -> anyhow::Result<()> {
        let started = Instant::now();
        while !check(self) {
            ensure!(started.elapsed() < PATIENCE, "never happened: {what}");
            self.pause(40).await;
        }
        Ok(())
    }

    fn room(&self) -> Option<std::sync::Arc<RoomState>> {
        self.core.client.room()
    }

    /// Draws the window now, and returns whether a control is on it.
    fn has(&mut self, id: &str) -> bool {
        places::forget();
        let window = self.window;
        let _ = self.cx.update_window(window.into(), |_, window, cx| {
            window.draw(cx).clear(cx);
        });
        places::find(id).is_some()
    }

    async fn shows(&mut self, id: &'static str) -> anyhow::Result<()> {
        self.until(&format!("“{id}” appears"), |walk| walk.has(id))
            .await
    }

    async fn hides(&mut self, id: &'static str) -> anyhow::Result<()> {
        self.until(&format!("“{id}” goes away"), |walk| !walk.has(id))
            .await
    }

    fn send(&mut self, event: impl InputEvent) -> anyhow::Result<()> {
        let event = event.to_platform_input();
        self.cx.update_window(self.window.into(), |_, window, cx| {
            window.defer(cx, move |window, cx| {
                window.dispatch_event(event, cx);
            })
        })?;
        Ok(())
    }

    async fn click(&mut self, id: &'static str) -> anyhow::Result<()> {
        self.shows(id).await?;
        let position = places::find(id).context(id)?.center();
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        self.send(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers,
        })?;
        self.send(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        })?;
        self.send(MouseUpEvent {
            button,
            position,
            modifiers,
            click_count: 1,
        })?;
        self.pause(60).await;
        Ok(())
    }

    async fn press(&mut self, keys: &str) -> anyhow::Result<()> {
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                let key = Keystroke::parse_with_os(keys, cx.platform_info().os)
                    .map_err(|_| anyhow::anyhow!("no such key"))?;
                window.defer(cx, move |window, cx| {
                    window.dispatch_keystroke(key, cx);
                });
                anyhow::Ok(())
            })??;
        self.pause(12).await;
        Ok(())
    }

    async fn write(&mut self, text: &str) -> anyhow::Result<()> {
        for character in text.chars() {
            let key = match character {
                ' ' => "space".to_owned(),
                character => character.to_string(),
            };
            self.press(&key).await?;
        }
        Ok(())
    }

    /// Moves the mouse out of the way, so that no control is highlighted.
    fn rest(&mut self) -> anyhow::Result<()> {
        self.send(MouseMoveEvent {
            position: point(px(4.0), px(300.0)),
            pressed_button: None,
            modifiers: Modifiers::default(),
        })
    }

    async fn done(&mut self, name: &str) -> anyhow::Result<()> {
        // Until fades and the first pictures are over. A covered window draws nothing by itself.
        for _ in 0..3 {
            self.has("");
            self.pause(250).await;
        }
        self.step += 1;
        println!("{:2}. {name}", self.step);
        if let Some(folder) = &self.pictures {
            let file = folder.join(format!("{:02}-{}.png", self.step, name.replace(' ', "-")));
            self.cx
                .update_window(self.window.into(), |_, window, cx| {
                    window.draw(cx).clear(cx);
                    let picture = window.render_to_image()?;
                    picture.save(file)?;
                    anyhow::Ok(())
                })??;
        }
        Ok(())
    }
}

async fn walk(walk: &mut Walk<'_>, friend: &Friend) -> anyhow::Result<()> {
    // --- The first screen -------------------------------------------------------------------
    walk.done("first screen").await?;
    walk.press("enter").await?;
    ensure!(walk.room().is_none(), "a room without a name");
    walk.write("Arsal").await?;
    walk.press("tab").await?;
    // The next control is the button that starts a room, then comes the invitation.
    walk.press("tab").await?;
    walk.write("not a link").await?;
    walk.press("enter").await?;
    walk.done("not an invitation").await?;
    ensure!(walk.room().is_none(), "joined with a wrong link");
    walk.click("create-room").await?;
    walk.shows("invite-someone").await?;
    walk.rest()?;
    walk.done("alone in the room").await?;

    // --- Somebody comes ---------------------------------------------------------------------
    let room = walk.room().context("in a room")?.id.clone();
    let client = friend.client.clone();
    friend
        .run(async move { client.join(&room, "Sarah").await })
        .await??;
    walk.until("two people in the room", |walk| {
        walk.room().is_some_and(|room| room.participants.len() == 2)
    })
    .await?;
    walk.done("together").await?;

    // --- Sharing ----------------------------------------------------------------------------
    walk.click("share-screen").await?;
    walk.shows("share-window").await?;
    walk.rest()?;
    walk.done("what to share").await?;
    walk.click("share-window").await?;
    walk.shows("stop-sharing").await?;
    let (engine, client) = (friend.engine.clone(), friend.client.clone());
    let (viewer, eye, ear) = friend
        .run(async move {
            let watching = common::watch(&engine, &client).await;
            watching.1.sees_motion("Sarah sees the share").await;
            watching.2.hears(440.0, "Sarah hears the share").await;
            watching
        })
        .await?;
    walk.rest()?;
    // What the card says, once Sarah's computer has confirmed the connection.
    walk.pause(1_200).await;
    walk.done("sharing").await?;
    walk.click("toggle-shared-sound").await?;
    let listening = ear.clone();
    friend
        .run(async move { listening.stops_hearing(440.0, "the sound pauses").await })
        .await?;

    // --- Sarah's turn -----------------------------------------------------------------------
    walk.click("hand-over").await?;
    walk.hides("stop-sharing").await?;
    walk.until("Sarah is invited to share", |walk| {
        walk.room()
            .is_some_and(|room| room.screen.invited_presenter_id.is_some())
    })
    .await?;
    drop(viewer);
    ensure!(!eye.is_showing(), "Sarah still sees a picture");
    let film = friend.share().await?;
    walk.shows("toggle-film-sound").await?;
    walk.done("watching").await?;
    // Until the notice is gone, and three seconds without a hand on the mouse.
    walk.pause(9_800).await;
    walk.done("watching without controls").await?;

    // --- Chat -------------------------------------------------------------------------------
    walk.click("toggle-chat").await?;
    friend.say("this is my favourite part").await?;
    walk.write("mine too").await?;
    walk.press("enter").await?;
    walk.until("both messages arrived", |walk| {
        walk.core.client.chat().len() == 2
    })
    .await?;
    let texts: Vec<String> = friend.client.chat().into_iter().map(|m| m.text).collect();
    ensure!(
        texts.contains(&"mine too".to_owned()),
        "Sarah reads {texts:?}"
    );
    // The field keeps the keyboard while others write and the room changes.
    walk.write("half a sen").await?;
    friend.say("shall we call?").await?;
    walk.write("tence").await?;
    walk.done("chat").await?;
    walk.press("enter").await?;
    walk.until("the sentence arrived whole", |walk| {
        let chat = walk.core.client.chat();
        chat.last().is_some_and(|m| m.text == "half a sentence")
    })
    .await?;

    // --- The call ---------------------------------------------------------------------------
    walk.click("open-call").await?;
    walk.shows("join-call").await?;
    ensure!(
        !friend.running_camera(),
        "nothing of the friend's runs before the call"
    );
    walk.done("before the call").await?;
    walk.click("toggle-camera").await?;
    walk.pause(700).await;
    walk.done("before the call with camera").await?;
    walk.click("join-call").await?;
    walk.shows("leave-call").await?;
    let me = walk.core.client.participant_id().context("in the room")?;
    let (engine, client) = (friend.engine.clone(), friend.client.clone());
    let running = friend.running.clone();
    let (call, _others, face, voice) = friend
        .run(async move {
            let microphone = common::microphone(&engine, &running, 700.0);
            let camera = common::camera(&engine, &running);
            let (call, others): (_, Others) =
                common::join(&engine, &client, Some(microphone), Some(camera)).await;
            let (face, voice) = others.of_id(&me);
            face.sees_motion("Sarah sees Arsal").await;
            (call, others, face, voice)
        })
        .await?;
    ensure!(voice.loudness() < 1.0, "the voice is not distorted");
    walk.pause(1_000).await;
    walk.done("film and call").await?;
    walk.press("secondary-e").await?;
    {
        let face: Eye = face.clone();
        walk.until("the camera goes off for Sarah", |_| !face.is_showing())
            .await?;
    }
    walk.done("camera off").await?;
    walk.click("toggle-camera").await?;
    walk.until("the camera is back for Sarah", |_| face.is_showing())
        .await?;

    // --- An interruption --------------------------------------------------------------------
    walk.core.client.interrupt();
    walk.done("interrupted").await?;
    walk.until("back in the room", |walk| {
        walk.core.client.status() == vibe_client::ConnectionStatus::Connected
    })
    .await?;

    // --- The film ends, the talk goes on ------------------------------------------------------
    film.stop(ShareEnd::Stopped);
    walk.hides("toggle-film-sound").await?;
    walk.done("only the call").await?;

    // --- Leaving ----------------------------------------------------------------------------
    walk.click("leave-room").await?;
    walk.shows("confirm-leave").await?;
    walk.done("leave the room").await?;
    walk.press("escape").await?;
    walk.hides("confirm-leave").await?;
    ensure!(walk.room().is_some(), "Escape must not leave");
    walk.click("leave-room").await?;
    walk.click("confirm-leave").await?;
    walk.shows("create-room").await?;
    ensure!(walk.room().is_none(), "the session is forgotten");
    ensure!(
        walk.core.client.participant_id().is_none(),
        "no identity left"
    );
    let client = friend.client.clone();
    walk.until("Sarah is alone", |_| {
        client
            .room()
            .is_some_and(|room| room.participants.len() == 1)
    })
    .await?;
    walk.done("first screen again").await?;
    friend.run(async move { call.leave().await }).await?;
    let client = friend.client.clone();
    friend.run(async move { client.leave().await }).await?;
    ensure!(
        friend.running.running() == 0,
        "Sarah’s devices are released"
    );

    // --- Quitting in the middle of it ---------------------------------------------------------
    walk.click("create-room").await?;
    walk.shows("invite-someone").await?;
    let room = walk.room().context("in a room")?.id.clone();
    let client = friend.client.clone();
    friend
        .run(async move { client.join(&room, "Sarah").await })
        .await??;
    walk.click("share-screen").await?;
    walk.click("share-window").await?;
    walk.shows("stop-sharing").await?;
    walk.press("secondary-q").await?;
    walk.shows("confirm-leave").await?;
    walk.done("quit while sharing").await?;
    // The app ends by itself now. When it does, the room must know.
    let client = friend.client.clone();
    walk.cx.update(|cx| {
        cx.on_app_quit(move |_| {
            let told = client
                .room()
                .is_some_and(|room| room.participants.len() == 1 && room.screen.live().is_none());
            if told {
                println!("walkthrough passed");
            } else {
                eprintln!("walkthrough failed: the app ended without telling the room");
                std::process::exit(1);
            }
            std::future::ready(())
        })
        .detach();
    });
    walk.click("confirm-leave").await?;
    walk.pause(8_000).await;
    anyhow::bail!("the app did not quit")
}

impl Friend {
    fn running_camera(&self) -> bool {
        // Only the film runs until then.
        self.running.running() > 1
    }
}

fn main() {
    let (mut dark, mut narrow, mut pictures) = (false, false, None);
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--dark" => dark = true,
            "--narrow" => narrow = true,
            "--pictures" => pictures = arguments.next().map(PathBuf::from),
            other => {
                eprintln!("unknown option {other}");
                std::process::exit(2);
            }
        }
    }
    let _ = tracing_subscriber::fmt()
        .with_env_filter("warn,libwebrtc=off,webrtc=off,vibe_desktop=debug")
        .with_writer(std::io::stderr)
        .try_init();
    // On a thread of its own: it also ends a window that does not answer any more.
    std::thread::spawn(|| {
        std::thread::sleep(LIMIT);
        eprintln!("walkthrough failed: not finished after {LIMIT:?}");
        std::process::exit(1);
    });
    let server = TestServer::start();
    let tokio = tokio::runtime::Runtime::new().expect("threads");
    let runtime = Runtime::new(tokio.handle().clone());
    gpui_platform::application()
        .with_assets(Assets)
        .run(move |cx| {
            prepare(cx);
            let start = Start {
                theme: Some(if dark { Theme::dark() } else { Theme::light() }),
                ..Default::default()
            };
            let devices = Devices::Synthetic { seed: 3 };
            let core = match Core::new(server.config(), runtime.clone(), devices) {
                Ok(core) => core,
                Err(error) => {
                    eprintln!("{error:#}");
                    std::process::exit(1);
                }
            };
            let friend = {
                let _tokio = runtime.enter();
                Friend {
                    client: server.client(),
                    engine: common::engine(),
                    running: Running::default(),
                    runtime: runtime.clone(),
                }
            };
            let content = if narrow {
                size(px(720.0), px(560.0))
            } else {
                size(px(1180.0), px(760.0))
            };
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, content, cx))),
                // Somebody may be working on this computer.
                focus: false,
                inactive_frame_interval: None,
                ..Default::default()
            };
            let root_core = core.clone();
            let opening = cx.open_window(options, move |window, cx| {
                cx.new(|cx| Root::new(Ok(root_core), start, window, cx)) as Entity<Root>
            });
            cx.spawn(async move |cx| {
                let result = async {
                    let window = opening.await?;
                    let mut steps = Walk {
                        window,
                        core,
                        pictures,
                        step: 0,
                        cx,
                    };
                    walk(&mut steps, &friend).await
                }
                .await;
                // The server ends with the program.
                drop(server);
                if let Err(error) = result {
                    eprintln!("walkthrough failed: {error:#}");
                    std::process::exit(1);
                }
            })
            .detach();
        });
}
