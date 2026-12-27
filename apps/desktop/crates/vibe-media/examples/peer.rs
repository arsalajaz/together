//! The desktop app without its window: takes part in a real room, with test pictures and tones
//! instead of devices. `apps/web/e2e/desktop.spec.ts` lets it meet the web app in Chrome.
//!
//! ```text
//! cargo run -p vibe-media --example peer -- <web address> <server address>
//! ```
//!
//! Reads one command per line and answers each with one line of JSON: `create <name>`,
//! `join <invitation> <name>`, `share <width> <height> <fps>`, `quality <settings>`,
//! `replace <window|screen|nothing> <width> <height> <fps> <tone>`, `stop`, `watch`, `call`,
//! `camera on|hd|off`, `microphone on|off`, `mode auto|saver|audio`, `shown <level>`,
//! `photos on|off`, `photo <name>`, `hang-up`, `chat <text>`, `interrupt`, `report`,
//! `ask <event> <payload>`, `leave`.

#![allow(clippy::print_stdout)] // A command-line tool.

#[path = "../tests/common/mod.rs"]
mod common;

use common::{Devices, Ear, Eye, Others, camera, camera_as, join, microphone, share_as, watch};
use serde_json::{Value, json};
use std::io::BufRead;
use vibe_client::{RoomClient, ServerConfig};
use vibe_media::{Call, Engine, Presenter, ShareEnd, Viewer};
use vibe_photo::Still;
use vibe_protocol::invite::{invite_link, parse_invite};
use vibe_protocol::quality::PresetId;
use vibe_protocol::room::CaptureSource;

/// What this side sounds like, in the film and in the call.
const FILM: f32 = 440.0;
const VOICE: f32 = 700.0;
/// What the browser sounds like.
const THEIR_FILM: f32 = 1_300.0;

struct Peer {
    client: RoomClient,
    engine: Engine,
    devices: Devices,
    share: Option<Presenter>,
    watching: Option<(Viewer, Eye, Ear)>,
    call: Option<(Call, Others)>,
}

type Failure = Box<dyn std::error::Error + Send + Sync>;

impl Peer {
    async fn run(&mut self, line: &str) -> Result<Value, Failure> {
        let mut words = line.split_whitespace();
        let command = words.next().unwrap_or_default();
        let rest: Vec<&str> = words.collect();
        match (command, rest.as_slice()) {
            ("create", [name]) => {
                self.client.create(name).await?;
                let room = self.client.room().ok_or("no room")?;
                let link = invite_link(&self.client.config().web_url, &room.id);
                return Ok(json!({ "invitation": link }));
            }
            ("join", [invitation, name]) => {
                let room = parse_invite(invitation, &self.client.config().web_url)?;
                self.client.join(&room, name).await?;
            }
            ("share", [width, height, fps]) => {
                let format = (width.parse()?, height.parse()?, fps.parse()?);
                let film = share_as(
                    &self.engine,
                    &self.devices,
                    Some(FILM),
                    PresetId::P1080F60,
                    format,
                );
                self.share = Some(Presenter::start(&self.engine, &self.client, film).await?);
            }
            ("quality", settings) => {
                let quality = serde_json::from_str(&settings.join(" "))?;
                let share = self.share.as_ref().ok_or("no share")?;
                share.set_quality(quality).await?;
            }
            // A tone of 0 is a source without sound. "nothing" never delivers a picture.
            ("replace", [what, width, height, fps, tone]) => {
                let format = (width.parse()?, height.parse()?, fps.parse()?);
                let tone: f32 = tone.parse()?;
                let tone = (tone > 0.0).then_some(tone);
                let preset = PresetId::P1080F60;
                let mut next = share_as(&self.engine, &self.devices, tone, preset, format);
                match *what {
                    "screen" => next.source = CaptureSource::Screen,
                    "nothing" => next.video = self.engine.share_feed((format.0, format.1)),
                    _ => {}
                }
                let share = self.share.as_ref().ok_or("no share")?;
                share.replace(next).await?;
            }
            ("stop", []) => {
                if let Some(share) = self.share.take() {
                    share.stop(ShareEnd::Stopped);
                    common::ended(&share).await;
                }
            }
            ("watch", []) => {
                self.watching = None;
                self.watching = Some(watch(&self.engine, &self.client).await);
            }
            ("call", []) => {
                let voice = microphone(&self.engine, &self.devices, VOICE);
                self.call = Some(join(&self.engine, &self.client, Some(voice), None).await);
            }
            ("camera", [what]) => {
                let camera = match *what {
                    "on" => Some(camera(&self.engine, &self.devices)),
                    "hd" => Some(camera_as(&self.engine, &self.devices, (1280, 720, 30))),
                    _ => None,
                };
                self.call.as_ref().ok_or("no call")?.0.set_camera(camera);
            }
            ("microphone", [on]) => {
                let (call, _) = self.call.as_ref().ok_or("no call")?;
                call.set_microphone_on(*on == "on");
            }
            ("mode", [mode]) => {
                let mode = serde_json::from_value(json!(mode))?;
                self.call.as_ref().ok_or("no call")?.0.set_mode(mode);
            }
            // How large everybody is shown here: 0 is a full picture, 7 is none.
            ("shown", [level]) => {
                let level = level.parse()?;
                let (call, _) = self.call.as_ref().ok_or("no call")?;
                let members = call.view().borrow().members.clone();
                call.set_layout(members.into_iter().map(|one| (one.id, level)).collect());
            }
            ("photos", [on]) => {
                let (call, _) = self.call.as_ref().ok_or("no call")?;
                call.allow_photos(*on == "on");
            }
            // The photo itself stays here. The colour is that of the top left corner.
            ("photo", [name]) => {
                let (call, _) = self.call.as_ref().ok_or("no call")?;
                let room = self.client.room().ok_or("no room")?;
                let of = room.participants.iter().find(|p| p.display_name == *name);
                return Ok(match call.take_photo(&of.ok_or("not here")?.id).await {
                    Err(why) => json!({ "failed": format!("{why:?}") }),
                    Ok(photo) => {
                        let still = Still::from_jpeg(&photo.jpeg)?;
                        let (x, y) = (still.width / 16, still.height / 16);
                        let at = ((y * still.width + x) * 4) as usize;
                        json!({
                            "size": [still.width, still.height],
                            "said": [photo.width, photo.height],
                            "colour": still.rgba[at..at + 3],
                        })
                    }
                });
            }
            ("hang-up", []) => {
                if let Some((call, _)) = self.call.take() {
                    call.leave().await;
                }
            }
            ("chat", words) => {
                self.client.send_chat(&words.join(" ")).await?;
            }
            ("ask", [event, payload @ ..]) => {
                let payload = serde_json::from_str(&payload.join(" "))?;
                // Lives as long as this program, which asks for a few things and ends.
                let event: &'static str = Box::leak((*event).to_owned().into_boxed_str());
                let answer: Value = self.client.request(event, payload).await?;
                return Ok(json!({ "answer": answer }));
            }
            ("interrupt", []) => self.client.interrupt(),
            ("report", []) => return Ok(self.report().await),
            ("leave", []) => {
                self.call = None;
                self.watching = None;
                self.share = None;
                self.client.leave().await;
            }
            _ => return Err(format!("unknown command {command:?}").into()),
        }
        Ok(json!({}))
    }

    async fn report(&self) -> Value {
        let room = self.client.room();
        let people = room.iter().flat_map(|room| &room.participants);
        let film = match &self.watching {
            None => Value::Null,
            Some((viewer, eye, ear)) => json!({
                "phase": format!("{:?}", viewer.view().borrow().phase),
                "eye": seen(eye),
                "tone": ear.strength(THEIR_FILM),
                "own_voice": ear.strength(VOICE),
                "stats": format!("{:?}", viewer.stats().await),
            }),
        };
        let mut members = Vec::new();
        let mut photographed = Value::Null;
        if let Some((call, others)) = &self.call {
            let view = call.view().borrow().clone();
            if let Some((by, times)) = &view.photographed {
                let by = room.as_ref().and_then(|room| room.participant(by));
                photographed = json!({
                    "by": by.map(|by| by.display_name.clone()),
                    "times": times,
                });
            }
            for member in view.members {
                let (eye, ear) = others.of_id(&member.id);
                let known = room.as_ref().and_then(|room| room.participant(&member.id));
                members.push(json!({
                    "name": known.map(|known| known.display_name.clone()),
                    "phase": format!("{:?}", member.phase),
                    "by_server": member.by_server,
                    "audio": member.audio,
                    "video": member.video,
                    "paused": member.paused,
                    "photos": member.photos,
                    "eye": seen(&eye),
                    "loudness": ear.loudness(),
                    "own_film": ear.strength(FILM),
                }));
            }
        }
        let sent = match &self.share {
            Some(share) => format!("{:?}", share.stats().await),
            None => String::new(),
        };
        json!({
            "status": format!("{:?}", self.client.status()),
            "mode": room.as_ref().map(|room| room.mode),
            "host": room.as_ref().and_then(|room| {
                let host = room.participant(room.owner_id.as_ref()?)?;
                Some(host.display_name.clone())
            }),
            "settings": room.as_ref().map(|room| json!({
                "max_participants": room.settings.max_participants,
                "locked": room.settings.locked,
                "host_only_controls": room.settings.host_only_controls,
            })),
            "ids": people.clone().map(|p| (p.display_name.clone(), json!(p.id)))
                .collect::<serde_json::Map<_, _>>(),
            "people": people.clone().map(|p| p.display_name.clone()).collect::<Vec<_>>(),
            "chat": self.client.chat().iter().map(|m| m.text.clone()).collect::<Vec<_>>(),
            "sharing": room.as_ref().is_some_and(|room| room.screen.live().is_some()),
            "presenter": room.as_ref().and_then(|room| {
                let (session, presenter, client) = room.screen.live()?;
                let name = &room.participant(presenter)?.display_name;
                Some(json!({
                    "session": session, "name": name, "client": client,
                    "audio": room.screen.audio
                }))
            }),
            "playback": room.as_ref().map(|room| json!({
                "title": room.playback.title,
                "playing": room.playback.playing,
                "position": room.playback.position(self.client.server_now()),
                "revision": room.playback.revision,
                "ready": people.clone().filter(|p| p.playback.ready)
                    .map(|p| p.display_name.clone()).collect::<Vec<_>>(),
            })),
            "extensions": people.clone().filter(|p| p.has_extension())
                .map(|p| p.display_name.clone()).collect::<Vec<_>>(),
            "film": film,
            "members": members,
            "photographed": photographed,
            "sent": sent,
            "devices": self.devices.running(),
        })
    }
}

fn seen(eye: &Eye) -> Value {
    json!({
        "showing": eye.is_showing(),
        "changes": eye.changes(),
        "frames": eye.frames(),
        "size": eye.size(),
        "colour": eye.colour(),
    })
}

#[tokio::main]
async fn main() -> Result<(), Failure> {
    let mut arguments = std::env::args().skip(1);
    let (web, server) = (arguments.next(), arguments.next());
    let config = ServerConfig::new(web.as_deref(), server.as_deref())?;
    let mut peer = Peer {
        client: RoomClient::new(config),
        engine: common::engine(),
        devices: Devices::default(),
        share: None,
        watching: None,
        call: None,
    };
    let (tx, mut lines) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                return;
            }
        }
    });
    while let Some(line) = lines.recv().await {
        let answer = match peer.run(&line).await {
            Ok(answer) => answer,
            Err(error) => json!({ "error": error.to_string() }),
        };
        println!("{answer}");
    }
    Ok(())
}
