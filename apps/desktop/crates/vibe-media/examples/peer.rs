//! The desktop app without its window: takes part in a real room, with test pictures and tones
//! instead of devices. `apps/web/e2e/desktop.spec.ts` lets it meet the web app in Chrome.
//!
//! ```text
//! cargo run -p vibe-media --example peer -- <web address> <server address>
//! ```
//!
//! Reads one command per line and answers each with one line of JSON: `create <name>`,
//! `join <invitation> <name>`, `share <width> <height> <fps>`, `stop`, `watch`, `call`,
//! `camera on|off`, `microphone on|off`, `hang-up`, `chat <text>`, `interrupt`, `report`,
//! `leave`.

#![allow(clippy::print_stdout)] // A command-line tool.

#[path = "../tests/common/mod.rs"]
mod common;

use common::{Devices, Ear, Eye, Others, camera, join, microphone, share_as, watch};
use serde_json::{Value, json};
use std::io::BufRead;
use vibe_client::{RoomClient, ServerConfig};
use vibe_media::{Call, Engine, Presenter, ShareEnd, Viewer};
use vibe_protocol::invite::{invite_link, parse_invite};
use vibe_protocol::quality::PresetId;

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
            ("camera", [on]) => {
                let camera = (*on == "on").then(|| camera(&self.engine, &self.devices));
                self.call.as_ref().ok_or("no call")?.0.set_camera(camera);
            }
            ("microphone", [on]) => {
                let (call, _) = self.call.as_ref().ok_or("no call")?;
                call.set_microphone_on(*on == "on");
            }
            ("hang-up", []) => {
                if let Some((call, _)) = self.call.take() {
                    call.leave().await;
                }
            }
            ("chat", words) => {
                self.client.send_chat(&words.join(" ")).await?;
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
        if let Some((call, others)) = &self.call {
            let view = call.view().borrow().clone();
            for member in view.members {
                let (eye, ear) = others.of_id(&member.id);
                members.push(json!({
                    "phase": format!("{:?}", member.phase),
                    "audio": member.audio,
                    "video": member.video,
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
            "people": people.map(|p| p.display_name.clone()).collect::<Vec<_>>(),
            "chat": self.client.chat().iter().map(|m| m.text.clone()).collect::<Vec<_>>(),
            "sharing": room.as_ref().is_some_and(|room| room.screen.live().is_some()),
            "film": film,
            "members": members,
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
