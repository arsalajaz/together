//! A call, as `CallSession` in `packages/webrtc` builds it. The server says how its members
//! reach each other. In a small one, every pair has a connection of its own, which the member
//! with the smaller id offers. A larger one moves to a call server, if there is one, and back
//! when it is small again. Moving never cuts anybody off: the old way closes only after the new
//! one carries the same person.

mod arrival;
mod direct;
mod local;
mod server;
mod sitter;
mod snap;

use crate::MediaError;
use crate::engine::{Engine, Recording};
use crate::feed::{AudioFeed, CaptureGuard, VideoFeed};
use crate::ice::IceCache;
use crate::meter::{MEASURING, Meter, StreamStats};
use crate::network::{
    CallMode, CameraLimit, LinkQuality, MemberNetwork, PAUSED, Side, camera_limit,
};
use crate::peer::{BeforeAnswer, Peer, PeerEvent, PeerOptions, Sound};
use crate::sink::{AudioListener, VideoSink};
use crate::sound::MicrophoneInfo;
use crate::stats::{self, Direction, MediaStats};
use arrival::{Arrival, Face, Loudness, Route};
use direct::{Link, Senders};
use libwebrtc::media_stream_track::MediaStreamTrack;
use libwebrtc::peer_connection::PeerConnectionState;
use libwebrtc::rtp_parameters::RtpEncodingParameters;
use local::Local;
use serde_json::{Value, json};
use server::{Guest, ServerEvent, ServerEvents, ServerLink};
use sitter::Sitting;
use snap::SnapLink;
pub use snap::{Photo, PhotoFailure};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;
use vibe_client::{ClientEvent, ConnectionStatus, RoomClient, random_id};
use vibe_protocol::room::{CallState, CallTransport, ClientKind, RoomState};
use vibe_protocol::signaling::{
    CallQuality, CallQualityMessage, CallQualityRequest, PeerAddress, SdpKind, Signal, SignalBody,
};
use vibe_protocol::{AppError, ConnectionId, ParticipantId, SessionId};

const STREAM_ID: &str = "call";

/// How often the others hear again what they should send, in case it was lost: rarely, except
/// while it is because of the network, which they forget otherwise.
const REPEAT: Duration = Duration::from_secs(10);
const REPEAT_LIMITS: Duration = Duration::from_secs(3);

/// How long to wait before the call server is tried again.
const SERVER_RETRY: Duration = Duration::from_secs(3);

/// How long both ways stay open after the new one works: the others may need it a little longer.
const OVERLAP: Duration = Duration::from_secs(2);

/// How loud a voice must be to count as speaking, of 32768.
const SPEAKING: u32 = 600;

pub enum Microphone {
    /// The system's, with echo cancellation, noise reduction and automatic volume. Which one
    /// it is can change at any time.
    Device(Recording),
    /// Another source, for tests.
    Feed(AudioFeed, CaptureGuard),
}

pub struct Camera {
    pub feed: VideoFeed,
    pub capture: CaptureGuard,
}

/// What somebody brings along to a call.
#[derive(Default)]
pub struct Joining {
    /// Without a microphone or a camera they only listen.
    pub microphone: Option<Microphone>,
    pub microphone_on: bool,
    pub camera: Option<Camera>,
    pub mode: CallMode,
    /// The others may take photos of them.
    pub photos: bool,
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
    /// The call moved to something that this version does not know.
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
    /// The camera is on.
    pub video: bool,
    /// Its pictures do not come now: because of the network, or because nobody looks at them.
    pub paused: bool,
    pub speaking: bool,
    /// Reached over the call server, not directly.
    pub by_server: bool,
    /// They can be asked for a photo, if their camera is on: they are connected directly, and
    /// let others do it.
    pub photos: bool,
}

/// What the network does to the cameras, to keep the voices clear.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Strain {
    #[default]
    None,
    Reduced,
    Paused,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CallView {
    pub has_microphone: bool,
    /// The system's microphone that is used, if it is one of the system's.
    pub microphone: Option<MicrophoneInfo>,
    pub microphone_on: bool,
    pub camera_on: bool,
    /// Everybody else in the call.
    pub members: Vec<CallMember>,
    /// On the worst of the connections.
    pub strain: Strain,
    /// The call needs a call server, which does not answer. It is tried again and again.
    pub unreachable: bool,
    /// Who took the last photo of this person, and how many there are.
    pub photographed: Option<(ParticipantId, u32)>,
    pub ended: Option<CallEnd>,
}

/// The way to one member and back.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkStats {
    pub received: StreamStats,
    pub sent: StreamStats,
}

/// By member, in the order of the view.
type PerMember = Vec<(ParticipantId, LinkStats)>;

enum Command {
    Leave(oneshot::Sender<()>),
    MicrophoneOn(bool),
    Microphone(Option<Microphone>),
    Camera(Option<Camera>),
    Mode(CallMode),
    Layout(HashMap<ParticipantId, usize>),
    TakePhoto(ParticipantId, oneshot::Sender<Result<Photo, PhotoFailure>>),
    AllowPhotos(bool),
    Stats(ParticipantId, oneshot::Sender<(MediaStats, MediaStats)>),
    #[cfg(feature = "synthetic")]
    Played(ParticipantId, oneshot::Sender<[f64; 2]>),
}

/// A joined call. Dropping it leaves, and releases the microphone and camera.
pub struct Call {
    commands: mpsc::UnboundedSender<Command>,
    view: watch::Receiver<CallView>,
    readings: watch::Receiver<PerMember>,
}

impl Call {
    /// Joins, or starts, the room's call.
    pub async fn join(
        engine: &Engine,
        client: &RoomClient,
        mut joining: Joining,
        sinks: Arc<dyn CallSinks>,
    ) -> Result<Self, MediaError> {
        let room = client.room().ok_or(MediaError::Ended)?;
        if room.call.transport == CallTransport::Unknown {
            return Err(MediaError::UnsupportedCall);
        }
        // From before joining: the others may call before the acknowledgement is here.
        let events = client.subscribe();
        let mode = joining.mode;
        joining.camera.take_if(|_| mode == CallMode::Audio);
        let local = Local::new(engine, joining);
        let mut ice = IceCache::new(engine);
        ice.get(client).await;
        let call: CallState = client.request("call:join", local.flags()).await?;
        let session = call.session_id.ok_or(MediaError::Ended)?;
        let (commands, queue) = mpsc::unbounded_channel();
        let (state, view) = watch::channel(local.view());
        let (measured, readings) = watch::channel(Vec::new());
        let (peer_events, incoming) = mpsc::unbounded_channel();
        let (rejoined_tx, rejoined) = mpsc::unbounded_channel();
        let (server_events, from_server) = mpsc::unbounded_channel();
        let (photo_taken, taken) = mpsc::unbounded_channel();
        let (flags, changes) = watch::channel(local.flags());
        tokio::spawn(announce_changes(client.clone(), changes));
        let worker = Worker {
            engine: engine.clone(),
            client: client.clone(),
            session,
            local,
            mode,
            sinks,
            ice,
            members: HashMap::new(),
            peer_events,
            transport: call.transport,
            server: None,
            server_events,
            server_retry: None,
            unreachable: false,
            rejoin: Rejoin {
                running: false,
                attempt: 0,
                retry_at: None,
                done: rejoined_tx,
            },
            photo_taken,
            photographed: None,
            flags,
            state,
            measured,
        };
        let inbox = Inbox {
            room: events,
            peers: incoming,
            server: from_server,
            commands: queue,
            rejoined,
            taken,
        };
        tokio::spawn(worker.run(inbox));
        Ok(Self {
            commands,
            view,
            readings,
        })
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

    /// Audio only releases the camera, and refuses another one. Going back to another mode never
    /// turns it on again.
    pub fn set_mode(&self, mode: CallMode) {
        let _ = self.commands.send(Command::Mode(mode));
    }

    /// How large everybody is shown, as `wanted_level` says. Whoever is not in it is not shown.
    /// Until this is called for the first time, everybody is asked for a full picture.
    pub fn set_layout(&self, wanted: HashMap<ParticipantId, usize>) {
        let _ = self.commands.send(Command::Layout(wanted));
    }

    /// Takes a photo of a member with their own camera, at its full size. Only their app and
    /// this one ever have it.
    pub async fn take_photo(&self, member: &ParticipantId) -> Result<Photo, PhotoFailure> {
        let (tx, rx) = oneshot::channel();
        let _ = self.commands.send(Command::TakePhoto(member.clone(), tx));
        rx.await.unwrap_or(Err(PhotoFailure::Unavailable))
    }

    /// Whether the others may take photos of this person. Everybody is told at once.
    pub fn allow_photos(&self, on: bool) {
        let _ = self.commands.send(Command::AllowPhotos(on));
    }

    /// Returns once the devices are released and the room was told, if it could be.
    pub async fn leave(&self) {
        let (tx, rx) = oneshot::channel();
        let _ = self.commands.send(Command::Leave(tx));
        let _ = rx.await;
    }

    /// What is received from and sent to each member, measured once a second.
    pub fn readings(&self) -> watch::Receiver<PerMember> {
        self.readings.clone()
    }

    /// Everything that was received from and sent to a member so far.
    pub async fn stats(&self, member: &ParticipantId) -> (MediaStats, MediaStats) {
        let (tx, rx) = oneshot::channel();
        let _ = self.commands.send(Command::Stats(member.clone(), tx));
        rx.await.unwrap_or_default()
    }

    /// How much sound of a member was played so far, of what came directly and of what came over
    /// the call server. For tests: nobody may be heard twice.
    #[cfg(feature = "synthetic")]
    pub async fn played(&self, member: &ParticipantId) -> [f64; 2] {
        let (tx, rx) = oneshot::channel();
        let _ = self.commands.send(Command::Played(member.clone(), tx));
        rx.await.unwrap_or_default()
    }
}

struct Member {
    face: Arc<Face>,
    offerer: bool,
    /// How they are seen and heard now.
    route: Route,
    /// Since when they can be reached the way that the call wants.
    reached: Option<Instant>,
    /// The connection of the two, how it does, and since when.
    link: Option<Link>,
    phase: CallPhase,
    progress: Instant,
    /// While both are connected to the call server.
    guest: Option<Guest>,
    network: MemberNetwork,
    /// What they were told last, when, and whether that failed.
    told: Option<(CallQuality, Instant, Arc<AtomicBool>)>,
    loudness: Loudness,
    speaking: bool,
}

impl Member {
    /// From now on they are seen and heard this way only.
    fn take(&mut self, route: Route) {
        self.route = route;
        self.face.follow(route);
        let link = self.link.as_ref().map(|link| &link.arrival);
        let guest = self.guest.as_ref().map(|guest| &guest.arrival);
        let (old, new) = match route {
            Route::Direct => (guest, link),
            Route::Server => (link, guest),
        };
        // The old one first: nobody is heard twice.
        if let Some(old) = old {
            old.play(false);
        }
        if let Some(new) = new {
            new.play(true);
        }
    }

    fn close_link(&mut self) {
        self.link = None;
        self.phase = CallPhase::Connecting;
        self.progress = Instant::now();
        self.network.reconnected();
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
    mode: CallMode,
    sinks: Arc<dyn CallSinks>,
    ice: IceCache,
    members: HashMap<ParticipantId, Member>,
    peer_events: mpsc::UnboundedSender<(u64, PeerEvent)>,
    /// How the server wants the members to reach each other.
    transport: CallTransport,
    server: Option<ServerLink>,
    server_events: ServerEvents,
    server_retry: Option<Instant>,
    unreachable: bool,
    rejoin: Rejoin,
    photo_taken: mpsc::UnboundedSender<ParticipantId>,
    photographed: Option<(ParticipantId, u32)>,
    flags: watch::Sender<Value>,
    state: watch::Sender<CallView>,
    measured: watch::Sender<PerMember>,
}

/// Everything that a call reacts to.
struct Inbox {
    room: mpsc::UnboundedReceiver<ClientEvent>,
    peers: mpsc::UnboundedReceiver<(u64, PeerEvent)>,
    server: mpsc::UnboundedReceiver<(u64, ServerEvent)>,
    commands: mpsc::UnboundedReceiver<Command>,
    rejoined: mpsc::UnboundedReceiver<Result<CallState, AppError>>,
    /// Who has just got a photo of this person.
    taken: mpsc::UnboundedReceiver<ParticipantId>,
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
    async fn run(mut self, mut inbox: Inbox) {
        let mut left = None;
        let mut ended = self.follow().await;
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        let mut second = tokio::time::interval(MEASURING);
        while ended.is_none() {
            tokio::select! {
                event = inbox.room.recv() => match event {
                    None | Some(ClientEvent::Ended(_)) => ended = Some(CallEnd::Room),
                    Some(ClientEvent::Room) => ended = self.follow().await,
                    Some(ClientEvent::Signal(signal)) => self.on_signal(signal).await,
                    Some(ClientEvent::CallQuality(hint)) => self.on_hint(hint),
                    Some(ClientEvent::Status(ConnectionStatus::Reconnecting)) => {
                        self.rejoin.running = true;
                    }
                    Some(ClientEvent::Resumed) => self.start_rejoin(),
                    Some(_) => {}
                },
                Some((id, event)) = inbox.peers.recv() => self.on_peer(id, event),
                Some((id, event)) = inbox.server.recv() => self.on_server(id, event),
                Some(result) = inbox.rejoined.recv() => ended = self.on_rejoined(result).await,
                Some(by) = inbox.taken.recv() => {
                    let before = self.photographed.take().map_or(0, |(_, times)| times);
                    self.photographed = Some((by, before + 1));
                    self.publish(None);
                }
                command = inbox.commands.recv() => match command {
                    None => ended = Some(CallEnd::Left),
                    Some(Command::Leave(reply)) => {
                        left = Some(reply);
                        ended = Some(CallEnd::Left);
                    }
                    Some(command) => self.on_command(command).await,
                },
                _ = tick.tick() => self.on_tick().await,
                _ = second.tick() => self.measure().await,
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
            engine,
            server,
            ..
        } = self;
        engine.balance().fall_silent(Side::Call);
        for member in members.into_values() {
            dismiss(member);
        }
        drop(server);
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
        if room.call.transport == CallTransport::Unknown {
            return Some(CallEnd::Unsupported);
        }
        let moves = self.transport != room.call.transport;
        if moves {
            tracing::debug!(to = ?room.call.transport, "the call moves");
            self.transport = room.call.transport;
            (self.server_retry, self.unreachable) = (None, false);
            for member in self.members.values_mut() {
                member.reached = None;
                member.progress = Instant::now();
            }
        }
        let others: Vec<_> = room
            .call
            .members
            .iter()
            .map(|m| &m.participant_id)
            .collect();
        let gone: Vec<_> = self
            .members
            .keys()
            .filter(|id| !others.contains(id))
            .cloned()
            .collect();
        for member in gone.iter().filter_map(|id| self.members.remove(id)) {
            dismiss(member);
        }
        let direct = self.transport == CallTransport::Mesh;
        let mut offer_to = Vec::new();
        for id in others {
            if *id == me {
                continue;
            }
            let offerer = me.as_str() < id.as_str();
            let known = self.members.contains_key(id);
            if !known {
                self.members.insert(id.clone(), self.newcomer(id, offerer));
            }
            // On the call server, no new direct connections: those that there are go on until it
            // carries the same people.
            let connected = self.members.get(id).is_some_and(|m| m.link.is_some());
            if direct && offerer && !connected && (moves || !known) {
                offer_to.push(id.clone());
            }
        }
        for id in offer_to {
            self.connect(&id, None).await;
        }
        self.greet();
        self.choose_routes();
        self.adjust();
        self.publish(Some(&room));
        None
    }

    fn newcomer(&self, id: &ParticipantId, offerer: bool) -> Member {
        let route = self.wanted_route();
        Member {
            face: Face::new(self.sinks.video(id), route),
            offerer,
            route,
            reached: None,
            link: None,
            phase: CallPhase::Connecting,
            progress: Instant::now(),
            guest: None,
            network: MemberNetwork::default(),
            told: None,
            loudness: Loudness::default(),
            speaking: false,
        }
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
                    self.members.drain().for_each(|(_, member)| dismiss(member));
                    self.close_server();
                    self.session = session;
                }
                self.rejoin.running = false;
                self.rejoin.attempt = 0;
                for member in self.members.values_mut() {
                    member.told = None;
                }
                let ended = self.follow().await;
                let direct = self.transport == CallTransport::Mesh;
                let broken: Vec<_> = self
                    .members
                    .iter()
                    .filter(|(_, m)| direct && !m.offerer && m.phase != CallPhase::Connected)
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
        let sitting = self.sitting(id);
        let Some(member) = self.members.get_mut(id) else {
            return;
        };
        member.link = None; // Closes the old one first.
        member.network.reconnected();
        member.phase = CallPhase::Connecting;
        member.progress = Instant::now();
        let connection = answering.or_else(|| ConnectionId::parse(&random_id(9)));
        let peer = Peer::new(self.engine.main(), options, self.peer_events.clone());
        let (Some(connection), Ok(peer)) = (connection, peer) else {
            tracing::warn!("no connection to a member of the call");
            return;
        };
        let mut snap = None;
        if !polite {
            match direct::offer_lines(peer.pc(), &self.local, encoding) {
                Ok(lines) => *senders.lock() = Some(lines),
                Err(error) => {
                    tracing::warn!(kind = ?error.error_type, "the call could not be offered");
                    return;
                }
            }
            let channel = direct::offer_photos(peer.pc());
            snap = channel.map(|channel| SnapLink::over(channel, sitting));
        }
        member.link = Some(Link {
            connection,
            snap,
            peer,
            senders,
            arrival: Arrival::new(
                Route::Direct,
                member.face.clone(),
                member.route == Route::Direct,
            ),
            applied: None,
            meter: Meter::default(),
        });
    }

    /// This person, for photos that a member takes.
    fn sitting(&self, with: &ParticipantId) -> Arc<Sitting> {
        Arc::new(Sitting {
            sitter: self.local.sitter.clone(),
            with: with.clone(),
            taken: self.photo_taken.clone(),
        })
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
            if self.transport != CallTransport::Mesh {
                return; // Everybody is about to be reached over the call server.
            }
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
            member.close_link();
            if member.route == Route::Direct {
                member.face.clear();
            }
            self.choose_routes();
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
        let (id, offerer) = (id.clone(), member.offerer);
        let Some(link) = member.link.as_mut() else {
            return;
        };
        match event {
            // The offering side opens the one for photos. Nothing else is taken.
            PeerEvent::Channel(channel) => {
                if offerer || link.snap.is_some() || channel.label() != snap::CHANNEL {
                    channel.close();
                    return;
                }
                let sitting = self.sitting(&id);
                let link = self.members.get_mut(&id).and_then(|m| m.link.as_mut());
                if let Some(link) = link {
                    link.snap = Some(SnapLink::over(channel, sitting));
                }
            }
            PeerEvent::Signal(body) => {
                let connection = link.connection.clone();
                self.send(&id, connection, body);
            }
            PeerEvent::Track(event) => match event.track {
                MediaStreamTrack::Video(track) => link.arrival.set_picture(Some(track)),
                MediaStreamTrack::Audio(track) => {
                    let mut listeners = vec![member.loudness.listener()];
                    listeners.extend(self.sinks.listener(&id));
                    let voice = (track, Some(event.receiver));
                    link.arrival.set_voice(Some(voice), listeners);
                }
            },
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
                    link.replace_tracks(&self.local);
                }
                self.choose_routes();
                self.adjust();
                self.publish(None);
            }
        }
    }

    // --- The call server ------------------------------------------------------------------

    fn wanted_route(&self) -> Route {
        match self.transport {
            CallTransport::Livekit => Route::Server,
            _ => Route::Direct,
        }
    }

    /// Connects to the call server, unless that is done, under way, or has just failed.
    fn open_server(&mut self) {
        let wanted = self.transport == CallTransport::Livekit
            && self.server.is_none()
            && self.server_retry.is_none_or(|at| at <= Instant::now())
            && self.client.status() == ConnectionStatus::Connected
            && !self.rejoin.running;
        if wanted {
            let server = ServerLink::open(&self.engine, &self.client, self.server_events.clone());
            server.send(&self.local);
            self.server = Some(server);
        }
    }

    fn close_server(&mut self) {
        for member in self.members.values_mut() {
            member.guest = None;
            member.network.left_server();
        }
        self.server = None;
    }

    fn on_server(&mut self, id: u64, event: ServerEvent) {
        let Some(server) = self.server.as_mut().filter(|server| server.id == id) else {
            return; // From one that is not wanted any more.
        };
        match event {
            ServerEvent::Connected { room, encrypted } => {
                server.on_connected(room, encrypted);
                self.unreachable = false;
            }
            ServerEvent::Changed => {}
            ServerEvent::Gone(track) => {
                for guest in self.members.values_mut().filter_map(|m| m.guest.as_mut()) {
                    guest.forget(&track);
                }
            }
            ServerEvent::Lost { unneeded } => {
                self.close_server();
                self.server_retry = Some(Instant::now() + SERVER_RETRY);
                self.unreachable |= !unneeded && self.transport == CallTransport::Livekit;
            }
        }
        self.greet();
        self.choose_routes();
        self.adjust();
        self.publish(None);
    }

    /// Takes over what the call server has from the members of the call. Nobody else counts.
    fn greet(&mut self) {
        let Some(server) = &self.server else {
            return;
        };
        let interrupted = server.has_connected() && !server.is_connected();
        let people = server.people();
        for (id, member) in &mut self.members {
            let Some(them) = people.get(&server::identity(id)) else {
                if !interrupted {
                    member.guest = None;
                }
                continue;
            };
            let guest = member.guest.get_or_insert_with(|| {
                let playing = member.route == Route::Server;
                Guest::new(Arrival::new(Route::Server, member.face.clone(), playing))
            });
            let listeners = || {
                let mut listeners = vec![member.loudness.listener()];
                listeners.extend(self.sinks.listener(id));
                listeners
            };
            guest.follow(them, |publication| server.accepts(publication), listeners);
        }
    }

    /// Decides how each member is seen and heard, and closes what nobody needs any more.
    fn choose_routes(&mut self) {
        let now = Instant::now();
        let room = self.client.room();
        let wanted = self.wanted_route();
        let moving = self.server.is_some();
        let server = self.server.as_ref();
        let server = server.filter(|server| server.is_connected() && server.carries_voice());
        for (id, member) in &mut self.members {
            let on = room.as_ref().and_then(|room| room.call.member(id));
            let voice = on.is_some_and(|m| m.audio);
            let limits = member.network.limits(self.mode, now, None);
            let picture = on.is_some_and(|m| m.video) && limits.receive < PAUSED;
            let direct = member.phase == CallPhase::Connected
                && member
                    .link
                    .as_mut()
                    .is_some_and(|link| !moving || link.arrival.is_complete(voice, picture, now));
            let over_server = server.is_some()
                && member
                    .guest
                    .as_mut()
                    .is_some_and(|guest| guest.arrival.is_complete(voice, picture, now));
            let works = |route| match route {
                Route::Direct => direct,
                Route::Server => over_server,
            };
            let there = match member.route {
                Route::Direct => member.link.is_some(),
                Route::Server => member.guest.is_some(),
            };
            let current = if there { member.route } else { wanted };
            let route = arrival::pick(wanted, current, works);
            if route != member.route {
                tracing::debug!(?route, "a member is reached another way");
                member.take(route);
            }
            member.reached = works(wanted).then(|| member.reached.unwrap_or(now));
        }
        let long_enough = |member: &Member| member.reached.is_some_and(|at| now - at >= OVERLAP);
        if wanted == Route::Server {
            for member in self.members.values_mut() {
                // Nothing is repaired on the way out.
                if member.link.is_some()
                    && (long_enough(member) || member.phase == CallPhase::Failed)
                {
                    member.close_link();
                }
            }
        } else if let Some(server) = &self.server
            && (!server.has_connected() || self.members.values().all(long_enough))
        {
            tracing::debug!("the call server is not needed any more");
            self.close_server();
        }
    }

    /// Notices whose voices have begun to come. The tracks alone do not tell: they are there,
    /// and silent, before anything arrives.
    async fn listen(&mut self) {
        let room = self.client.room();
        for (id, member) in &mut self.members {
            if !room
                .as_ref()
                .and_then(|room| room.call.member(id))
                .is_some_and(|m| m.audio)
            {
                continue;
            }
            let waits = |arrival: &Arrival| arrival.has_voice() && !arrival.has_been_heard();
            if let Some(link) = member.link.as_mut().filter(|link| waits(&link.arrival))
                && let Ok(reports) = link.peer.pc().get_stats().await
                && stats::has_sound(&reports)
            {
                link.arrival.was_heard();
            }
            if let Some(guest) = member.guest.as_mut().filter(|guest| waits(&guest.arrival))
                && stats::has_sound(&guest.reports().await)
            {
                guest.arrival.was_heard();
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
            member.speaking = member.loudness.is_speaking();
        }
        self.listen().await;
        self.open_server();
        self.greet();
        self.choose_routes();
        // On the call server, direct connections are on their way out.
        if !self.rejoin.running && self.transport == CallTransport::Mesh {
            self.check_health().await;
        }
        self.adjust(); // Limits because of the network run out by themselves.
        if self.local.follow_noise_reduction() {
            self.replace_tracks();
        }
        if let Some(server) = &self.server {
            server.send(&self.local);
        }
        // A microphone may have been unplugged, or plugged in.
        self.flags.send_if_modified(|told| {
            let flags = self.local.flags();
            let changed = *told != flags;
            *told = flags;
            changed
        });
        self.publish(None);
    }

    async fn measure(&mut self) {
        let now = Instant::now();
        let mut all = Vec::new();
        let upload = match &mut self.server {
            Some(server) => server.measure().await,
            None => None,
        };
        for (id, member) in &mut self.members {
            if let Some(link) = &mut member.link
                && let Some((received, sent)) = link.meter.read(link.peer.pc()).await
            {
                #[cfg(feature = "synthetic")]
                let sent = self.engine.weather().over(sent);
                if member.phase == CallPhase::Connected {
                    // Either side can take a limit away. Both judge the larger picture.
                    let limits = member.network.limits(self.mode, now, None);
                    let network = &mut member.network;
                    network.up.observe(&sent, Some(limits.send));
                    network.down.observe(&received, Some(limits.receive));
                }
                if member.route == Route::Direct {
                    all.push((id.clone(), LinkStats { received, sent }));
                }
            }
            if let (Some(server), Some(sent), Some(guest)) =
                (&self.server, &upload, &mut member.guest)
            {
                let received = guest.measure().await;
                let limits = member.network.limits(self.mode, now, Some(&server.up));
                let network = &mut member.network;
                network.over_server.observe(&received, Some(limits.receive));
                if member.route == Route::Server {
                    let sent = sent.clone();
                    all.push((id.clone(), LinkStats { received, sent }));
                }
            }
        }
        self.balance();
        self.adjust();
        all.sort_by(|(a, _), (b, _)| a.as_str().cmp(b.as_str()));
        self.measured.send_replace(all);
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
                self.local.turn_microphone(on);
                if let Some(server) = &self.server {
                    server.send(&self.local);
                }
                self.announce();
            }
            Command::Microphone(microphone) => {
                self.local.set_microphone(microphone);
                self.replace_tracks();
                self.announce();
            }
            Command::Camera(Some(_)) if self.mode == CallMode::Audio => {}
            Command::Mode(mode) => {
                self.mode = mode;
                if mode == CallMode::Audio && self.local.feed().is_some() {
                    let old = self.local.set_camera(None);
                    self.replace_tracks();
                    drop(old);
                    self.announce();
                }
                self.adjust();
                self.publish(None);
            }
            // Takes effect with the next tick: while somebody drags a window, tiles change often.
            Command::Layout(wanted) => {
                let now = Instant::now();
                for (id, member) in &mut self.members {
                    let level = wanted.get(id).copied().unwrap_or(PAUSED);
                    member.network.set_layout(level, now);
                }
            }
            Command::Camera(camera) => {
                // The old one is released only after nobody uses its track any more.
                let old = self.local.set_camera(camera);
                self.replace_tracks();
                drop(old);
                self.adjust();
                self.announce();
            }
            Command::TakePhoto(id, answer) => {
                let member = self.members.get(&id);
                let member = member.filter(|m| m.phase == CallPhase::Connected);
                match member.and_then(|m| m.link.as_ref()?.snap.as_ref()) {
                    Some(snap) => snap.ask(answer),
                    None => {
                        let _ = answer.send(Err(PhotoFailure::Unavailable));
                    }
                }
            }
            Command::AllowPhotos(on) => {
                if self.local.sitter.allow(on) {
                    let links = self.members.values().filter_map(|m| m.link.as_ref());
                    links
                        .filter_map(|link| link.snap.as_ref())
                        .for_each(SnapLink::hello);
                }
            }
            Command::Stats(id, reply) => {
                let _ = reply.send(self.count(&id).await);
            }
            #[cfg(feature = "synthetic")]
            Command::Played(id, reply) => {
                let mut played = [0.0; 2];
                if let Some(member) = self.members.get_mut(&id) {
                    if let Some(link) = &member.link {
                        let reports = link.peer.pc().get_stats().await;
                        played[0] = stats::played(&reports.unwrap_or_default());
                    }
                    if let Some(guest) = &member.guest {
                        played[1] = stats::played(&guest.reports().await);
                    }
                }
                let _ = reply.send(played);
            }
        }
    }

    async fn count(&mut self, id: &ParticipantId) -> (MediaStats, MediaStats) {
        let Some(member) = self.members.get(id) else {
            return Default::default();
        };
        match (member.route, &member.link, &member.guest, &self.server) {
            (Route::Direct, Some(link), ..) => (
                stats::read(link.peer.pc(), Direction::Incoming).await,
                stats::read(link.peer.pc(), Direction::Outgoing).await,
            ),
            (Route::Server, _, Some(guest), Some(server)) => (
                stats::sum_up(&guest.reports().await, Direction::Incoming),
                server.stats().await,
            ),
            _ => Default::default(),
        }
    }

    /// Switches what everybody gets.
    fn replace_tracks(&self) {
        for link in self.members.values().filter_map(|m| m.link.as_ref()) {
            link.replace_tracks(&self.local);
        }
        if let Some(server) = &self.server {
            server.send(&self.local);
        }
    }

    /// Tells the room what is on, for the others' icons.
    fn announce(&self) {
        self.publish(None);
        self.flags.send_replace(self.local.flags());
    }

    fn on_hint(&mut self, message: Value) {
        let Ok(message) = serde_json::from_value::<CallQualityMessage>(message) else {
            return;
        };
        if message.session_id != self.session || message.from.client != ClientKind::Web {
            return;
        }
        if let Some(member) = self.members.get_mut(&message.from.participant_id) {
            member.network.set_remote(message.quality, Instant::now());
            self.adjust();
        }
    }

    /// A share of this person takes the same way to the others as the call does.
    fn balance(&mut self) {
        let now = Instant::now();
        let balance = self.engine.balance();
        let ours = self.members.iter().map(|(id, member)| {
            let upload = upload(self.server.as_ref(), member.route);
            (id.clone(), member.network.pressure(now, upload))
        });
        balance.say(Side::Call, ours.collect());
        let theirs = balance.hear(Side::Share).unwrap_or_default();
        for (id, member) in &mut self.members {
            member.network.share = theirs.get(id).copied().unwrap_or(0);
        }
    }

    /// What the camera may use of a direct connection. The call server takes care of itself.
    fn camera_limit(&self, member: &Member) -> CameraLimit {
        let level = member.network.limits(self.mode, Instant::now(), None).send;
        let feed = self.local.feed();
        let links = self.members.values().filter(|m| m.link.is_some());
        let limit = camera_limit(level, links.count().max(1), feed.map(|feed| feed.size().1));
        CameraLimit {
            active: limit.active && feed.is_some(),
            ..limit
        }
    }

    fn encoding(&self, id: &ParticipantId) -> RtpEncodingParameters {
        let member = self.members.get(id);
        let limit = member.map(|member| self.camera_limit(member));
        direct::encoding(limit.unwrap_or_else(|| camera_limit(0, 1, None)))
    }

    /// Brings everything in line with what the connections carry and what everybody wants:
    /// the encoders, the pictures that are shown, how long voices wait, and what the others know.
    fn adjust(&mut self) {
        let now = Instant::now();
        let room = self.client.room();
        let connected = self.client.status() == ConnectionStatus::Connected && !self.rejoin.running;
        let ids: Vec<_> = self.members.keys().cloned().collect();
        for id in ids {
            let Some(member) = self.members.get(&id) else {
                continue;
            };
            let upload = upload(self.server.as_ref(), member.route);
            let limits = member.network.limits(self.mode, now, upload);
            let on = room
                .as_ref()
                .and_then(|room| room.call.member(&id))
                .is_some_and(|member| member.video);
            member.face.turn(on && limits.receive < PAUSED);
            // Each way is limited by what it carries itself, also while it is not used.
            let direct = member.network.limits(self.mode, now, None).voice;
            let direct = (self.camera_limit(member), direct);
            let from_server = self.server.as_ref().map(|server| {
                let limits = member.network.limits(self.mode, now, Some(&server.up));
                limits.receive
            });
            if connected {
                self.tell(&id, limits.hint, now);
            }
            let Some(member) = self.members.get_mut(&id) else {
                continue;
            };
            if let (CallPhase::Connected, Some(link)) = (member.phase, member.link.as_mut()) {
                link.arrival.wait_for_late(&member.network.down);
                link.limit(direct);
            }
            if let (Some(level), Some(guest)) = (from_server, member.guest.as_mut()) {
                guest.arrival.wait_for_late(&member.network.over_server);
                guest.ask_for(level);
            }
        }
        if let Some(server) = &self.server {
            server.send(&self.local); // The camera may have to pause for the voice.
        }
    }

    /// Tells a member what to send, if that is new or some time ago.
    fn tell(&mut self, id: &ParticipantId, hint: CallQuality, now: Instant) {
        let Some(member) = self.members.get_mut(id) else {
            return;
        };
        let limited = hint.send_network.is_some() || hint.receive_network.is_some();
        let repeat = if limited { REPEAT_LIMITS } else { REPEAT };
        let knows = member.told.as_ref().is_some_and(|(told, at, failed)| {
            *told == hint && now - *at < repeat && !failed.load(Ordering::Relaxed)
        });
        if knows {
            return;
        }
        let failed = Arc::new(AtomicBool::new(false));
        member.told = Some((hint, now, failed.clone()));
        let request = CallQualityRequest {
            session_id: &self.session,
            to: PeerAddress::web(id.clone()),
            quality: hint,
        };
        let payload = serde_json::to_value(request).unwrap_or_default();
        let client = self.client.clone();
        tokio::spawn(async move {
            if client
                .request::<Value>("call:quality", payload)
                .await
                .is_err()
            {
                failed.store(true, Ordering::Relaxed);
            }
        });
    }

    fn phase(&self, member: &Member) -> CallPhase {
        match (member.route, &self.server) {
            (Route::Direct, _) => member.phase,
            (Route::Server, Some(server)) if server.is_connected() => match member.guest {
                Some(_) => CallPhase::Connected,
                None => CallPhase::Connecting,
            },
            (Route::Server, Some(server)) if server.has_connected() => CallPhase::Reconnecting,
            (Route::Server, _) if self.unreachable => CallPhase::Reconnecting,
            (Route::Server, _) => CallPhase::Connecting,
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
        let now = Instant::now();
        let mut congestion = 0;
        let mut members: Vec<_> = self
            .members
            .iter()
            .map(|(id, member)| {
                let upload = upload(self.server.as_ref(), member.route);
                let limits = member.network.limits(self.mode, now, upload);
                congestion = congestion.max(limits.congestion);
                let flags = room.and_then(|room| room.call.member(id));
                CallMember {
                    id: id.clone(),
                    phase: self.phase(member),
                    audio: flags.is_some_and(|m| m.audio),
                    video: flags.is_some_and(|m| m.video),
                    paused: limits.receive == PAUSED,
                    speaking: member.speaking,
                    by_server: member.route == Route::Server,
                    photos: member.phase == CallPhase::Connected
                        && member
                            .link
                            .as_ref()
                            .and_then(|link| link.snap.as_ref())
                            .is_some_and(SnapLink::is_available),
                }
            })
            .collect();
        members.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
        let view = CallView {
            members,
            strain: match congestion {
                0 => Strain::None,
                PAUSED => Strain::Paused,
                _ => Strain::Reduced,
            },
            unreachable: self.unreachable,
            photographed: self.photographed.clone(),
            ..self.local.view()
        };
        self.state.send_if_modified(|old| {
            let changed = *old != view;
            *old = view;
            changed
        });
    }
}

/// How the upload to the call server does, for somebody who is reached over it.
fn upload(server: Option<&ServerLink>, route: Route) -> Option<&LinkQuality> {
    let server = server.filter(|_| route == Route::Server);
    server.map(|server| &server.up)
}

/// Shows and plays nothing of them any more.
fn dismiss(mut member: Member) {
    // Before the picture is cleared, or a last frame stays.
    (member.link, member.guest) = (None, None);
    member.face.clear();
}
