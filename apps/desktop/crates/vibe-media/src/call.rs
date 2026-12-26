//! A call: every pair of members has one connection of its own, as `CallSession` in
//! `packages/webrtc` builds it. In each pair the member with the smaller id offers.
//!
//! Made for two people. More members get their own connections the same way, but calls that the
//! server moves to a media server are not supported and end here.

use crate::MediaError;
use crate::engine::{AudioGuard, Engine};
use crate::feed::{AudioFeed, CaptureGuard, VideoFeed};
use crate::ice::IceCache;
use crate::peer::{BeforeAnswer, Peer, PeerEvent, PeerOptions, Sound};
use crate::sink::{AudioListener, Pump, VideoSink};
use crate::stats::{self, Direction, MediaStats};
use libwebrtc::RtcError;
use libwebrtc::audio_track::RtcAudioTrack;
use libwebrtc::media_stream_track::MediaStreamTrack;
use libwebrtc::peer_connection::{PeerConnection, PeerConnectionState};
use libwebrtc::peer_connection_factory::native::PeerConnectionFactoryExt;
use libwebrtc::rtp_parameters::{Priority, RtpEncodingParameters};
use libwebrtc::rtp_sender::RtpSender;
use libwebrtc::rtp_transceiver::{RtpTransceiverDirection, RtpTransceiverInit};
use libwebrtc::video_track::RtcVideoTrack;
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;
use vibe_client::{ClientEvent, ConnectionStatus, RoomClient, random_id};
use vibe_protocol::room::{CallMedia, CallState, CallTransport, RoomState};
use vibe_protocol::signaling::{PeerAddress, SdpKind, Signal, SignalBody};
use vibe_protocol::{AppError, ConnectionId, ParticipantId, SessionId};
use vibe_render::Frame;

const STREAM_ID: &str = "call";

/// Smaller pictures for slower links: height, frames per second, kbit/s. A member can ask the
/// others for one of these; the numbers are shared with `call-quality.ts`.
const CAMERA_LEVELS: [(u32, u32, u32); 7] = [
    (720, 30, 1_500),
    (540, 24, 800),
    (360, 20, 400),
    (240, 15, 200),
    (180, 10, 100),
    (144, 6, 60),
    (120, 3, 35),
];
const PAUSED: usize = CAMERA_LEVELS.len();
/// Limits because of the network are repeated while they apply, and forgotten after this long.
const HINT_LIFETIME: Duration = Duration::from_secs(8);

/// How loud a voice must be to count as speaking, of 32768.
const SPEAKING: u32 = 600;

pub enum Microphone {
    /// The system's, with echo cancellation, noise suppression and automatic volume.
    Device,
    /// Another source, for tests.
    Feed(AudioFeed, CaptureGuard),
}

pub struct Camera {
    pub feed: VideoFeed,
    pub capture: CaptureGuard,
}

/// Where the other members are shown and heard.
pub trait CallSinks: Send + Sync {
    fn video(&self, member: &ParticipantId) -> Arc<dyn VideoSink>;

    /// Hears a member's voice, one channel. It also plays by itself.
    fn listener(&self, _member: &ParticipantId) -> Option<AudioListener> {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallEnd {
    /// This person left.
    Left,
    /// The room ended it, or its session was lost.
    Room,
    /// The call moved to a media server, which this app does not support.
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallPhase {
    Connecting,
    Connected,
    Reconnecting,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallMember {
    pub id: ParticipantId,
    pub phase: CallPhase,
    /// The microphone is on.
    pub audio: bool,
    pub video: bool,
    pub speaking: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CallView {
    pub has_microphone: bool,
    pub microphone_on: bool,
    pub camera_on: bool,
    /// Everybody else in the call.
    pub members: Vec<CallMember>,
    pub ended: Option<CallEnd>,
}

enum Command {
    Leave(oneshot::Sender<()>),
    MicrophoneOn(bool),
    Microphone(Option<Microphone>),
    Camera(Option<Camera>),
    Stats(ParticipantId, oneshot::Sender<(MediaStats, MediaStats)>),
}

/// A joined call. Dropping it leaves, and releases the microphone and camera.
pub struct Call {
    commands: mpsc::UnboundedSender<Command>,
    view: watch::Receiver<CallView>,
}

impl Call {
    /// Joins, or starts, the room's call. Without a microphone or camera it only listens.
    pub async fn join(
        engine: &Engine,
        client: &RoomClient,
        microphone: Option<Microphone>,
        microphone_on: bool,
        camera: Option<Camera>,
        sinks: Arc<dyn CallSinks>,
    ) -> Result<Self, MediaError> {
        let room = client.room().ok_or(MediaError::Ended)?;
        if room.call.transport != CallTransport::Mesh {
            return Err(MediaError::UnsupportedCall);
        }
        // From before joining: the others may call before the acknowledgement is here.
        let events = client.subscribe();
        let local = Local::new(engine, microphone, microphone_on, camera);
        let mut ice = IceCache::new(engine);
        ice.get(client).await;
        let call: CallState = client.request("call:join", local.flags()).await?;
        let session = call.session_id.ok_or(MediaError::Ended)?;
        let (commands, queue) = mpsc::unbounded_channel();
        let (state, view) = watch::channel(local.view());
        let (peer_events, incoming) = mpsc::unbounded_channel();
        let (rejoined_tx, rejoined) = mpsc::unbounded_channel();
        let (flags, changes) = watch::channel(local.flags());
        tokio::spawn(announce_changes(client.clone(), changes));
        let worker = Worker {
            engine: engine.clone(),
            client: client.clone(),
            session,
            local,
            sinks,
            ice,
            members: HashMap::new(),
            peer_events,
            rejoin: Rejoin {
                running: false,
                attempt: 0,
                retry_at: None,
                done: rejoined_tx,
            },
            flags,
            state,
        };
        tokio::spawn(worker.run(events, incoming, queue, rejoined));
        Ok(Self { commands, view })
    }

    pub fn view(&self) -> watch::Receiver<CallView> {
        self.view.clone()
    }

    /// Mutes or unmutes. The microphone stays open, so this is instant.
    pub fn set_microphone_on(&self, on: bool) {
        let _ = self.commands.send(Command::MicrophoneOn(on));
    }

    pub fn set_microphone(&self, microphone: Option<Microphone>) {
        let _ = self.commands.send(Command::Microphone(microphone));
    }

    /// `None` turns the camera off and releases it.
    pub fn set_camera(&self, camera: Option<Camera>) {
        let _ = self.commands.send(Command::Camera(camera));
    }

    /// Returns once the devices are released and the room was told, if it could be.
    pub async fn leave(&self) {
        let (tx, rx) = oneshot::channel();
        let _ = self.commands.send(Command::Leave(tx));
        let _ = rx.await;
    }

    /// What is received from and sent to a member.
    pub async fn stats(&self, member: &ParticipantId) -> (MediaStats, MediaStats) {
        let (tx, rx) = oneshot::channel();
        let _ = self.commands.send(Command::Stats(member.clone(), tx));
        rx.await.unwrap_or_default()
    }
}

/// This person's microphone and camera.
struct Local {
    audio: AudioGuard,
    engine: Engine,
    /// Sent while there is no microphone or no camera: a muted track, and one without frames.
    /// The bindings crash when a sender is left without a track.
    silence: RtcAudioTrack,
    darkness: RtcVideoTrack,
    microphone: Option<(RtcAudioTrack, Option<CaptureGuard>)>,
    microphone_on: bool,
    camera: Option<Camera>,
}

impl Local {
    fn new(
        engine: &Engine,
        microphone: Option<Microphone>,
        microphone_on: bool,
        camera: Option<Camera>,
    ) -> Self {
        let silence = engine.voice_feed().track();
        silence.set_enabled(false);
        let mut local = Self {
            audio: engine.open_audio(),
            engine: engine.clone(),
            silence,
            darkness: engine.camera_feed().track(),
            microphone: None,
            microphone_on,
            camera,
        };
        local.set_microphone(microphone);
        local
    }

    fn set_microphone(&mut self, microphone: Option<Microphone>) {
        self.audio
            .allow_recording(matches!(microphone, Some(Microphone::Device)));
        self.microphone = microphone.map(|microphone| match microphone {
            Microphone::Device => {
                let track = self.engine.main().create_device_audio_track("microphone");
                (track, None)
            }
            Microphone::Feed(feed, capture) => (feed.track(), Some(capture)),
        });
        self.apply_mute();
    }

    fn apply_mute(&self) {
        if let Some((track, _)) = &self.microphone {
            track.set_enabled(self.microphone_on);
        }
    }

    /// Whether there is one to speak into. The system's can be unplugged at any time.
    fn has_microphone(&self) -> bool {
        match &self.microphone {
            Some((_, None)) => self.engine.has_microphone(),
            other => other.is_some(),
        }
    }

    /// What is on, before anybody else is known.
    fn view(&self) -> CallView {
        CallView {
            has_microphone: self.has_microphone(),
            microphone_on: self.microphone_on && self.has_microphone(),
            camera_on: self.camera.is_some(),
            ..Default::default()
        }
    }

    fn sound(&self) -> RtcAudioTrack {
        let microphone = self.microphone.as_ref();
        microphone.map_or_else(|| self.silence.clone(), |(track, _)| track.clone())
    }

    fn picture(&self) -> RtcVideoTrack {
        let camera = self.camera.as_ref();
        camera.map_or_else(|| self.darkness.clone(), |camera| camera.feed.track())
    }

    fn flags(&self) -> Value {
        let media = CallMedia {
            audio: self.has_microphone() && self.microphone_on,
            video: self.camera.is_some(),
        };
        serde_json::to_value(media).unwrap_or_default()
    }
}

/// The two senders of a connection. Filled in by the answering side while it answers.
type Senders = Arc<Mutex<Option<(RtpSender, RtpSender)>>>;

struct Link {
    connection: ConnectionId,
    peer: Peer,
    senders: Senders,
    pumps: Vec<Pump>,
    /// What the camera's encoder was last set to.
    applied: Option<(Option<usize>, u32, usize)>,
}

/// A member's pictures, on their way to where they are shown. Only while the camera is on: the
/// track goes on after that, and its last picture would stay on the screen, or come back for a
/// moment when the camera does.
struct Face {
    sink: Arc<dyn VideoSink>,
    on: Mutex<bool>,
}

impl Face {
    fn turn(&self, on: bool) {
        let mut now = self.on.lock();
        if *now && !on {
            self.sink.clear();
        }
        *now = on;
    }
}

impl VideoSink for Face {
    fn frame(&self, frame: Box<dyn Frame>) {
        // Held meanwhile, so that no picture can arrive after `clear`.
        let on = self.on.lock();
        if *on {
            self.sink.frame(frame);
        }
    }

    fn clear(&self) {
        let _on = self.on.lock();
        self.sink.clear();
    }
}

struct Member {
    face: Arc<Face>,
    offerer: bool,
    link: Option<Link>,
    phase: CallPhase,
    progress: Instant,
    hint: Hint,
    hint_at: Option<Instant>,
    /// The loudest sample since the last look.
    loudness: Arc<AtomicU32>,
    speaking: bool,
}

/// `call:quality`: the largest picture a member wants from us, from 0 (full) to 5.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Hint {
    receive: usize,
    congestion: usize,
    receive_network: Option<usize>,
}

impl Hint {
    fn level(level: usize, network: Option<usize>, expired: bool) -> usize {
        match network {
            Some(_) if expired => 4,
            Some(level) => level.min(PAUSED),
            None if level == 5 => PAUSED,
            None => level.min(PAUSED),
        }
    }
}

struct Rejoin {
    running: bool,
    attempt: u32,
    retry_at: Option<Instant>,
    done: mpsc::UnboundedSender<Result<CallState, AppError>>,
}

struct Worker {
    engine: Engine,
    client: RoomClient,
    session: SessionId,
    local: Local,
    sinks: Arc<dyn CallSinks>,
    ice: IceCache,
    members: HashMap<ParticipantId, Member>,
    peer_events: mpsc::UnboundedSender<(u64, PeerEvent)>,
    rejoin: Rejoin,
    flags: watch::Sender<Value>,
    state: watch::Sender<CallView>,
}

/// Sends changes of the microphone and the camera one after another. Sent at the same time, an
/// older one could arrive last and stay.
async fn announce_changes(client: RoomClient, mut flags: watch::Receiver<Value>) {
    while flags.changed().await.is_ok() {
        let now = flags.borrow_and_update().clone();
        if let Err(error) = client.request::<Value>("call:media:update", now).await {
            // After a reconnect, joining again tells the room.
            tracing::debug!(code = ?error.code, "the room was not told what is on");
        }
    }
}

impl Worker {
    async fn run(
        mut self,
        mut room: mpsc::UnboundedReceiver<ClientEvent>,
        mut incoming: mpsc::UnboundedReceiver<(u64, PeerEvent)>,
        mut commands: mpsc::UnboundedReceiver<Command>,
        mut rejoined: mpsc::UnboundedReceiver<Result<CallState, AppError>>,
    ) {
        let mut left = None;
        let mut ended = self.follow().await;
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        while ended.is_none() {
            tokio::select! {
                event = room.recv() => match event {
                    None | Some(ClientEvent::Ended(_)) => ended = Some(CallEnd::Room),
                    Some(ClientEvent::Room) => ended = self.follow().await,
                    Some(ClientEvent::Signal(signal)) => self.on_signal(signal).await,
                    Some(ClientEvent::CallQuality(hint)) => self.on_hint(&hint),
                    Some(ClientEvent::Status(ConnectionStatus::Reconnecting)) => {
                        self.rejoin.running = true;
                    }
                    Some(ClientEvent::Resumed) => self.start_rejoin(),
                    Some(_) => {}
                },
                Some((id, event)) = incoming.recv() => self.on_peer(id, event),
                Some(result) = rejoined.recv() => ended = self.on_rejoined(result).await,
                command = commands.recv() => match command {
                    None => ended = Some(CallEnd::Left),
                    Some(Command::Leave(reply)) => {
                        left = Some(reply);
                        ended = Some(CallEnd::Left);
                    }
                    Some(command) => self.on_command(command).await,
                },
                _ = tick.tick() => self.on_tick().await,
            }
        }
        self.finish(ended.unwrap_or(CallEnd::Left)).await;
        drop(left);
    }

    async fn finish(self, reason: CallEnd) {
        let Self {
            client,
            members,
            local,
            state,
            ..
        } = self;
        for mut member in members.into_values() {
            member.link = None;
            member.face.clear();
        }
        // The devices are off before the network gets a chance to be slow.
        drop(local);
        state.send_replace(CallView {
            ended: Some(reason),
            ..Default::default()
        });
        if reason != CallEnd::Room
            && client.status() == ConnectionStatus::Connected
            && let Err(error) = client.request::<Value>("call:leave", json!({})).await
        {
            tracing::debug!(code = ?error.code, "the room was not told about leaving the call");
        }
    }

    // --- Who is in the call ---------------------------------------------------------------

    async fn follow(&mut self) -> Option<CallEnd> {
        let (Some(room), Some(me)) = (self.client.room(), self.client.participant_id()) else {
            return Some(CallEnd::Room);
        };
        let in_call =
            room.call.session_id.as_ref() == Some(&self.session) && room.call.member(&me).is_some();
        if !in_call {
            // While reconnecting, the server may have given the seat up: joining again gets it
            // back.
            return (!self.rejoin.running).then_some(CallEnd::Room);
        }
        if room.call.transport != CallTransport::Mesh {
            return Some(CallEnd::Unsupported);
        }
        let others: Vec<_> = room
            .call
            .members
            .iter()
            .map(|m| &m.participant_id)
            .collect();
        self.members.retain(|id, member| {
            let stays = others.contains(&id);
            if !stays {
                member.link = None; // Before the picture is cleared, or a last frame stays.
                member.face.clear();
            }
            stays
        });
        for id in others {
            if *id == me || self.members.contains_key(id) {
                continue;
            }
            let offerer = me.as_str() < id.as_str();
            let member = Member {
                face: Arc::new(Face {
                    sink: self.sinks.video(id),
                    on: Mutex::new(false),
                }),
                offerer,
                link: None,
                phase: CallPhase::Connecting,
                progress: Instant::now(),
                hint: Hint::default(),
                hint_at: None,
                loudness: Arc::default(),
                speaking: false,
            };
            self.members.insert(id.clone(), member);
            if offerer {
                self.connect(id, None).await;
            }
        }
        for (id, member) in &self.members {
            let on = room.call.member(id).is_some_and(|m| m.video);
            member.face.turn(on);
        }
        self.adjust();
        self.publish(Some(&room));
        None
    }

    fn start_rejoin(&mut self) {
        self.rejoin.running = true;
        self.rejoin.retry_at = None;
        let (client, done) = (self.client.clone(), self.rejoin.done.clone());
        let flags = self.local.flags();
        // Not awaited here: signals and state changes go on meanwhile.
        tokio::spawn(async move {
            let _ = done.send(client.request::<CallState>("call:join", flags).await);
        });
    }

    async fn on_rejoined(&mut self, result: Result<CallState, AppError>) -> Option<CallEnd> {
        match result {
            Ok(call) => {
                let session = call.session_id?;
                if session != self.session {
                    // The old call ended while we were away.
                    for (_, mut member) in self.members.drain() {
                        member.link = None;
                        member.face.clear();
                    }
                    self.session = session;
                }
                self.rejoin.running = false;
                self.rejoin.attempt = 0;
                let ended = self.follow().await;
                let broken: Vec<_> = self
                    .members
                    .iter()
                    .filter(|(_, m)| !m.offerer && m.phase != CallPhase::Connected)
                    .map(|(id, _)| id.clone())
                    .collect();
                for id in broken {
                    self.ask_for_connection(&id);
                }
                ended
            }
            Err(error) if error.code.is_transient() => {
                // A lost acknowledgement does not mean that the seat or the voices are gone.
                let wait = Duration::from_millis(500 << self.rejoin.attempt.min(4));
                self.rejoin.attempt += 1;
                self.rejoin.retry_at = Some(Instant::now() + wait.min(Duration::from_secs(5)));
                None
            }
            Err(_) => Some(CallEnd::Room),
        }
    }

    // --- Connections ----------------------------------------------------------------------

    /// A new connection to a member. `answering`: the id that the offering side chose.
    async fn connect(&mut self, id: &ParticipantId, answering: Option<ConnectionId>) {
        let polite = answering.is_some();
        let configuration = self.ice.get(&self.client).await;
        let senders = Senders::default();
        let before_answer = polite.then(|| self.attach_when_answering(senders.clone()));
        let options = PeerOptions {
            polite,
            sound: Sound::Voice,
            configuration,
            timing: self.engine.timing(),
            start_bitrate: Some(1_000_000),
            before_answer,
        };
        let encoding = self.encoding(id);
        let Some(member) = self.members.get_mut(id) else {
            return;
        };
        member.link = None; // Closes the old one first.
        member.phase = CallPhase::Connecting;
        member.progress = Instant::now();
        let connection = answering.or_else(|| ConnectionId::parse(&random_id(9)));
        let peer = Peer::new(self.engine.main(), options, self.peer_events.clone());
        let (Some(connection), Ok(peer)) = (connection, peer) else {
            tracing::warn!("no connection to a member of the call");
            return;
        };
        if !polite {
            match offer_lines(peer.pc(), &self.local, encoding) {
                Ok(lines) => *senders.lock() = Some(lines),
                Err(error) => {
                    tracing::warn!(kind = ?error.error_type, "the call could not be offered");
                    return;
                }
            }
        }
        member.link = Some(Link {
            connection,
            peer,
            senders,
            pumps: Vec::new(),
            applied: None,
        });
    }

    /// The offer has a line for sound and one for the camera. Adding a track of each kind takes
    /// those lines over and makes them go both ways.
    fn attach_when_answering(&self, senders: Senders) -> BeforeAnswer {
        let (sound, picture) = (self.local.sound(), self.local.picture());
        Box::new(move |pc| {
            let mut senders = senders.lock();
            if senders.is_some() {
                return; // A later offer on the same connection.
            }
            let add = |track: MediaStreamTrack| pc.add_track(track, &[STREAM_ID]);
            let attached = add(sound.clone().into())
                .and_then(|voice| Ok((voice, add(picture.clone().into())?)));
            match attached {
                Ok(lines) => *senders = Some(lines),
                Err(error) => {
                    tracing::warn!(kind = ?error.error_type, "nothing attached to the answer");
                }
            }
        })
    }

    fn send(&self, to: &ParticipantId, connection_id: ConnectionId, body: SignalBody) {
        if self.client.status() == ConnectionStatus::Connected {
            self.client.send_signal(&Signal {
                session_id: self.session.clone(),
                connection_id,
                peer: PeerAddress::web(to.clone()),
                body,
            });
        }
    }

    /// Answering side: asks for a new connection, or for new addresses on the current one.
    fn ask_for_connection(&mut self, id: &ParticipantId) {
        let Some(member) = self.members.get_mut(id) else {
            return;
        };
        member.progress = Instant::now();
        let link = member.link.as_ref();
        let connection = link.map_or_else(ConnectionId::none, |link| link.connection.clone());
        self.send(id, connection, SignalBody::Restart);
    }

    async fn on_signal(&mut self, signal: Signal) {
        let id = signal.peer.participant_id.clone();
        if signal.session_id != self.session || signal.peer != PeerAddress::web(id.clone()) {
            return;
        }
        let Some(member) = self.members.get(&id) else {
            return;
        };
        let known = |link: &Link| link.connection == signal.connection_id;
        let current = member.link.as_ref().is_some_and(known);
        if !current {
            match &signal.body {
                // The answering side has nothing that matches: it reloaded, or gave up.
                SignalBody::Restart if member.offerer => self.connect(&id, None).await,
                SignalBody::Description(d) if !member.offerer && d.kind == SdpKind::Offer => {
                    self.connect(&id, Some(signal.connection_id.clone())).await;
                }
                _ => return, // About a connection that is gone.
            }
            if signal.body == SignalBody::Restart {
                self.publish(None);
                return;
            }
        }
        let Some(member) = self.members.get_mut(&id) else {
            return;
        };
        if signal.body == SignalBody::Disconnect {
            member.link = None;
            member.phase = CallPhase::Connecting;
            member.progress = Instant::now();
            member.face.clear();
            self.publish(None);
        } else if let Some(link) = &member.link {
            link.peer.signal(signal.body);
        }
    }

    fn on_peer(&mut self, peer: u64, event: PeerEvent) {
        let of_peer = |member: &Member| member.link.as_ref().is_some_and(|l| l.peer.id == peer);
        let Some((id, member)) = self.members.iter_mut().find(|(_, m)| of_peer(m)) else {
            return; // From a connection that was replaced.
        };
        let (id, Some(link)) = (id.clone(), member.link.as_mut()) else {
            return;
        };
        match event {
            PeerEvent::Signal(body) => {
                let connection = link.connection.clone();
                self.send(&id, connection, body);
            }
            PeerEvent::Track(event) => link.pumps.extend(match event.track {
                MediaStreamTrack::Video(track) => {
                    vec![Pump::video(track, member.face.clone())]
                }
                MediaStreamTrack::Audio(track) => {
                    let loudness = member.loudness.clone();
                    let meter: AudioListener = Arc::new(move |samples, _| {
                        let peak = samples.iter().map(|s| u32::from(s.unsigned_abs())).max();
                        loudness.fetch_max(peak.unwrap_or(0), Ordering::Relaxed);
                    });
                    let mut pumps = vec![Pump::audio(track.clone(), 1, meter)];
                    pumps.extend(
                        self.sinks
                            .listener(&id)
                            .map(|listener| Pump::audio(track, 1, listener)),
                    );
                    pumps
                }
            }),
            PeerEvent::State(state) => {
                member.phase = match state {
                    PeerConnectionState::Connected => {
                        member.progress = Instant::now();
                        link.applied = None;
                        CallPhase::Connected
                    }
                    PeerConnectionState::Disconnected => CallPhase::Reconnecting,
                    PeerConnectionState::Failed => CallPhase::Failed,
                    _ if member.phase == CallPhase::Reconnecting => CallPhase::Reconnecting,
                    _ => CallPhase::Connecting,
                };
                if state == PeerConnectionState::Connected {
                    // The devices may have changed while the answer was being made.
                    self.replace_tracks();
                }
                self.adjust();
                self.publish(None);
            }
        }
    }

    async fn on_tick(&mut self) {
        if self.rejoin.retry_at.is_some_and(|at| at <= Instant::now())
            && self.client.status() == ConnectionStatus::Connected
        {
            self.start_rejoin();
        }
        if self.ice.is_stale(self.client.server_now())
            && self.client.status() == ConnectionStatus::Connected
        {
            let configuration = self.ice.get(&self.client).await;
            for link in self.members.values().filter_map(|m| m.link.as_ref()) {
                link.peer.configure(configuration.clone());
            }
        }
        for member in self.members.values_mut() {
            member.speaking = member.loudness.swap(0, Ordering::Relaxed) > SPEAKING;
        }
        if !self.rejoin.running {
            self.check_health().await;
        }
        self.adjust(); // Limits because of the network run out by themselves.
        // A microphone may have been unplugged, or plugged in.
        self.flags.send_if_modified(|told| {
            let flags = self.local.flags();
            let changed = *told != flags;
            *told = flags;
            changed
        });
        self.publish(None);
    }

    async fn check_health(&mut self) {
        let timing = self.engine.timing();
        let (mut rebuild, mut ask) = (Vec::new(), Vec::new());
        for (id, member) in &mut self.members {
            if member.phase == CallPhase::Connected {
                member.progress = Instant::now();
                continue;
            }
            let stuck = member.progress.elapsed();
            if member.offerer {
                if stuck > timing.rebuild {
                    rebuild.push(id.clone());
                }
            } else if stuck
                > if member.link.is_some() {
                    timing.connect
                } else {
                    timing.offer
                }
            {
                if matches!(member.phase, CallPhase::Failed | CallPhase::Reconnecting) {
                    member.link = None; // Beyond repair: ask for a new one.
                    member.phase = CallPhase::Reconnecting;
                }
                ask.push(id.clone());
            }
        }
        for id in rebuild {
            self.connect(&id, None).await;
        }
        for id in ask {
            self.ask_for_connection(&id);
        }
    }

    // --- Media ----------------------------------------------------------------------------

    async fn on_command(&mut self, command: Command) {
        match command {
            Command::Leave(_) => {}
            Command::MicrophoneOn(on) => {
                self.local.microphone_on = on;
                self.local.apply_mute();
                self.announce();
            }
            Command::Microphone(microphone) => {
                self.local.set_microphone(microphone);
                self.replace_tracks();
                self.announce();
            }
            Command::Camera(camera) => {
                // The old one is released only after nobody uses its track any more.
                let old = std::mem::replace(&mut self.local.camera, camera);
                self.replace_tracks();
                drop(old);
                self.adjust();
                self.announce();
            }
            Command::Stats(id, reply) => {
                let link = self.members.get(&id).and_then(|m| m.link.as_ref());
                let stats = match link {
                    Some(link) => (
                        stats::read(link.peer.pc(), Direction::Incoming).await,
                        stats::read(link.peer.pc(), Direction::Outgoing).await,
                    ),
                    None => Default::default(),
                };
                let _ = reply.send(stats);
            }
        }
    }

    /// Switches what every connection sends. Needs no new negotiation.
    fn replace_tracks(&self) {
        for link in self.members.values().filter_map(|m| m.link.as_ref()) {
            let Some((voice, camera)) = &*link.senders.lock() else {
                continue;
            };
            let replaced = voice
                .set_track(Some(self.local.sound().into()))
                .and_then(|()| camera.set_track(Some(self.local.picture().into())));
            if let Err(error) = replaced {
                tracing::warn!(kind = ?error.error_type, "a member still gets the old track");
            }
        }
    }

    /// Tells the room what is on, for the others' icons.
    fn announce(&self) {
        self.publish(None);
        self.flags.send_replace(self.local.flags());
    }

    fn on_hint(&mut self, message: &Value) {
        let session = message["sessionId"].as_str();
        let from = message["from"]["participantId"].as_str();
        let Some(id) = from.and_then(ParticipantId::parse) else {
            return;
        };
        if session != Some(self.session.as_str()) || message["from"]["client"] != "web" {
            return;
        }
        if let Some(member) = self.members.get_mut(&id)
            && let Ok(hint) = Hint::deserialize(message)
        {
            member.hint = hint;
            member.hint_at = Some(Instant::now());
            self.adjust();
        }
    }

    /// The camera level for a member, and how careful to be with voice.
    fn levels(member: &Member) -> (usize, usize) {
        let expired = member
            .hint_at
            .is_none_or(|at| at.elapsed() >= HINT_LIFETIME);
        let network = member.hint.receive_network;
        (
            Hint::level(member.hint.receive, network, expired),
            Hint::level(member.hint.congestion, network, expired),
        )
    }

    fn encoding(&self, id: &ParticipantId) -> RtpEncodingParameters {
        let level = self
            .members
            .get(id)
            .map_or(0, |member| Self::levels(member).0);
        // Everybody gets a copy of their own, so more members mean less for each.
        let share = match self.members.len() {
            0 | 1 => 1_500,
            2 => 1_000,
            _ => 600,
        };
        let (height, fps, kbps) = CAMERA_LEVELS[level.min(PAUSED - 1)];
        let camera = self.local.camera.as_ref();
        let source = camera.map_or(height, |camera| camera.feed.size().1);
        RtpEncodingParameters {
            active: camera.is_some() && level < PAUSED,
            max_bitrate: Some(u64::from(kbps.min(share)) * 1_000),
            max_framerate: Some(f64::from(fps)),
            scale_resolution_down_by: Some((f64::from(source) / f64::from(height)).max(1.0)),
            ..Default::default()
        }
    }

    /// Brings the encoders in line with what the members asked for.
    fn adjust(&mut self) {
        let ids: Vec<_> = self.members.keys().cloned().collect();
        let source = self.local.camera.as_ref().map(|c| c.feed.size().1);
        for id in ids {
            let plan = self.encoding(&id);
            let count = self.members.len();
            let Some(member) = self.members.get_mut(&id) else {
                continue;
            };
            let (camera_level, voice_level) = Self::levels(member);
            let wanted = (
                Some(camera_level * 10 + voice_level),
                source.unwrap_or(0),
                count,
            );
            let (phase, Some(link)) = (member.phase, member.link.as_mut()) else {
                continue;
            };
            if phase != CallPhase::Connected || link.applied == Some(wanted) {
                continue;
            }
            if let Some((voice, camera)) = &*link.senders.lock() {
                match apply(voice, camera, &plan, voice_level) {
                    Ok(()) => link.applied = Some(wanted),
                    Err(error) => {
                        tracing::debug!(kind = ?error.error_type, "call limits not applied");
                    }
                }
            }
        }
    }

    fn publish(&self, room: Option<&RoomState>) {
        let current;
        let room = match room {
            Some(room) => Some(room),
            None => {
                current = self.client.room();
                current.as_deref()
            }
        };
        let mut members: Vec<_> = self
            .members
            .iter()
            .map(|(id, member)| {
                let flags = room.and_then(|room| room.call.member(id));
                CallMember {
                    id: id.clone(),
                    phase: member.phase,
                    audio: flags.is_some_and(|m| m.audio),
                    video: flags.is_some_and(|m| m.video),
                    speaking: member.speaking,
                }
            })
            .collect();
        members.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
        let view = CallView {
            members,
            ..self.local.view()
        };
        self.state.send_if_modified(|old| {
            let changed = *old != view;
            *old = view;
            changed
        });
    }
}

/// Offering side: one line for sound and one for the camera, both ways, whatever is on now.
fn offer_lines(
    pc: &PeerConnection,
    local: &Local,
    encoding: RtpEncodingParameters,
) -> Result<(RtpSender, RtpSender), RtcError> {
    let init = |encodings| RtpTransceiverInit {
        direction: RtpTransceiverDirection::SendRecv,
        stream_ids: vec![STREAM_ID.into()],
        send_encodings: encodings,
    };
    let voice = pc.add_transceiver(local.sound().into(), init(Vec::new()))?;
    let camera = pc.add_transceiver(local.picture().into(), init(vec![encoding]))?;
    Ok((voice.sender(), camera.sender()))
}

fn apply(
    voice: &RtpSender,
    camera: &RtpSender,
    plan: &RtpEncodingParameters,
    voice_level: usize,
) -> Result<(), RtcError> {
    let mut parameters = voice.parameters();
    for encoding in &mut parameters.encodings {
        encoding.priority = Priority::High;
        encoding.max_bitrate = match voice_level {
            0 | 1 => None,
            2 | 3 => Some(24_000),
            _ => Some(18_000),
        };
    }
    voice.set_parameters(parameters)?;
    let mut parameters = camera.parameters();
    for encoding in &mut parameters.encodings {
        encoding.active = plan.active;
        encoding.max_bitrate = plan.max_bitrate;
        encoding.max_framerate = plan.max_framerate;
        encoding.scale_resolution_down_by = plan.scale_resolution_down_by;
    }
    camera.set_parameters(parameters)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_for_smaller_pictures() {
        // An older web app: 5 means that the picture is not looked at.
        assert_eq!(Hint::level(0, None, true), 0);
        assert_eq!(Hint::level(3, None, true), 3);
        assert_eq!(Hint::level(5, None, true), PAUSED);
        // Because of the network, in more detail, and only for as long as it is repeated.
        assert_eq!(Hint::level(5, Some(6), false), 6);
        assert_eq!(Hint::level(5, Some(6), true), 4);
        assert_eq!(Hint::level(5, Some(99), false), PAUSED);
    }
}
