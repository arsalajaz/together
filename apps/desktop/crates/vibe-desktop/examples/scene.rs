//! The rendering test bench: a moving 1080p60 picture, two camera tiles, a floating dock and a
//! chat field, in a real window.
//!
//! ```text
//! cargo run --release --example scene -- [--seconds 30] [--copied] [--fullscreen]
//!     [--exercise] [--pictures <folder>]
//! ```
//!
//! `--copied` uses the path through memory that Windows needs, on any platform. `--exercise`
//! (macOS) sends real mouse and keyboard events to the window while the video plays, resizes
//! it, goes fullscreen and back, and closes it. `--pictures` saves what GPUI draws at a few
//! moments. Results are printed as JSON.

#![allow(clippy::print_stdout, clippy::print_stderr)] // A command-line tool.

#[path = "scene/exercise.rs"]
mod exercise;
#[path = "scene/usage.rs"]
mod usage;

use gpui::{
    App, Bounds, Context, Entity, Focusable, Pixels, Render, SharedString, TitlebarOptions, Window,
    WindowBounds, WindowOptions, canvas, div, prelude::*, px, rgb, size,
};
use serde_json::json;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use vibe_capture::synthetic::SyntheticVideo;
use vibe_desktop::assets::{Assets, Icon, icon};
use vibe_desktop::power::StayAwake;
use vibe_desktop::theme::{ON_ACCENT, Theme, theme};
use vibe_desktop::ui::text_input::{self, TextInput, TextInputEvent};
use vibe_desktop::ui::video::{VideoStyle, VideoView};
use vibe_render::{Fit, OutputKind, Renderer};

/// Left out of the measurement: compiling shaders and opening the window.
const WARM_UP: Duration = Duration::from_secs(3);

#[derive(Debug, Clone)]
struct Options {
    seconds: u64,
    copied: bool,
    exercise: bool,
    fullscreen: bool,
    pictures: Option<PathBuf>,
}

impl Options {
    fn read() -> Result<Self, String> {
        let mut options = Self {
            seconds: 30,
            copied: false,
            exercise: false,
            fullscreen: false,
            pictures: None,
        };
        let mut arguments = std::env::args().skip(1);
        while let Some(argument) = arguments.next() {
            match argument.as_str() {
                "--seconds" => {
                    let value = arguments.next().and_then(|value| value.parse().ok());
                    options.seconds = value.ok_or("--seconds needs a number")?;
                }
                "--pictures" => options.pictures = arguments.next().map(PathBuf::from),
                "--copied" => options.copied = true,
                "--exercise" => options.exercise = true,
                "--fullscreen" => options.fullscreen = true,
                other => return Err(format!("unknown option {other}")),
            }
        }
        Ok(options)
    }
}

/// Where the clickable things are, for the exercise.
type Places = Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>;

struct Scene {
    stage: Entity<VideoView>,
    tiles: [Entity<VideoView>; 2],
    input: Entity<TextInput>,
    messages: Vec<SharedString>,
    clicks: HashMap<&'static str, u32>,
    places: Places,
    measured: Measured,
    pictures: Option<PathBuf>,
    renderer: Rc<Renderer>,
    /// Declared last: frames stop before the videos go away, as when a window is closed.
    _sources: Vec<SyntheticVideo>,
}

#[derive(Default)]
struct Measured {
    started: Option<(Instant, vibe_render::StreamStats, u64, usage::Usage)>,
    last_count: u64,
    last_paint: Option<Instant>,
    /// Time between two different pictures on the stage, in milliseconds.
    intervals: Vec<f32>,
    memory: Vec<f64>,
    /// Seconds in which the window was covered or on another desktop. The system shows no
    /// frames then, so they say nothing about playback.
    hidden_seconds: f64,
    hidden_received: u64,
    /// When the last sample was taken, and how many frames had arrived.
    sampled: Option<(Instant, u64)>,
}

impl Scene {
    fn new(options: &Options, cx: &mut Context<Self>) -> anyhow::Result<Self> {
        let renderer = Rc::new(Renderer::new()?);
        let kind = if options.copied {
            OutputKind::Copied
        } else {
            OutputKind::native()
        };
        let stage = cx.new(|cx| {
            let style = VideoStyle {
                fit: Fit::Contain,
                mirror: false,
                radius: px(0.0),
            };
            VideoView::new(&renderer, kind, style, cx)
        });
        let tiles = [true, false]
            .map(|mirror| cx.new(|cx| VideoView::tile(&renderer, mirror, px(14.0), cx)));
        let mut sources = Vec::new();
        for (view, format, hue) in [
            (&stage, (1920, 1080, 60), 0),
            (&tiles[0], (1280, 720, 30), 2),
            (&tiles[1], (1280, 720, 30), 5),
        ] {
            let stream = view.read(cx).stream().clone();
            sources.push(SyntheticVideo::start(format, hue, move |_, frame| {
                stream.push(Box::new(frame));
            })?);
        }
        let input = cx.new(|cx| TextInput::new("Say something…", "Message", 500, cx));
        cx.subscribe(&input, |this, input, event, cx| {
            if *event == TextInputEvent::Submitted {
                let text = input.update(cx, |input, cx| {
                    let text = input.text().trim().to_string();
                    input.set_text("", cx);
                    text
                });
                if !text.is_empty() {
                    this.messages.push(text.into());
                    cx.notify();
                }
            }
        })
        .detach();
        Ok(Self {
            stage,
            tiles,
            input,
            messages: Vec::new(),
            clicks: HashMap::new(),
            places: Rc::default(),
            measured: Measured::default(),
            pictures: options.pictures.clone(),
            renderer,
            _sources: sources,
        })
    }

    fn measure(&mut self, cx: &mut Context<Self>) {
        let stage = self.stage.read(cx);
        let count = stage.count();
        let Some((_, _, _, _)) = self.measured.started else {
            return;
        };
        if count != self.measured.last_count {
            let now = Instant::now();
            if let Some(last) = self.measured.last_paint.replace(now) {
                let elapsed = now.duration_since(last).as_secs_f32() * 1_000.0;
                self.measured.intervals.push(elapsed);
            }
            self.measured.last_count = count;
        }
    }

    fn sample(&mut self, cx: &App) {
        let now = Instant::now();
        let received = self.stage.read(cx).stream().stats().received;
        let measured = &mut self.measured;
        measured.memory.push(usage::Usage::now().memory_mb);
        if let Some((before, count)) = measured.sampled.replace((now, received))
            && !usage::window_is_visible()
        {
            measured.hidden_seconds += now.duration_since(before).as_secs_f64();
            measured.hidden_received += received - count;
            measured.last_paint = None; // The gap is not a late picture.
        }
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        let stage = self.stage.read(cx);
        let started = (
            Instant::now(),
            stage.stream().stats(),
            stage.count(),
            usage::Usage::now(),
        );
        self.measured = Measured {
            started: Some(started),
            last_count: stage.count(),
            ..Default::default()
        };
    }

    fn report(&self, options: &Options, window: &Window, cx: &App) -> serde_json::Value {
        let Some((started, before, count_before, usage_before)) = &self.measured.started else {
            return json!({ "error": "closed before the measurement began" });
        };
        let stage = self.stage.read(cx);
        let stats = stage.stream().stats();
        let seconds = started.elapsed().as_secs_f64();
        let measured = &self.measured;
        // Only what arrived while the window could be seen.
        let received = stats.received - before.received - measured.hidden_received;
        let visible = seconds - measured.hidden_seconds;
        let displayed = stage.count() - count_before;
        let mut intervals = self.measured.intervals.clone();
        intervals.sort_by(f32::total_cmp);
        let percentile = |p: f64| {
            let index = (intervals.len().saturating_sub(1)) as f64 * p;
            intervals
                .get(index.round() as usize)
                .copied()
                .unwrap_or(0.0)
        };
        let late = |limit: f32| intervals.iter().filter(|ms| **ms > limit).count();
        let gpui = window.frame_duration_snapshot();
        let draw = |q| gpui.draw_duration_histogram.value_at_quantile(q) as f64 / 1e6;
        let usage = usage::Usage::now();
        let memory = &self.measured.memory;
        let average = |part: &[f64]| part.iter().sum::<f64>() / part.len().max(1) as f64;
        let tenth = (memory.len() / 10).max(1).min(memory.len());
        let viewport = window.viewport_size();
        json!({
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "optimized": !cfg!(debug_assertions),
            "device": self.renderer.description(),
            "path": if options.copied { "copied" } else { "native" },
            "refresh_hz": window.refresh_interval(cx).map(|i| 1.0 / i.as_secs_f64()),
            "window": [f32::from(viewport.width), f32::from(viewport.height)],
            "scale": window.scale_factor(),
            "fullscreen": window.is_fullscreen(),
            "active": window.is_window_active(),
            "seconds": seconds,
            "hidden_seconds": measured.hidden_seconds,
            "input_fps": received as f64 / visible,
            "displayed_fps": displayed as f64 / visible,
            "received": received,
            "displayed": displayed,
            "missed_percent": (received.saturating_sub(displayed)) as f64 * 100.0 / received.max(1) as f64,
            "replaced_before_drawing": stats.replaced - before.replaced,
            "skipped_before_showing": stats.skipped - before.skipped,
            "failed_to_draw": stats.failed - before.failed,
            "video_draw_ms": stats.draw_ms,
            "picture_interval_ms": {
                "p50": percentile(0.5), "p95": percentile(0.95), "p99": percentile(0.99),
                "max": percentile(1.0), "over_25": late(25.0), "over_50": late(50.0),
            },
            "interface_draw_ms": { "p50": draw(0.5), "p95": draw(0.95), "p99": draw(0.99) },
            "cpu_percent_of_one_core": usage.cpu_percent_since(usage_before, seconds),
            "memory_mb": {
                "first_tenth": average(&memory[..tenth]),
                "last_tenth": average(&memory[memory.len() - tenth..]),
                "peak": memory.iter().copied().fold(0.0, f64::max),
            },
        })
    }

    /// Saves what the window shows now, drawn once more by GPUI's own renderer.
    fn save_picture(&self, name: &str, window: &Window) -> anyhow::Result<()> {
        if let Some(folder) = &self.pictures {
            let picture = window.render_to_image()?;
            picture.save(folder.join(format!("{name}.png")))?;
        }
        Ok(())
    }

    /// Remembers where an element is.
    fn place(&self, name: &'static str) -> impl IntoElement {
        let places = self.places.clone();
        canvas(
            move |bounds, _, _| {
                places.borrow_mut().insert(name, bounds);
            },
            |_, (), _, _| (),
        )
        .absolute()
        .size_full()
        .top_0()
        .left_0()
    }

    fn button(
        &self,
        name: &'static str,
        picture: Icon,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = theme(cx);
        let on = self.clicks.get(name).copied().unwrap_or(0) % 2 == 1;
        div()
            .id(name)
            .role(gpui::Role::Button)
            .aria_label(name)
            .tab_index(0)
            .relative()
            .size(px(44.0))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .text_color(if on { rgb(ON_ACCENT) } else { theme.foreground })
            .when(on, |this| this.bg(theme.accent))
            .when(!on, |this| this.hover(|style| style.bg(theme.glass_hover)))
            .on_click(cx.listener(move |this, _, window, cx| {
                *this.clicks.entry(name).or_default() += 1;
                if name == "Fullscreen" {
                    window.toggle_fullscreen();
                }
                cx.notify();
            }))
            .child(icon(picture).text_color(if on { rgb(ON_ACCENT) } else { theme.foreground }))
            .child(self.place(name))
    }
}

impl Render for Scene {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let tile = |view: &Entity<VideoView>| {
            div()
                .w(px(224.0))
                .h(px(126.0))
                .rounded(px(14.0))
                .shadow_lg()
                .child(view.clone())
        };
        let chat = div()
            .absolute()
            .top_4()
            .right_4()
            .bottom_4()
            .w(px(300.0))
            .p_3()
            .gap_2()
            .flex()
            .flex_col()
            .rounded(px(18.0))
            .bg(theme.glass)
            .border_1()
            .border_color(theme.border)
            .child(div().text_size(px(15.0)).child("Chat"))
            .child(
                div().flex_1().min_h_0().overflow_hidden().children(
                    self.messages
                        .iter()
                        .map(|text| div().py_1().child(text.clone())),
                ),
            )
            .child(
                div()
                    .relative()
                    .h(px(40.0))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded(px(12.0))
                    .bg(theme.secondary)
                    .child(self.input.clone())
                    .child(self.place("Chat field")),
            );
        let dock = div()
            .absolute()
            .bottom_5()
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .flex()
                    .gap_1()
                    .p(px(6.0))
                    .rounded_full()
                    .bg(theme.glass)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_lg()
                    .child(self.button("Microphone", Icon::Mic, cx))
                    .child(self.button("Camera", Icon::Video, cx))
                    .child(self.button("Share", Icon::MonitorUp, cx))
                    .child(self.button("Fullscreen", Icon::Maximize, cx)),
            );
        let scene = cx.weak_entity();
        div()
            .size_full()
            .relative()
            .bg(theme.stage)
            .text_size(px(14.0))
            .text_color(theme.foreground)
            .child(div().absolute().size_full().child(self.stage.clone()))
            // Runs after the stage has been painted.
            .child(canvas(
                |_, _, _| (),
                move |_, (), _, cx| {
                    let _ = scene.update(cx, |scene, cx| scene.measure(cx));
                },
            ))
            .child(
                div()
                    .absolute()
                    .left_4()
                    .bottom_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(self.tiles.iter().map(tile)),
            )
            .child(chat)
            .child(dock)
    }
}

fn main() {
    let options = match Options::read() {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_max_level(tracing::Level::INFO)
        .init();
    gpui_platform::application()
        .with_assets(Assets)
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(move |cx| {
            cx.set_global(Theme::dark());
            text_input::bind_keys(cx);
            let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
            let window = WindowOptions {
                window_bounds: Some(if options.fullscreen {
                    WindowBounds::Fullscreen(bounds)
                } else {
                    WindowBounds::Windowed(bounds)
                }),
                titlebar: Some(TitlebarOptions {
                    title: Some("Vibe rendering scene".into()),
                    ..Default::default()
                }),
                // The default halves the frame rate while another window is in front.
                inactive_frame_interval: None,
                ..Default::default()
            };
            let scene_options = options.clone();
            let opening = cx.open_window(window, move |_, cx| {
                cx.new(|cx| match Scene::new(&scene_options, cx) {
                    Ok(scene) => scene,
                    Err(error) => {
                        eprintln!("{error}");
                        std::process::exit(1);
                    }
                })
            });
            cx.spawn(async move |cx| {
                let window = opening.await?;
                window.update(cx, |scene, window, cx| {
                    cx.activate(true);
                    window.focus(&scene.input.focus_handle(cx), cx);
                })?;
                let _awake = StayAwake::new("Measuring playback");
                cx.background_executor().timer(WARM_UP).await;
                if options.exercise {
                    let passed = exercise::run(window, cx).await;
                    // The window was closed while the video played.
                    if !passed {
                        std::process::exit(1);
                    }
                    return anyhow::Ok(());
                }
                window.update(cx, |scene, _, cx| scene.begin(cx))?;
                for _ in 0..options.seconds {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    window.update(cx, |scene, _, cx| scene.sample(cx))?;
                }
                window.update(cx, |scene, window, cx| {
                    if let Err(error) = scene.save_picture("measured", window) {
                        eprintln!("no picture: {error:#}");
                    }
                    println!("{:#}", scene.report(&options, window, cx));
                    window.remove_window();
                })?;
                anyhow::Ok(())
            })
            .detach();
        });
}
