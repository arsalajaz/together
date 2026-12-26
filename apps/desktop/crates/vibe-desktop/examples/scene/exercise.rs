//! Uses the window the way a person would, while the video plays, and checks what happened.
//! The events go through AppKit and GPUI's own handlers, not through test doubles.

use crate::Scene;
use gpui::{AsyncApp, WindowHandle};

#[cfg(not(target_os = "macos"))]
pub async fn run(_: WindowHandle<Scene>, _: &mut AsyncApp) -> bool {
    eprintln!("--exercise works on macOS only: use the window by hand here");
    false
}

#[cfg(target_os = "macos")]
pub async fn run(window: WindowHandle<Scene>, cx: &mut AsyncApp) -> bool {
    match mac::run(window, cx).await {
        Ok(()) => true,
        Err(error) => {
            eprintln!("exercise failed: {error:#}");
            false
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use anyhow::{Context as _, ensure};
    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSWindow};
    use objc2_foundation::{NSPoint, NSProcessInfo, NSRect, NSSize, NSString};
    use std::time::Duration;

    fn native() -> anyhow::Result<Retained<NSWindow>> {
        let mtm = MainThreadMarker::new().context("not on the main thread")?;
        let windows = NSApplication::sharedApplication(mtm).windows();
        windows
            .iter()
            .find(|window| window.isVisible())
            .context("no window")
    }

    fn now() -> f64 {
        NSProcessInfo::processInfo().systemUptime()
    }

    async fn pause(ms: u64, cx: &AsyncApp) {
        cx.background_executor()
            .timer(Duration::from_millis(ms))
            .await;
    }

    async fn click(
        name: &'static str,
        window: WindowHandle<Scene>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let (x, y) = window
            .update(cx, |scene, _, _| {
                let places = scene.places.borrow();
                places.get(name).map(|bounds| {
                    let center = bounds.center();
                    (
                        f64::from(f32::from(center.x)),
                        f64::from(f32::from(center.y)),
                    )
                })
            })?
            .context(name)?;
        let native = native()?;
        let content = native.contentView().context("no content")?.frame();
        // AppKit counts from the bottom.
        let at = NSPoint::new(x, content.size.height - y);
        for (kind, clicks) in [
            (NSEventType::MouseMoved, 0),
            (NSEventType::LeftMouseDown, 1),
            (NSEventType::LeftMouseUp, 1),
        ] {
            let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind, at, NSEventModifierFlags::empty(), now(), native.windowNumber(), None, 0, clicks, 1.0,
            ).context("no event")?;
            // The app must not be borrowed while AppKit calls back into it.
            native.sendEvent(&event);
        }
        pause(80, cx).await;
        Ok(())
    }

    async fn key(text: &str, code: u16, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let native = native()?;
        let characters = NSString::from_str(text);
        for kind in [NSEventType::KeyDown, NSEventType::KeyUp] {
            let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                kind, NSPoint::new(0.0, 0.0), NSEventModifierFlags::empty(), now(), native.windowNumber(), None, &characters, &characters, false, code,
            ).context("no event")?;
            native.sendEvent(&event);
        }
        pause(15, cx).await;
        Ok(())
    }

    /// Clicks into the chat field, types and sends. The text must arrive complete.
    async fn chat(
        text: &'static str,
        window: WindowHandle<Scene>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        click("Chat field", window, cx).await?;
        for character in text.chars() {
            let code = match character {
                'a' => 0,
                'd' => 2,
                'f' => 3,
                'h' => 4,
                'g' => 5,
                'e' => 14,
                'l' => 37,
                'o' => 31,
                'r' => 15,
                's' => 1,
                ' ' => 49,
                _ => anyhow::bail!("no key for {character}"),
            };
            key(&character.to_string(), code, cx).await?;
        }
        key("\r", 36, cx).await?;
        pause(100, cx).await;
        window.update(cx, |scene, _, cx| {
            let last = scene.messages.last().map(|text| text.to_string());
            ensure!(
                last.as_deref() == Some(text),
                "typed {text:?}, sent {last:?}, field {:?}",
                scene.input.read(cx).text()
            );
            Ok(())
        })?
    }

    async fn press(
        name: &'static str,
        window: WindowHandle<Scene>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let count = |cx: &mut AsyncApp| {
            window.update(cx, |scene, _, _| {
                scene.clicks.get(name).copied().unwrap_or(0)
            })
        };
        let before = count(cx)?;
        click(name, window, cx).await?;
        let after = count(cx)?;
        ensure!(after == before + 1, "{name}: {before} → {after} clicks");
        Ok(())
    }

    /// How many new pictures the stage showed during a pause.
    async fn playing(
        what: &str,
        window: WindowHandle<Scene>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let count =
            |cx: &mut AsyncApp| window.update(cx, |scene, _, cx| scene.stage.read(cx).count());
        let before = count(cx)?;
        pause(1_000, cx).await;
        let shown = count(cx)? - before;
        println!("{what}: {shown} pictures in a second");
        ensure!(shown > 30, "the video stopped: {shown} pictures");
        Ok(())
    }

    fn resize(width: f64, height: f64) -> anyhow::Result<()> {
        let native = native()?;
        let origin = native.frame().origin;
        native.setFrame_display(NSRect::new(origin, NSSize::new(width, height)), true);
        Ok(())
    }

    fn picture(name: &str, window: WindowHandle<Scene>, cx: &mut AsyncApp) -> anyhow::Result<()> {
        window.update(cx, |scene, window, _| scene.save_picture(name, window))?
    }

    pub async fn run(window: WindowHandle<Scene>, cx: &mut AsyncApp) -> anyhow::Result<()> {
        playing("windowed", window, cx).await?;
        for name in ["Microphone", "Camera", "Share"] {
            press(name, window, cx).await?;
        }
        chat("hello", window, cx).await?;
        println!("dock and chat work over the video");
        picture("window", window, cx)?;

        // A drag of the window's corner, with a click now and then.
        for step in 0..=60 {
            let wave = (f64::from(step) / 60.0 * std::f64::consts::TAU).sin();
            resize(1_150.0 + wave * 300.0, 760.0 + wave * 160.0)?;
            pause(16, cx).await;
            if step % 20 == 10 {
                press("Microphone", window, cx).await?;
            }
        }
        playing("after resizing", window, cx).await?;
        chat("large glass door", window, cx).await?;

        for expected in [true, false] {
            press("Fullscreen", window, cx).await?;
            pause(2_000, cx).await;
            let fullscreen = window.update(cx, |_, window, _| window.is_fullscreen())?;
            ensure!(fullscreen == expected, "fullscreen is {fullscreen}");
            playing(
                if expected {
                    "fullscreen"
                } else {
                    "back in a window"
                },
                window,
                cx,
            )
            .await?;
            press("Camera", window, cx).await?;
            chat("a fresh hello", window, cx).await?;
            picture(if expected { "fullscreen" } else { "after" }, window, cx)?;
        }
        println!("controls work in fullscreen and after it");

        // As with the red button: AppKit asks, the window goes, and the program ends by itself.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(3));
            eprintln!("exercise failed: still running after the window was closed");
            std::process::exit(1);
        });
        println!("exercise passed, closing during playback");
        native()?.performClose(None);
        Ok(())
    }
}
