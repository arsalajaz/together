//! Hands and eyes for the chapters: the person in front of the window, and friends elsewhere.

use crate::common::{self, Devices as Running, Others};
use crate::updates::Releases;
use anyhow::{Context as _, ensure};
use gpui::{
    AnyWindowHandle, AsyncApp, Bounds, InputEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ScrollDelta, ScrollEvent, Size,
    WindowHandle, point, prelude::*, px,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vibe_client::{RoomClient, ServerConfig};
use vibe_desktop::app::Root;
use vibe_desktop::core::Core;
use vibe_desktop::runtime::Runtime;
use vibe_desktop::ui::places;
use vibe_media::{Call, Engine, Presenter};
use vibe_protocol::room::{RoomState, ViewingMode};
use vibe_testkit::CallServer;

/// Longer than anything here takes when it works.
const PATIENCE: Duration = Duration::from_secs(15);

/// Tells the test pictures of the person in front of the window apart.
pub const SEED: u32 = 3;

pub struct Walk<'a> {
    pub window: WindowHandle<Root>,
    /// The window that is looked at and used: this one, or a small one.
    pub here: AnyWindowHandle,
    pub core: Core,
    pub server: ServerConfig,
    /// What larger calls go over, if there is one.
    pub call_server: Option<CallServer>,
    /// Where the app looks for newer versions of itself.
    pub releases: Releases,
    pub pictures: Option<PathBuf>,
    pub chapter: &'static str,
    pub step: usize,
    /// The first screen knows the person's name from an earlier room.
    pub named: bool,
    /// May take over the whole screen.
    pub fullscreen: bool,
    pub cx: &'a mut AsyncApp,
}

/// Takes part like somebody on another computer.
pub struct Friend {
    pub client: RoomClient,
    pub engine: Engine,
    pub running: Running,
    runtime: Runtime,
}

/// A friend in the call, and what they see and hear of the others.
pub struct Talking {
    pub call: Call,
    pub others: Others,
}

impl Friend {
    pub async fn run<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> anyhow::Result<T> {
        self.runtime.run(work).await.context("the friend failed")
    }

    pub async fn share(&self) -> anyhow::Result<Presenter> {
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

    pub async fn say(&self, text: &'static str) -> anyhow::Result<()> {
        let client = self.client.clone();
        Ok(self
            .run(async move { client.send_chat(text).await })
            .await??)
    }

    /// Asks the server for something, as the web app does.
    pub async fn ask(&self, event: &'static str, payload: serde_json::Value) -> anyhow::Result<()> {
        ask(&self.runtime, &self.client, event, payload).await
    }

    pub async fn switch_to(&self, mode: ViewingMode) -> anyhow::Result<()> {
        self.ask("room:mode:change", serde_json::json!({ "mode": mode }))
            .await
    }

    /// Joins the call with a camera and a voice at `frequency`.
    pub async fn talk(&self, frequency: f32) -> anyhow::Result<Talking> {
        let (engine, client) = (self.engine.clone(), self.client.clone());
        let running = self.running.clone();
        self.run(async move {
            let microphone = common::microphone(&engine, &running, frequency);
            let camera = common::camera(&engine, &running);
            let (call, others) =
                common::join(&engine, &client, Some(microphone), Some(camera)).await;
            Talking { call, others }
        })
        .await
    }

    pub async fn leave(&self) -> anyhow::Result<()> {
        let client = self.client.clone();
        self.run(async move { client.leave().await }).await
    }
}

async fn ask(
    runtime: &Runtime,
    client: &RoomClient,
    event: &'static str,
    payload: serde_json::Value,
) -> anyhow::Result<()> {
    let client = client.clone();
    let asking = runtime.run(async move {
        client
            .request::<serde::de::IgnoredAny>(event, payload)
            .await
    });
    asking.await.context("the request failed")??;
    Ok(())
}

impl Walk<'_> {
    pub fn friend(&self) -> Friend {
        let _tokio = self.core.runtime.enter();
        Friend {
            client: RoomClient::new(self.server.clone()),
            engine: common::engine(),
            running: Running::default(),
            runtime: self.core.runtime.clone(),
        }
    }

    /// From the first screen into a room of one's own.
    pub async fn start_a_room(&mut self) -> anyhow::Result<()> {
        self.shows("create-room").await?;
        if !self.named {
            self.click("name").await?;
            self.write("Arsal").await?;
            self.named = true;
        }
        self.click("create-room").await?;
        self.shows("invite-someone").await?;
        self.rest()
    }

    pub async fn is_joined_by(
        &mut self,
        friend: &Friend,
        name: &'static str,
    ) -> anyhow::Result<()> {
        let before = self.room().context("in a room")?;
        let (room, count) = (before.id.clone(), before.participants.len());
        let client = friend.client.clone();
        friend
            .run(async move { client.join(&room, name).await })
            .await??;
        self.until(&format!("{name} is in the room"), |walk| {
            walk.room()
                .is_some_and(|room| room.participants.len() == count + 1)
        })
        .await
    }

    /// Back to the first screen, through the question if there is one.
    pub async fn leave_the_room(&mut self) -> anyhow::Result<()> {
        self.click("leave-room").await?;
        self.pause(100).await;
        if self.has("confirm-leave") {
            self.click("confirm-leave").await?;
        }
        self.shows("create-room").await
    }

    /// Asks the server for something that has no control on this screen.
    pub async fn ask(&self, event: &'static str, payload: serde_json::Value) -> anyhow::Result<()> {
        ask(&self.core.runtime, &self.core.client, event, payload).await
    }

    pub async fn pause(&self, ms: u64) {
        let timer = self
            .cx
            .background_executor()
            .timer(Duration::from_millis(ms));
        timer.await;
    }

    pub async fn until(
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

    /// Waits for a small window with this on it, and looks at it from now on.
    pub async fn look_for(&mut self, id: &str) -> anyhow::Result<AnyWindowHandle> {
        let room: AnyWindowHandle = self.window.into();
        let mut found = None;
        self.until(&format!("a window with “{id}”"), |walk| {
            let windows = walk.cx.update(|cx| cx.windows());
            found = windows.into_iter().find(|window| {
                walk.here = *window;
                *window != room && walk.has(id)
            });
            found.is_some()
        })
        .await?;
        found.context("just seen")
    }

    pub fn back_to_the_room(&mut self) {
        self.here = self.window.into();
    }

    /// Waits until a small window is closed, and looks at the room again.
    pub async fn is_closed(&mut self, window: AnyWindowHandle) -> anyhow::Result<()> {
        self.back_to_the_room();
        self.until("the small window is gone", |walk| {
            !walk.cx.update(|cx| cx.windows()).contains(&window)
        })
        .await
    }

    pub fn room(&self) -> Option<Arc<RoomState>> {
        self.core.client.room()
    }

    /// What the window is called while it shows a room.
    pub fn title(&mut self) -> String {
        let window = self.window;
        let title = window.update(self.cx, |root, _, cx| Some(root.room()?.read(cx).title()));
        title.ok().flatten().unwrap_or_default()
    }

    /// Draws the window now, and returns whether a control is on it.
    pub fn has(&mut self, id: &str) -> bool {
        self.place(id).is_some()
    }

    /// Draws the window now, and returns what an element says.
    pub fn text(&mut self, id: &str) -> Option<String> {
        self.place(id)?;
        places::text(id)
    }

    /// Waits until an element says this among other things.
    pub async fn says(&mut self, id: &str, words: &str) -> anyhow::Result<()> {
        let mut last = None;
        let what = format!("“{id}” says “{words}”");
        let waited = self.until(&what, |walk| {
            last = walk.text(id);
            last.as_ref().is_some_and(|text| text.contains(words))
        });
        let waited = waited.await;
        waited.with_context(|| format!("it says {last:?}"))
    }

    /// Draws the window now, and returns where a control is.
    pub fn place(&mut self, id: &str) -> Option<Bounds<Pixels>> {
        places::look_at(self.here.window_id());
        let _ = self.cx.update_window(self.here, |_, window, cx| {
            window.draw(cx).clear(cx);
        });
        places::find(id)
    }

    /// Both are there, wholly on the window, and neither covers the other.
    pub fn are_apart(&mut self, one: &str, other: &str) -> anyhow::Result<()> {
        let a = self.place(one).with_context(|| format!("no “{one}”"))?;
        let b = self.place(other).with_context(|| format!("no “{other}”"))?;
        ensure!(!a.intersects(&b), "“{one}” covers “{other}”: {a:?}, {b:?}");
        let size = self
            .cx
            .update_window(self.here, |_, window, _| window.viewport_size())?;
        // Something may end exactly at the edge.
        let window = Bounds::new(point(px(0.0), px(0.0)), size).dilate(px(0.5));
        for (id, place) in [(one, a), (other, b)] {
            ensure!(
                window.contains(&place.origin) && window.contains(&place.bottom_right()),
                "“{id}” is not wholly on the window: {place:?}"
            );
        }
        Ok(())
    }

    pub async fn shows(&mut self, id: &str) -> anyhow::Result<()> {
        self.until(&format!("“{id}” appears"), |walk| walk.has(id))
            .await
    }

    pub async fn hides(&mut self, id: &str) -> anyhow::Result<()> {
        self.until(&format!("“{id}” goes away"), |walk| !walk.has(id))
            .await
    }

    /// For something that must not appear, not even a little later.
    pub async fn stays_without(&mut self, id: &str) -> anyhow::Result<()> {
        for _ in 0..8 {
            ensure!(!self.has(id), "“{id}” must not be there");
            self.pause(50).await;
        }
        Ok(())
    }

    fn send(&mut self, event: impl InputEvent) -> anyhow::Result<()> {
        let event = event.to_platform_input();
        self.cx.update_window(self.here, |_, window, cx| {
            window.defer(cx, move |window, cx| {
                window.dispatch_event(event, cx);
            })
        })?;
        Ok(())
    }

    /// Turns the wheel in the middle of the window until the control is in sight.
    async fn scroll_to(&mut self, id: &str) -> anyhow::Result<()> {
        for step in 0..60 {
            if places::is_seen(id) {
                return Ok(());
            }
            let size = self
                .cx
                .update_window(self.here, |_, window, _| window.viewport_size())?;
            // First all the way down, then up again.
            let lines = if step < 30 { -3.0 } else { 3.0 };
            self.send(ScrollEvent {
                position: point(size.width / 2.0, size.height / 2.0),
                delta: ScrollDelta::Lines(point(0.0, lines)),
                ..Default::default()
            })?;
            self.pause(20).await;
            ensure!(self.has(id), "“{id}” went away while scrolling");
        }
        anyhow::bail!("“{id}” cannot be scrolled into sight")
    }

    pub async fn click(&mut self, id: &str) -> anyhow::Result<()> {
        self.click_times(id, 1).await
    }

    pub async fn double_click(&mut self, id: &str) -> anyhow::Result<()> {
        self.click_times(id, 2).await
    }

    async fn click_times(&mut self, id: &str, clicks: usize) -> anyhow::Result<()> {
        self.shows(id).await?;
        self.scroll_to(id).await?;
        let position = places::find(id).context("just seen")?.center();
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        self.send(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers,
        })?;
        for click_count in 1..=clicks {
            self.send(MouseDownEvent {
                button,
                position,
                modifiers,
                click_count,
                first_mouse: false,
            })?;
            self.send(MouseUpEvent {
                button,
                position,
                modifiers,
                click_count,
            })?;
        }
        self.pause(60).await;
        Ok(())
    }

    /// Holds a control in its middle, moves it by `way`, and lets it go.
    pub async fn drag(&mut self, id: &str, (x, y): (f32, f32)) -> anyhow::Result<()> {
        self.shows(id).await?;
        let from = places::find(id).context("just seen")?.center();
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        self.send(MouseDownEvent {
            button,
            position: from,
            modifiers,
            click_count: 1,
            first_mouse: false,
        })?;
        let to = |part: f32| point(from.x + px(x * part), from.y + px(y * part));
        for step in 1_u8..=5 {
            self.has(id);
            self.send(MouseMoveEvent {
                position: to(f32::from(step) / 5.0),
                pressed_button: Some(button),
                modifiers,
            })?;
        }
        self.send(MouseUpEvent {
            button,
            position: to(1.0),
            modifiers,
            click_count: 1,
        })?;
        self.pause(60).await;
        Ok(())
    }

    pub fn size(&mut self) -> anyhow::Result<Size<Pixels>> {
        self.cx
            .update_window(self.here, |_, window, _| window.viewport_size())
    }

    pub async fn resize(&mut self, to: Size<Pixels>) -> anyhow::Result<()> {
        self.cx
            .update_window(self.here, |_, window, _| window.resize(to))?;
        self.until("the window has its new size", |walk| {
            walk.size()
                .is_ok_and(|now| (now.width - to.width).abs() < px(2.0))
        })
        .await
    }

    pub fn come_to_the_front(&mut self) -> anyhow::Result<()> {
        self.cx.update_window(self.here, |_, window, cx| {
            cx.activate(true);
            window.activate_window();
        })
    }

    pub fn is_fullscreen(&mut self) -> bool {
        let window = self
            .cx
            .update_window(self.here, |_, window, _| window.is_fullscreen());
        window.unwrap_or(false)
    }

    /// What an element says, if that is a number.
    pub fn number(&mut self, id: &str) -> f64 {
        let text = self.text(id).unwrap_or_default();
        text.parse().unwrap_or(f64::NAN)
    }

    pub async fn press(&mut self, keys: &str) -> anyhow::Result<()> {
        self.cx.update_window(self.here, |_, window, cx| {
            let key = Keystroke::parse_with_os(keys, cx.platform_info().os)
                .map_err(|_| anyhow::anyhow!("no such key"))?;
            let up = KeyUpEvent {
                keystroke: key.clone(),
            };
            window.defer(cx, move |window, cx| {
                window.dispatch_keystroke(key, cx);
            });
            // A button is only pressed once the key is let go.
            window.defer(cx, move |window, cx| {
                window.dispatch_event(up.to_platform_input(), cx);
            });
            anyhow::Ok(())
        })??;
        self.pause(12).await;
        Ok(())
    }

    pub async fn write(&mut self, text: &str) -> anyhow::Result<()> {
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
    pub fn rest(&mut self) -> anyhow::Result<()> {
        self.send(MouseMoveEvent {
            position: point(px(4.0), px(300.0)),
            pressed_button: None,
            modifiers: Modifiers::default(),
        })
    }

    pub async fn done(&mut self, name: &str) -> anyhow::Result<()> {
        // Until fades and the first pictures are over. A covered window draws nothing by itself.
        for _ in 0..3 {
            self.has("");
            self.pause(250).await;
        }
        self.step += 1;
        crate::say(&format!("{:2}. {name}", self.step));
        if let Some(folder) = &self.pictures {
            let name = name.replace(' ', "-");
            let file = folder.join(format!("{}-{:02}-{name}.png", self.chapter, self.step));
            self.cx.update_window(self.here, |_, window, cx| {
                window.draw(cx).clear(cx);
                let picture = window.render_to_image()?;
                picture.save(file)?;
                anyhow::Ok(())
            })??;
        }
        Ok(())
    }
}
