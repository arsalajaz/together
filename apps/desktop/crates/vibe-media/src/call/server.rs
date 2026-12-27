//! The way over the call server (LiveKit), which calls of three or more use: everybody sends
//! their microphone and camera once, however many people there are. `SfuLink` in
//! `packages/webrtc` is the same for browsers.
//!
//! It sends tracks of its own. The server's client switches the tracks it is given on and off,
//! which must not reach the ones that direct connections use at the same time.

use super::arrival::Arrival;
use super::local::Local;
use crate::engine::Engine;
use crate::meter::{Meter, StreamStats};
use crate::network::{LinkQuality, PAUSED};
use crate::sink::AudioListener;
use crate::stats::{self, Direction, MediaStats};
use libwebrtc::peer_connection_factory::{IceTransportsType, RtcConfiguration};
use libwebrtc::prelude::{RtcAudioSource, RtcVideoSource};
use libwebrtc::stats::RtcStats;
use livekit::e2ee::key_provider::{KeyProvider, KeyProviderOptions};
use livekit::e2ee::{E2eeOptions, EncryptionType};
use livekit::options::{FecProtection, TrackPublishOptions, VideoCodec, audio};
use livekit::prelude::{
    ConnectionState, LocalAudioTrack, LocalTrack, LocalTrackPublication, LocalVideoTrack,
    ParticipantIdentity, RemoteParticipant, RemoteTrack, RemoteTrackPublication, Room, RoomError,
    RoomEvent, RoomOptions, TrackSid, TrackSource,
};
use livekit::track::VideoQuality;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use vibe_client::{RoomClient, random_id};
use vibe_protocol::ErrorCode;
use vibe_protocol::ParticipantId;
use vibe_protocol::signaling::CallServerAccess;

/// How soon something that the server did not take is offered to it again.
const AGAIN: Duration = Duration::from_secs(1);

pub(super) enum ServerEvent {
    Connected {
        room: Arc<Room>,
        encrypted: bool,
    },
    /// Somebody or something came or went.
    Changed,
    /// This track is over, even if there is another one by its name already.
    Gone(TrackSid),
    /// The connection could not be made, or is gone for good.
    Lost {
        /// The server says that this call does not need one: it has just become small.
        unneeded: bool,
    },
}

pub(super) type ServerEvents = mpsc::UnboundedSender<(u64, ServerEvent)>;

/// One thing to send.
#[derive(Clone)]
struct Wanted {
    version: u64,
    track: LocalTrack,
    on: bool,
}

#[derive(Clone, Default)]
struct Outgoing {
    voice: Option<Wanted>,
    camera: Option<Wanted>,
}

/// This person's connection to the call server. Dropping it leaves.
pub(super) struct ServerLink {
    pub id: u64,
    engine: Engine,
    room: Option<Arc<Room>>,
    encrypted: bool,
    outgoing: watch::Sender<Outgoing>,
    sends_voice: Arc<AtomicBool>,
    /// How well the upload works. It is one for everybody.
    pub up: LinkQuality,
    meter: Meter,
}

impl ServerLink {
    /// Begins to connect. What becomes of it is told with `events`.
    pub fn open(engine: &Engine, client: &RoomClient, events: ServerEvents) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (outgoing, wanted) = watch::channel(Outgoing::default());
        let sends_voice = Arc::<AtomicBool>::default();
        let session = Session {
            id,
            engine: engine.clone(),
            client: client.clone(),
            events,
            wanted,
            sends_voice: sends_voice.clone(),
        };
        tokio::spawn(session.run());
        Self {
            id,
            engine: engine.clone(),
            room: None,
            encrypted: false,
            outgoing,
            sends_voice,
            up: LinkQuality::new(Direction::Outgoing),
            meter: Meter::default(),
        }
    }

    pub fn on_connected(&mut self, room: Arc<Room>, encrypted: bool) {
        self.room = Some(room);
        self.encrypted = encrypted;
    }

    pub fn has_connected(&self) -> bool {
        self.room.is_some()
    }

    pub fn is_connected(&self) -> bool {
        let state = self.room.as_ref().map(|room| room.connection_state());
        state == Some(ConnectionState::Connected)
    }

    /// Whether the others can hear what they should.
    pub fn carries_voice(&self) -> bool {
        let silent = self.outgoing.borrow().voice.as_ref().is_none_or(|v| !v.on);
        silent || self.sends_voice.load(Ordering::Relaxed)
    }

    /// Brings what is sent in line with this person's devices. Muting takes effect at once.
    pub fn send(&self, local: &Local) {
        let camera_on = self.up.level() < PAUSED;
        self.outgoing.send_if_modified(|now| {
            let voice = change(&mut now.voice, local.microphone_version(), || {
                let track = local.another_sound(&random_id(12))?;
                Some(LocalTrack::Audio(LocalAudioTrack::with_runtime(
                    "microphone".to_owned(),
                    track,
                    RtcAudioSource::Device, // Only for the client's own use.
                    self.engine.calls(),
                )))
            });
            let camera = change(&mut now.camera, local.camera_version(), || {
                let feed = local.feed()?;
                let track = feed.another_track(self.engine.main(), &random_id(12));
                Some(LocalTrack::Video(LocalVideoTrack::with_runtime(
                    "camera".to_owned(),
                    track,
                    RtcVideoSource::Native(feed.source()),
                    self.engine.calls(),
                )))
            });
            let muted = turn(&mut now.voice, local.microphone_on);
            let paused = turn(&mut now.camera, camera_on);
            voice || camera || muted || paused
        });
    }

    /// Everybody else who is connected to it.
    pub fn people(&self) -> HashMap<ParticipantIdentity, RemoteParticipant> {
        let room = self.room.as_ref().filter(|_| self.is_connected());
        room.map(|room| room.remote_participants())
            .unwrap_or_default()
    }

    /// Whether this may be played: in an encrypted call nothing else counts.
    pub fn accepts(&self, publication: &RemoteTrackPublication) -> bool {
        !self.encrypted || publication.encryption_type() != EncryptionType::None
    }

    async fn reports(&self) -> Vec<RtcStats> {
        let Some(room) = &self.room else {
            return Vec::new();
        };
        let mut all = Vec::new();
        for publication in room.local_participant().track_publications().values() {
            if let Some(track) = publication.track() {
                all.extend(track.get_stats().await.unwrap_or_default());
            }
        }
        all
    }

    pub async fn stats(&self) -> MediaStats {
        stats::sum_up(&self.reports().await, Direction::Outgoing)
    }

    /// Looks how the upload does.
    pub async fn measure(&mut self) -> Option<StreamStats> {
        if !self.is_connected() {
            return None;
        }
        let reports = self.reports().await;
        let sent = self.meter.read_reports(&reports, Direction::Outgoing);
        #[cfg(feature = "synthetic")]
        let sent = self.engine.weather().over(sent);
        self.up.observe(&sent, None);
        Some(sent)
    }
}

/// Makes a new track if there is another device now. Returns whether anything is different.
fn change(
    now: &mut Option<Wanted>,
    version: Option<u64>,
    make: impl FnOnce() -> Option<LocalTrack>,
) -> bool {
    if now.as_ref().map(|wanted| wanted.version) == version {
        return false;
    }
    *now = version.and_then(|version| {
        let track = make()?;
        track.rtc_track().set_enabled(false);
        Some(Wanted {
            version,
            track,
            on: false,
        })
    });
    true
}

fn turn(now: &mut Option<Wanted>, on: bool) -> bool {
    let Some(wanted) = now.as_mut().filter(|wanted| wanted.on != on) else {
        return false;
    };
    wanted.on = on;
    wanted.track.rtc_track().set_enabled(on);
    true
}

/// The part that runs by itself: connecting, and offering the server what there is to send.
struct Session {
    id: u64,
    engine: Engine,
    client: RoomClient,
    events: ServerEvents,
    wanted: watch::Receiver<Outgoing>,
    sends_voice: Arc<AtomicBool>,
}

/// Why there is no connection. Never with the client's own words: they can contain addresses.
enum Refusal {
    Unneeded,
    /// This app was not allowed in, or could not get an answer.
    Access(ErrorCode),
    Address,
    Connection,
}

impl Session {
    fn tell(&self, event: ServerEvent) {
        let _ = self.events.send((self.id, event));
    }

    /// Whether nobody wants the connection any more.
    fn is_over(&self) -> bool {
        self.wanted.has_changed().is_err()
    }

    async fn run(self) {
        let (room, mut events, encrypted) = match self.connect().await {
            Ok(connected) => connected,
            Err(_) if self.is_over() => return,
            Err(refusal) => {
                match refusal {
                    Refusal::Unneeded => {}
                    Refusal::Access(code) => tracing::warn!(?code, "no access to the call server"),
                    Refusal::Address => tracing::warn!("the call server’s address is not secure"),
                    Refusal::Connection => tracing::warn!("the call server cannot be reached"),
                }
                self.tell(ServerEvent::Lost {
                    unneeded: matches!(refusal, Refusal::Unneeded),
                });
                return;
            }
        };
        let room = Arc::new(room);
        if !self.is_over() {
            self.tell(ServerEvent::Connected {
                room: room.clone(),
                encrypted,
            });
            let (republished, mut again) = mpsc::unbounded_channel();
            let sending = Sending {
                room: room.clone(),
                voice: None,
                camera: None,
                sends_voice: self.sends_voice.clone(),
            };
            tokio::select! {
                () = self.listen(&mut events, republished) => {
                    self.tell(ServerEvent::Lost { unneeded: false });
                }
                () = sending.run(self.wanted.clone(), &mut again, || self.tell(ServerEvent::Changed)) => {}
            }
        }
        let _ = room.close().await;
    }

    async fn connect(&self) -> Result<(Room, mpsc::UnboundedReceiver<RoomEvent>, bool), Refusal> {
        let access = self
            .client
            .request::<CallServerAccess>("call:livekit:token", json!({}))
            .await
            .map_err(|error| match error.code {
                ErrorCode::LivekitUnavailable => Refusal::Unneeded,
                code => Refusal::Access(code),
            })?;
        // As in a browser: a page that came encrypted does not talk to anybody else openly.
        let secure = access.url.starts_with("wss://");
        let development = self.client.config().server_url.scheme() == "http";
        if self.is_over() || !(secure || development && access.url.starts_with("ws://")) {
            return Err(Refusal::Address);
        }
        let mut addresses = RtcConfiguration::default();
        if self.engine.is_relay_only() {
            addresses.ice_transport_type = IceTransportsType::Relay;
        }
        let encryption = access.e2ee_key.map(|key| E2eeOptions {
            encryption_type: EncryptionType::Gcm,
            key_provider: KeyProvider::with_shared_key(
                KeyProviderOptions::default(),
                key.into_bytes(),
            ),
        });
        let encrypted = encryption.is_some();
        let mut options = RoomOptions::default();
        options.dynacast = true; // Sizes of the camera that nobody looks at are not sent.
        options.encryption = encryption;
        options.rtc_config = addresses;
        options.join_retries = 0; // The call tries again, with a new token.
        options.flex_fec = false;
        options.runtime = Some(self.engine.calls());
        // Limited by the client itself. Stopping it half way would leave somebody in the room.
        match Room::connect(&access.url, &access.token, options).await {
            Ok((room, events)) => Ok((room, events, encrypted)),
            Err(_) => Err(Refusal::Connection),
        }
    }

    /// Until the connection is over.
    async fn listen(
        &self,
        events: &mut mpsc::UnboundedReceiver<RoomEvent>,
        republished: mpsc::UnboundedSender<()>,
    ) {
        while let Some(event) = events.recv().await {
            match event {
                RoomEvent::Disconnected { .. } => return,
                RoomEvent::TrackUnsubscribed { track, .. } => {
                    self.tell(ServerEvent::Gone(track.sid()));
                }
                RoomEvent::Reconnected | RoomEvent::LocalTrackRepublished { .. } => {
                    let _ = republished.send(());
                    self.tell(ServerEvent::Changed);
                }
                RoomEvent::Reconnecting
                | RoomEvent::TrackSubscribed { .. }
                | RoomEvent::ParticipantConnected(_)
                | RoomEvent::ParticipantDisconnected(_) => self.tell(ServerEvent::Changed),
                _ => {}
            }
        }
    }
}

/// Something that the server gets.
struct Sent {
    publication: LocalTrackPublication,
    /// What it was made with, and what is sent now: another device needs no new publication.
    first: u64,
    version: u64,
}

struct Sending {
    room: Arc<Room>,
    voice: Option<Sent>,
    camera: Option<Sent>,
    sends_voice: Arc<AtomicBool>,
}

impl Sending {
    /// Until nobody wants the connection any more.
    async fn run(
        mut self,
        mut wanted: watch::Receiver<Outgoing>,
        republished: &mut mpsc::UnboundedReceiver<()>,
        changed: impl Fn(),
    ) {
        loop {
            wanted.mark_unchanged(); // What comes from now on is for the next round.
            // Together: the voice does not wait for the camera, or the other way round.
            let done = {
                let (room, sends_voice) = (&self.room, &self.sends_voice);
                let voice = async {
                    let done = bring(room, &mut self.voice, &wanted, |o| o.voice.as_ref()).await;
                    let sends = done.is_ok() && self.voice.is_some();
                    if sends_voice.swap(sends, Ordering::Relaxed) != sends {
                        changed();
                    }
                    done
                };
                let camera = bring(room, &mut self.camera, &wanted, |o| o.camera.as_ref());
                let both = async { tokio::join!(voice, camera) };
                let mut leaving = wanted.clone();
                tokio::select! {
                    (voice, camera) = both => voice.and(camera),
                    () = until_dropped(&mut leaving) => return,
                }
            };
            if done.is_err() {
                tracing::debug!("the call server did not take a track");
            }
            tokio::select! {
                more = wanted.changed() => if more.is_err() {
                    return;
                },
                Some(()) = republished.recv() => self.look_again(),
                () = tokio::time::sleep(AGAIN), if done.is_err() => {}
            }
        }
    }

    /// After an interruption, the client has made new publications of the first tracks.
    fn look_again(&mut self) {
        let publications = self.room.local_participant().track_publications();
        for sent in [&mut self.voice, &mut self.camera] {
            *sent = sent.take().and_then(|old| {
                let same = |new: &&LocalTrackPublication| new.source() == old.publication.source();
                let publication = publications.values().find(same)?.clone();
                Some(Sent {
                    publication,
                    version: old.first,
                    first: old.first,
                })
            });
        }
    }
}

async fn until_dropped(wanted: &mut watch::Receiver<Outgoing>) {
    while wanted.changed().await.is_ok() {}
}

/// Brings one of the two in line with what is wanted.
async fn bring(
    room: &Room,
    sent: &mut Option<Sent>,
    outgoing: &watch::Receiver<Outgoing>,
    pick: impl Fn(&Outgoing) -> Option<&Wanted>,
) -> Result<(), RoomError> {
    let me = room.local_participant();
    let wanted = pick(&outgoing.borrow()).cloned();
    let Some(wanted) = wanted else {
        if let Some(old) = sent.take() {
            me.unpublish_track(&old.publication.sid()).await?;
        }
        return Ok(());
    };
    let now = match sent {
        Some(now) => {
            if now.version != wanted.version {
                let line = match now.publication.track() {
                    Some(LocalTrack::Audio(track)) => track.transceiver(),
                    Some(LocalTrack::Video(track)) => track.transceiver(),
                    None => None,
                };
                if let Some(line) = line {
                    line.sender().set_track(Some(wanted.track.rtc_track()))?;
                }
                now.version = wanted.version;
            }
            now
        }
        None => {
            let options = publishing(&wanted.track);
            if !wanted.on {
                wanted.track.mute(); // Before anybody can hear it.
            }
            let publication = me.publish_track(wanted.track, options).await?;
            sent.insert(Sent {
                publication,
                first: wanted.version,
                version: wanted.version,
            })
        }
    };
    // This switches the track as well. Nobody can mute meanwhile and be switched on again: the
    // wish cannot change while it is borrowed.
    let outgoing = outgoing.borrow();
    if let Some(wanted) = pick(&outgoing)
        && now.publication.is_muted() == wanted.on
    {
        if wanted.on {
            now.publication.unmute();
        } else {
            now.publication.mute();
        }
        wanted.track.rtc_track().set_enabled(wanted.on);
    }
    Ok(())
}

fn publishing(track: &LocalTrack) -> TrackPublishOptions {
    match track {
        LocalTrack::Audio(_) => TrackPublishOptions {
            source: TrackSource::Microphone,
            audio_encoding: Some(audio::SPEECH.encoding),
            dtx: true,
            red: true,
            ..Default::default()
        },
        LocalTrack::Video(_) => TrackPublishOptions {
            source: TrackSource::Camera,
            video_codec: VideoCodec::VP8,
            simulcast: true,
            fec: FecProtection::DISABLED,
            ..Default::default()
        },
    }
}

/// Somebody else who is connected to the call server.
pub(super) struct Guest {
    pub arrival: Arrival,
    voice: Option<(TrackSid, RemoteTrack)>,
    camera: Option<(TrackSid, RemoteTrack, RemoteTrackPublication)>,
    /// How large the server was last asked to send them.
    asked: Option<usize>,
    meter: Meter,
}

pub(super) fn identity(id: &ParticipantId) -> ParticipantIdentity {
    ParticipantIdentity::from(id.as_str().to_owned())
}

impl Guest {
    pub fn new(arrival: Arrival) -> Self {
        Self {
            arrival,
            voice: None,
            camera: None,
            asked: None,
            meter: Meter::default(),
        }
    }

    /// Takes over the tracks that there are now, unless the server's client says that they are
    /// not what they should be. For a moment, somebody can have two cameras here: the one that
    /// they just turned off and the next one. What is shown stays until it is gone.
    pub fn follow(
        &mut self,
        them: &RemoteParticipant,
        accepts: impl Fn(&RemoteTrackPublication) -> bool,
        listeners: impl FnOnce() -> Vec<AudioListener>,
    ) {
        let (mut voice, mut camera) = (None, None);
        let has_voice = self.voice.as_ref().map(|(sid, _)| sid.clone());
        let has_camera = self.camera.as_ref().map(|(sid, ..)| sid.clone());
        for (sid, publication) in them.track_publications() {
            let Some(track) = publication.track() else {
                continue;
            };
            if !accepts(&publication) {
                tracing::warn!("a member sends without the encryption of this call");
                if let RemoteTrack::Audio(track) = &track {
                    track.rtc_track().set_volume(0.0);
                }
                publication.set_subscribed(false);
                continue;
            }
            match (publication.source(), &track) {
                (TrackSource::Microphone, RemoteTrack::Audio(_))
                    if voice.is_none() || has_voice.as_ref() == Some(&sid) =>
                {
                    voice = Some((sid, track));
                }
                (TrackSource::Camera, RemoteTrack::Video(_))
                    if camera.is_none() || has_camera.as_ref() == Some(&sid) =>
                {
                    camera = Some((sid, track, publication));
                }
                _ => {}
            }
        }
        if voice.as_ref().map(|(sid, _)| sid) != has_voice.as_ref() {
            let track = voice.as_ref().and_then(|(_, track)| match track {
                RemoteTrack::Audio(track) => {
                    let receiver = track.transceiver().map(|line| line.receiver());
                    Some((track.rtc_track(), receiver))
                }
                RemoteTrack::Video(_) => None,
            });
            self.arrival.set_voice(track, listeners());
            self.voice = voice;
        }
        if camera.as_ref().map(|(sid, ..)| sid) != has_camera.as_ref() {
            self.arrival
                .set_picture(camera.as_ref().and_then(|(_, track, _)| match track {
                    RemoteTrack::Video(track) => Some(track.rtc_track()),
                    RemoteTrack::Audio(_) => None,
                }));
            self.camera = camera;
            self.asked = None;
        }
    }

    pub fn forget(&mut self, track: &TrackSid) {
        if self.voice.as_ref().is_some_and(|(sid, _)| sid == track) {
            self.voice = None;
            self.arrival.set_voice(None, Vec::new());
        }
        if self.camera.as_ref().is_some_and(|(sid, ..)| sid == track) {
            self.camera = None;
            self.arrival.set_picture(None);
        }
    }

    /// Asks for a picture that is as large as it needs to be. The server's choice of what each
    /// member uploads follows from what everybody asks for.
    pub fn ask_for(&mut self, level: usize) {
        let Some((_, _, publication)) = self.camera.as_ref().filter(|_| self.asked != Some(level))
        else {
            return;
        };
        publication.set_enabled(level < PAUSED);
        if level < PAUSED && publication.simulcasted() {
            publication.set_video_quality(match level {
                0 | 1 => VideoQuality::High,
                2 => VideoQuality::Medium,
                _ => VideoQuality::Low,
            });
        }
        self.asked = Some(level);
    }

    pub async fn reports(&self) -> Vec<RtcStats> {
        let camera = self.camera.as_ref().map(|(_, track, _)| track);
        let voice = self.voice.as_ref().map(|(_, track)| track);
        let mut all = Vec::new();
        for track in voice.into_iter().chain(camera) {
            all.extend(track.get_stats().await.unwrap_or_default());
        }
        all
    }

    pub async fn measure(&mut self) -> StreamStats {
        let reports = self.reports().await;
        self.meter.read_reports(&reports, Direction::Incoming)
    }
}
