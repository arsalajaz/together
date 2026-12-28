//! The Vibe desktop app.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui::{Bounds, TitlebarOptions, WindowBounds, WindowOptions, point, prelude::*, px, size};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use vibe_client::ServerConfig;
use vibe_desktop::app::{Root, Start, prepare};
use vibe_desktop::assets::Assets;
use vibe_desktop::background;
use vibe_desktop::core::Core;
use vibe_desktop::devices::Devices;
use vibe_desktop::preferences::Store;
use vibe_desktop::runtime::Runtime;
use vibe_desktop::updates;
use vibe_update::Updater;

const USAGE: &str = "\
Usage: vibe-desktop [options]

  --version          Print the version
  --help             Print this

  --profile <name>   Keep choices apart from other profiles, and put the name in the window title
  --join <link>      Fill in this invitation. Joining still takes a click
  --place <0|1>      Put the window on the left or right half of the screen
  --synthetic        Use test pictures and tones instead of real devices (development builds)

  VIBE_WEB_URL and VIBE_SERVER_URL say which Vibe to use. The default is a local one.";

struct Options {
    start: Start,
    devices: Devices,
    place: Option<u8>,
}

fn say(text: &str) -> ! {
    #[allow(clippy::print_stdout)] // The answer to a command.
    {
        println!("{text}");
    }
    std::process::exit(0)
}

fn options() -> Result<Options, String> {
    let mut options = Options {
        start: Start::default(),
        devices: Devices::Real,
        place: None,
    };
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        let mut value = || arguments.next().ok_or(format!("{argument} needs a value"));
        match argument.as_str() {
            "--profile" => {
                let name = value()?;
                options.start.label = Some(name);
            }
            "--join" => options.start.invite = value()?,
            "--version" => say(&format!("vibe-desktop {}", env!("CARGO_PKG_VERSION"))),
            "--help" => say(USAGE),
            "--place" => {
                let place = value()?.parse().ok().filter(|place| *place < 2);
                options.place = Some(place.ok_or("--place needs 0 or 1")?);
            }
            #[cfg(feature = "synthetic")]
            "--synthetic" => {
                let name = options
                    .start
                    .label
                    .iter()
                    .flat_map(|label| label.bytes())
                    .map(u32::from)
                    .sum::<u32>();
                options.devices = Devices::Synthetic { seed: name % 7 + 1 };
            }
            #[cfg(not(feature = "synthetic"))]
            "--synthetic" => return Err("this build has no synthetic devices".into()),
            // The value is not repeated: it could be an invitation.
            _ => return Err("unknown option".into()),
        }
    }
    Ok(options)
}

/// Libraries that report addresses, session descriptions or credentials in their logs: the media
/// engine, the call server's client, and what they talk to servers with.
const TALKATIVE: [&str; 8] = [
    "libwebrtc",
    "webrtc",
    "livekit",
    "tungstenite",
    "tokio_tungstenite",
    "reqwest",
    "hyper",
    "h2",
];

fn may_be_logged(target: &str) -> bool {
    !TALKATIVE.iter().any(|name| target.starts_with(name))
}

/// What the talkative libraries say never gets out, whatever `RUST_LOG` asks for.
fn start_log() {
    let wanted = std::env::var("RUST_LOG").unwrap_or_else(|_| "warn,vibe=info".into());
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .with(EnvFilter::new(wanted))
        .with(filter_fn(|event| may_be_logged(event.target())))
        .init();
}

fn main() {
    let options = match options() {
        Ok(options) => options,
        Err(message) => {
            #[allow(clippy::print_stderr)] // A mistake on the command line.
            {
                eprintln!("{message}\n\n{USAGE}");
            }
            std::process::exit(2);
        }
    };
    // An invitation needs a window that has not joined anything yet.
    #[cfg(target_os = "windows")]
    if options.start.invite.is_empty()
        && vibe_desktop::tray::wake_another(options.start.label.as_deref())
    {
        return;
    }
    start_log();
    let tokio = match tokio::runtime::Runtime::new() {
        Ok(tokio) => tokio,
        Err(error) => {
            tracing::error!(%error, "no threads for the network");
            std::process::exit(1);
        }
    };
    let runtime = Runtime::new(tokio.handle().clone());
    let app = gpui_platform::application();
    // A click in the Dock, or opening the app once more.
    app.on_reopen(background::show);
    app.with_assets(Assets)
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(move |cx| {
            let profile = options.start.label.as_deref();
            let choices = Store::of_profile(profile).named(profile.unwrap_or_default());
            prepare(choices, cx);
            if let Some(updater) = Updater::of_this_app(env!("CARGO_PKG_VERSION")) {
                updates::start(updater, runtime.clone(), cx);
            }
            let mut bounds = Bounds::centered(None, size(px(1180.0), px(760.0)), cx);
            if let (Some(place), Some(display)) = (options.place, cx.primary_display()) {
                let screen = display.bounds();
                let half = screen.size.width / 2.0;
                bounds.size = size(half - px(16.0), px(640.0));
                bounds.origin = point(
                    screen.origin.x + half * f32::from(place) + px(8.0),
                    screen.origin.y + px(80.0),
                );
            }
            let window = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(520.0), px(420.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Vibe".into()),
                    ..Default::default()
                }),
                // The default halves the frame rate while another window is in front: exactly
                // what happens to a film beside other work.
                inactive_frame_interval: None,
                ..Default::default()
            };
            let core = ServerConfig::from_env()
                .map_err(anyhow::Error::from)
                .and_then(|config| Core::new(config, runtime, options.devices));
            if let Err(error) = &core {
                tracing::error!(error = %format!("{error:#}"), "cannot start");
            }
            let start = options.start;
            cx.open_window(window, move |window, cx| {
                cx.activate(true);
                cx.new(|cx| Root::new(core, start, window, cx))
            })
            .detach_and_log_err(cx);
        });
    updates::finish();
    // The media engine's threads end with the process.
    drop(tokio);
}

#[cfg(test)]
mod tests {
    use super::may_be_logged;

    #[test]
    fn only_quiet_libraries_are_logged() {
        for target in [
            "libwebrtc",
            "webrtc_sys::peer_connection",
            "livekit_signaling::signal_client",
            "livekit::rtc_engine::rtc_session",
            "tungstenite::handshake::client",
        ] {
            assert!(!may_be_logged(target), "{target}");
        }
        assert!(may_be_logged("vibe_media::call"));
        assert!(may_be_logged("gpui"));
    }
}
