//! An evening with Vibe: the real window and the real server, used by mouse and keyboard
//! events, with test pictures and tones in place of devices. Friends take part through the same
//! media engine, without a window.
//!
//! ```text
//! cargo run -p vibe-desktop --features synthetic --example walkthrough -- [--dark]
//!     [--narrow] [--pictures <folder>] [--only <chapter>] [--fullscreen] [--call-server]
//! ```
//!
//! Every chapter starts and ends on the first screen. Stops at the first thing that is not as it
//! should be. `--pictures` saves what is drawn at every step. `--fullscreen` also takes over the
//! whole screen for a few seconds. With `--call-server`, calls of three or more go over a LiveKit
//! server, which has to be installed; without it, everybody connects to everybody.

#![allow(clippy::print_stdout, clippy::print_stderr)] // A command-line tool.

mod background;
mod bandwidth;
mod browser;
mod browser_tab;
#[path = "../../../vibe-media/tests/common/mod.rs"]
mod common;
mod connection;
mod devices;
mod enhancement;
mod evening;
mod film;
mod group;
mod invitations;
mod layouts;
mod modes;
mod netflix;
mod people;
mod photos;
mod popouts;
mod presenting;
mod quitting;
#[path = "../../../vibe-update/tests/common/mod.rs"]
mod releases;
mod settings;
mod updates;
mod walk;

use gpui::{AppContext as _, Bounds, Entity, WindowBounds, WindowOptions, px, size};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use updates::Releases;
use vibe_desktop::app::{Root, Start, prepare};
use vibe_desktop::assets::Assets;
use vibe_desktop::clipboard;
use vibe_desktop::core::Core;
use vibe_desktop::devices::Devices;
use vibe_desktop::devices::synthetic::pretend_to_be_seen;
use vibe_desktop::links;
use vibe_desktop::preferences::{Appearance, Preferences, Store, choose};
use vibe_desktop::runtime::Runtime;
use vibe_testkit::{CallServer, TestServer};
use walk::Walk;

/// In the order they run. The app is gone after the last one.
const CHAPTERS: [&str; 20] = [
    "evening",
    "film",
    "devices",
    "background",
    "bandwidth",
    "browser-tab",
    "connection",
    "enhancement",
    "group",
    "invitations",
    "layouts",
    "modes",
    "netflix",
    "people",
    "photos",
    "popouts",
    "presenting",
    "settings",
    "updates",
    "quitting",
];

/// For one chapter. The longest takes about 40 seconds.
const LIMIT: Duration = Duration::from_secs(90);

static CHAPTER_BEGAN: Mutex<Option<Instant>> = Mutex::new(None);

pub fn say(text: &str) {
    println!("{text}");
}

struct Options {
    dark: bool,
    narrow: bool,
    pictures: Option<PathBuf>,
    only: Option<&'static str>,
    fullscreen: bool,
    call_server: bool,
}

fn options() -> Result<Options, String> {
    let mut options = Options {
        dark: false,
        narrow: false,
        pictures: None,
        only: None,
        fullscreen: false,
        call_server: false,
    };
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--dark" => options.dark = true,
            "--narrow" => options.narrow = true,
            "--fullscreen" => options.fullscreen = true,
            "--call-server" => options.call_server = true,
            "--pictures" => options.pictures = arguments.next().map(PathBuf::from),
            "--only" => {
                let name = arguments.next().unwrap_or_default();
                let chapter = CHAPTERS.into_iter().find(|chapter| *chapter == name);
                options.only =
                    Some(chapter.ok_or(format!("the chapters are {}", CHAPTERS.join(", ")))?);
            }
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(options)
}

async fn run(walk: &mut Walk<'_>, only: Option<&'static str>) -> anyhow::Result<()> {
    for chapter in CHAPTERS {
        if only.is_some_and(|only| only != chapter) {
            continue;
        }
        if let Ok(mut began) = CHAPTER_BEGAN.lock() {
            *began = Some(Instant::now());
        }
        say(&format!("-- {chapter}"));
        (walk.chapter, walk.step) = (chapter, 0);
        // Whatever else is on the screen, or whether the screen is locked.
        pretend_to_be_seen(Some(true));
        // What one chapter turned on is not on in the next one.
        walk.cx.update(|cx| {
            choose(cx, |now| {
                *now = Preferences {
                    display_name: now.display_name.clone(),
                    appearance: now.appearance,
                    ..Default::default()
                };
            });
        });
        match chapter {
            "evening" => evening::run(walk).await?,
            "film" => film::run(walk).await?,
            "devices" => devices::run(walk).await?,
            "background" => background::run(walk).await?,
            "bandwidth" => bandwidth::run(walk).await?,
            "browser-tab" => browser_tab::run(walk).await?,
            "connection" => connection::run(walk).await?,
            "enhancement" => enhancement::run(walk).await?,
            "group" => group::run(walk).await?,
            "invitations" => invitations::run(walk).await?,
            "layouts" => layouts::run(walk).await?,
            "modes" => modes::run(walk).await?,
            "netflix" => netflix::run(walk).await?,
            "people" => people::run(walk).await?,
            "photos" => photos::run(walk).await?,
            "popouts" => popouts::run(walk).await?,
            "presenting" => presenting::run(walk).await?,
            "settings" => settings::run(walk).await?,
            "updates" => updates::run(walk).await?,
            // Ends the program itself, when the app has ended as it should.
            "quitting" => quitting::run(walk).await?,
            other => anyhow::bail!("no chapter {other}"),
        }
    }
    say("walkthrough passed");
    Ok(())
}

fn main() {
    let options = match options() {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    let _ = tracing_subscriber::fmt()
        .with_env_filter("warn,libwebrtc=off,webrtc=off,livekit=off,vibe_desktop=debug")
        .with_writer(std::io::stderr)
        .try_init();
    // On a thread of its own: it also ends a window that does not answer any more.
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let began = CHAPTER_BEGAN.lock().ok().and_then(|began| *began);
            if began.is_some_and(|began| began.elapsed() > LIMIT) {
                eprintln!("walkthrough failed: a chapter was not finished after {LIMIT:?}");
                std::process::exit(1);
            }
        }
    });
    let call_server = options.call_server.then(CallServer::start).flatten();
    if options.call_server && call_server.is_none() {
        std::process::exit(2);
    }
    let server = match &call_server {
        Some(calls) => TestServer::with_env(&calls.env()),
        None => TestServer::start(),
    };
    let tokio = tokio::runtime::Runtime::new().expect("threads");
    let runtime = Runtime::new(tokio.handle().clone());
    gpui_platform::application()
        .with_assets(Assets)
        .run(move |cx| {
            // Nobody's own choices are read here, and none are left behind.
            let choices = Store::forgetful(Preferences {
                appearance: if options.dark {
                    Appearance::Dark
                } else {
                    Appearance::Light
                },
                ..Default::default()
            });
            prepare(choices, cx);
            clipboard::pretend::hold("", true);
            links::pretend::hold();
            let releases = Releases::start();
            releases.look_for_updates(runtime.clone(), cx);
            let start = Start::default();
            let devices = Devices::Synthetic { seed: walk::SEED };
            let core = match Core::new(server.config(), runtime.clone(), devices) {
                Ok(core) => core,
                Err(error) => {
                    eprintln!("{error:#}");
                    std::process::exit(1);
                }
            };
            let content = if options.narrow {
                size(px(720.0), px(560.0))
            } else {
                size(px(1180.0), px(760.0))
            };
            let window = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, content, cx))),
                // Somebody may be working on this computer.
                focus: false,
                inactive_frame_interval: None,
                ..Default::default()
            };
            let root_core = core.clone();
            let opening = cx.open_window(window, move |window, cx| {
                cx.new(|cx| Root::new(Ok(root_core), start, window, cx)) as Entity<Root>
            });
            cx.spawn(async move |cx| {
                let result = async {
                    let window = opening.await?;
                    let mut walk = Walk {
                        window,
                        here: window.into(),
                        core,
                        server: server.config(),
                        call_server,
                        releases,
                        pictures: options.pictures,
                        chapter: "",
                        step: 0,
                        named: false,
                        fullscreen: options.fullscreen,
                        cx,
                    };
                    run(&mut walk, options.only).await
                }
                .await;
                // The server ends with the program.
                drop(server);
                match result {
                    Ok(()) => std::process::exit(0),
                    Err(error) => {
                        eprintln!("walkthrough failed: {error:#}");
                        std::process::exit(1);
                    }
                }
            })
            .detach();
        });
}
