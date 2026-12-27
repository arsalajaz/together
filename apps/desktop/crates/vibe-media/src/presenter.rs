//! Sharing this person's screen, as `PresenterSession` in `packages/webrtc` does it: one
//! capture, one track, and a connection to every viewer that this side offers.

use crate::MediaError;
use crate::codecs;
use crate::engine::Engine;
use crate::feed::{AudioFeed, VideoFeed};
use crate::ice::IceCache;
use crate::meter::{MEASURING, Meter, StreamStats};
use crate::network::{LinkQuality, Side};
use crate::peer::{Peer, PeerEvent, PeerOptions, Sound};
use crate::stats::{self, Direction, MediaStats};
use libwebrtc::MediaType;
use libwebrtc::peer_connection::PeerConnectionState;
use libwebrtc::rtp_parameters::{
    DegradationPreference, Priority as SendPriority, RtpEncodingParameters,
};
use libwebrtc::rtp_sender::RtpSender;
use libwebrtc::rtp_transceiver::{RtpTransceiver, RtpTransceiverDirection, RtpTransceiverInit};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};
use vibe_capture::{CaptureError, Screen};
use vibe_client::{ClientEvent, ConnectionStatus, RoomClient, random_id};
use vibe_protocol::quality::{Priority, QualitySettings};
use vibe_protocol::room::{CaptureSource, RoomState, ScreenStartRequest, ScreenState};
use vibe_protocol::signaling::{PeerAddress, Signal, SignalBody};
use vibe_protocol::{AppError, ConnectionId, ErrorCode, ParticipantId, SessionId};

const STREAM_ID: &str = "screen";
/// How often a picture that does not change is sent again.
const STILL: Duration = Duration::from_millis(200);
/// How long a new source may take to deliver its first picture, and a running one to change.
const PATIENCE: Duration = Duration::from_secs(3);

/// Enough for a sharp picture at once, and little enough for a slow line to recover from.
fn start_bitrate(max: Option<u64>) -> u64 {
    max.map_or(u64::MAX, |max| max * 6 / 10).min(2_500_000)
}

/// What is being shared. The capture is dropped when the share ends, however it ends.
pub struct Share {
    pub source: CaptureSource,
    pub video: VideoFeed,
    pub sound: Option<AudioFeed>,
    pub quality: QualitySettings,
    pub capture: Box<dyn Screen>,
}

impl Share {
    fn sounds(&self) -> bool {
        self.sound
            .as_ref()
            .is_some_and(|feed| feed.track().enabled())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareEnd {
    /// By this person.
    Stopped,
    /// The window was closed, or sharing was stopped from the system's own menu.
    CaptureEnded,
    /// By the room: somebody took over, the mode changed, or the session was lost.
    Room,
}

/// How the share arrives at somebody.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reception {
    Connecting,
    Watching,
    /// It worked, was interrupted, and is being repaired.
    Reconnecting,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Audience {
    pub id: ParticipantId,
    pub reception: Reception,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PresenterView {
    /// Everybody the share is sent to, in the room's order.
    pub audience: Vec<Audience>,
    /// Whether sound goes out.
    pub sound: bool,
    /// The settings that are in force. What really arrives also depends on the network.
    pub quality: QualitySettings,
    pub ended: Option<ShareEnd>,
}

impl PresenterView {
    pub fn watching(&self) -> usize {
        let works = |a: &&Audience| a.reception == Reception::Watching;
        self.audience.iter().filter(works).count()
    }
}

type Reply = oneshot::Sender<Result<(), MediaError>>;

enum Command {
    Stop(ShareEnd),
    Sound(bool),
    Quality(QualitySettings, Reply),
    Replace(Box<Share>, Reply),
    Stats(oneshot::Sender<Vec<(ParticipantId, MediaStats)>>),
}

/// A running share. Dropping it stops the share and its capture.
pub struct Presenter {
    commands: mpsc::UnboundedSender<Command>,
    view: watch::Receiver<PresenterView>,
    readings: watch::Receiver<PerViewer>,
}

/// What goes out to each viewer.
type PerViewer = Vec<(ParticipantId, StreamStats)>;

impl Presenter {
    /// Tells the room first: when somebody else is presenting, nothing is sent.
    pub async fn start(
        engine: &Engine,
        client: &RoomClient,
        share: Share,
    ) -> Result<Self, MediaError> {
        let events = client.subscribe();
        let told = Told::of(&share);
        let request = ScreenStartRequest {
            source: told.source,
            audio: told.audio,
            quality: told.quality,
        };
        let payload = serde_json::to_value(request).unwrap_or_default();
        let screen: ScreenState = client.request("screen:start", payload).await?;
        let session = screen.session_id.ok_or(MediaError::Ended)?;
        let (commands, queue) = mpsc::unbounded_channel();
        let (state, view) = watch::channel(PresenterView {
            sound: told.audio,
            quality: told.quality,
            ..Default::default()
        });
        let (measured, readings) = watch::channel(Vec::new());
        let (peer_events, incoming) = mpsc::unbounded_channel();
        let worker = Worker {
            engine: engine.clone(),
            client: client.clone(),
            session,
            share,
            ice: IceCache::new(engine),
            viewers: HashMap::new(),
            peer_events,
            told,
            telling: None,
            state,
            measured,
        };
        tokio::spawn(worker.run(events, incoming, queue));
        Ok(Self {
            commands,
            view,
            readings,
        })
    }

    pub fn view(&self) -> watch::Receiver<PresenterView> {
        self.view.clone()
    }

    /// Ends the share. The capture has stopped when `ended` appears in the view.
    pub fn stop(&self, reason: ShareEnd) {
        let _ = self.commands.send(Command::Stop(reason));
    }

    /// Sends silence instead of the shared sound.
    pub fn set_sound(&self, on: bool) {
        let _ = self.commands.send(Command::Sound(on));
    }

    /// Changes the picture's size, speed, limits and codec while everybody goes on watching.
    /// When it fails, the settings before it stay in force.
    pub fn set_quality(
        &self,
        quality: QualitySettings,
    ) -> impl Future<Output = Result<(), MediaError>> + Send + use<> {
        let (tx, rx) = oneshot::channel();
        let _ = self.commands.send(Command::Quality(quality, tx));
        async move { rx.await.unwrap_or(Err(MediaError::Ended)) }
    }

    /// Shares something else over the same connections. The old source goes on until pictures
    /// come from the new one, and stays when that fails. The settings in force stay too, whatever
    /// `share` says.
    pub fn replace(
        &self,
        share: Share,
    ) -> impl Future<Output = Result<(), MediaError>> + Send + use<> {
        let commands = self.commands.clone();
        async move {
            let begun = async {
                while !share.video.has_begun() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            };
            if tokio::time::timeout(PATIENCE, begun).await.is_err() {
                return Err(CaptureError::NotFound.into());
            }
            let (tx, rx) = oneshot::channel();
            let _ = commands.send(Command::Replace(Box::new(share), tx));
            rx.await.unwrap_or(Err(MediaError::Ended))
        }
    }

    /// What goes out to each viewer, measured once a second.
    pub fn readings(&self) -> watch::Receiver<PerViewer> {
        self.readings.clone()
    }

    /// Everything that went out to each viewer so far.
    pub fn stats(&self) -> impl Future<Output = Vec<(ParticipantId, MediaStats)>> + Send + use<> {
        let (tx, rx) = oneshot::channel();
        let _ = self.commands.send(Command::Stats(tx));
        async move { rx.await.unwrap_or_default() }
    }
}

/// What the room knows about this share. Shown to the others.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Told {
    source: CaptureSource,
    audio: bool,
    quality: QualitySettings,
}

impl Told {
    fn of(share: &Share) -> Self {
        Self {
            source: share.source,
            audio: share.sounds(),
            quality: share.quality,
        }
    }
}

struct Watching {
    connection: ConnectionId,
    peer: Peer,
    video: RtpTransceiver,
    sound: RtpSender,
    reception: Reception,
    /// The picture size and settings that the encoder is set up for.
    applied: Option<((u32, u32), QualitySettings, usize)>,
    meter: Meter,
    network: LinkQuality,
    /// How much this share gives way to the call, from 0 to 5.
    pressure: usize,
}

impl Watching {
    fn send(&self, share: &Share, sound: &AudioFeed) -> Result<(), MediaError> {
        let video = share.video.track().into();
        self.video.sender().set_track(Some(video))?;
        Ok(self.sound.set_track(Some(sound.track().into()))?)
    }
}

struct Worker {
    engine: Engine,
    client: RoomClient,
    session: SessionId,
    share: Share,
    ice: IceCache,
    viewers: HashMap<ParticipantId, Watching>,
    peer_events: mpsc::UnboundedSender<(u64, PeerEvent)>,
    told: Told,
    /// What the room is being told, one thing at a time so that the last one counts.
    telling: Option<(Told, oneshot::Receiver<Result<(), AppError>>)>,
    state: watch::Sender<PresenterView>,
    measured: watch::Sender<PerViewer>,
}

impl Worker {
    async fn run(
        mut self,
        mut room: mpsc::UnboundedReceiver<ClientEvent>,
        mut incoming: mpsc::UnboundedReceiver<(u64, PeerEvent)>,
        mut commands: mpsc::UnboundedReceiver<Command>,
    ) {
        let mut ended = self.follow().await;
        let mut second = tokio::time::interval(MEASURING);
        let mut still = tokio::time::interval(STILL);
        while ended.is_none() {
            tokio::select! {
                event = room.recv() => match event {
                    None | Some(ClientEvent::Ended(_)) => ended = Some(ShareEnd::Room),
                    Some(ClientEvent::Room) => ended = self.follow().await,
                    Some(ClientEvent::Signal(signal)) => self.on_signal(signal).await,
                    Some(_) => {}
                },
                Some((id, event)) = incoming.recv() => self.on_peer(id, event),
                command = commands.recv() => match command {
                    None => ended = Some(ShareEnd::Stopped),
                    Some(Command::Stop(reason)) => ended = Some(reason),
                    Some(Command::Sound(on)) => self.set_sound(on),
                    Some(Command::Quality(quality, reply)) => {
                        let _ = reply.send(self.set_quality(quality).await);
                    }
                    Some(Command::Replace(share, reply)) => {
                        let _ = reply.send(self.replace(*share).await);
                    }
                    Some(Command::Stats(reply)) => {
                        let mut all = Vec::new();
                        for (id, viewer) in &self.viewers {
                            let stats = stats::read(viewer.peer.pc(), Direction::Outgoing).await;
                            all.push((id.clone(), stats));
                        }
                        let _ = reply.send(all);
                    }
                },
                answer = answered(&mut self.telling) => self.on_told(answer),
                _ = second.tick() => {
                    self.tell();
                    self.measure().await;
                }
                _ = still.tick() => {
                    self.share.video.repeat_after(STILL);
                    self.adjust();
                }
            }
        }
        self.finish(ended.unwrap_or(ShareEnd::Stopped)).await;
    }

    async fn finish(mut self, reason: ShareEnd) {
        for (id, viewer) in self.viewers.drain().collect::<Vec<_>>() {
            self.send(id, viewer.connection.clone(), SignalBody::Disconnect);
        }
        self.engine.balance().fall_silent(Side::Share);
        drop(self.share); // The capture stops here, before anything can go wrong on the network.
        self.state.send_replace(PresenterView {
            ended: Some(reason),
            ..Default::default()
        });
        if reason != ShareEnd::Room && self.client.status() == ConnectionStatus::Connected {
            let payload = json!({ "sessionId": self.session });
            if let Err(error) = self.client.request::<Value>("screen:stop", payload).await {
                tracing::debug!(code = ?error.code, "the room was not told that sharing stopped");
            }
        }
    }

    /// Keeps one connection per person who can watch. Ends when the room says the share is over.
    async fn follow(&mut self) -> Option<ShareEnd> {
        let Some(room) = self.client.room() else {
            return Some(ShareEnd::Room);
        };
        let ours = |session: &SessionId| *session == self.session;
        if !room
            .screen
            .live()
            .is_some_and(|(session, ..)| ours(session))
        {
            return Some(ShareEnd::Room);
        }
        let people = self.watching(&room);
        self.viewers.retain(|id, _| people.contains(id));
        for id in people {
            if !self.viewers.contains_key(&id) {
                self.connect(id).await;
            }
        }
        self.publish();
        None
    }

    fn watching(&self, room: &RoomState) -> Vec<ParticipantId> {
        let me = self.client.participant_id();
        let people = room.participants.iter();
        people
            .filter(|p| p.is_reachable() && Some(&p.id) != me.as_ref())
            .map(|p| p.id.clone())
            .collect()
    }

    async fn connect(&mut self, viewer: ParticipantId) {
        match self.offer().await {
            Ok(watching) => {
                self.viewers.insert(viewer, watching);
            }
            Err(error) => tracing::warn!(%error, "no connection to a viewer"),
        }
    }

    async fn offer(&mut self) -> Result<Watching, MediaError> {
        let encoding = encoding(&self.share.quality, self.share.video.size());
        let options = PeerOptions {
            polite: false,
            sound: Sound::Media,
            configuration: self.ice.get(&self.client).await,
            timing: self.engine.timing(),
            start_bitrate: Some(start_bitrate(encoding.max_bitrate)),
            before_answer: None,
        };
        let factory = self.engine.share();
        let peer = Peer::new(factory, options, self.peer_events.clone())?;
        let init = |encodings| RtpTransceiverInit {
            direction: RtpTransceiverDirection::SendOnly,
            stream_ids: vec![STREAM_ID.into()],
            send_encodings: encodings,
        };
        let video = peer
            .pc()
            .add_transceiver(self.share.video.track().into(), init(vec![encoding]))?;
        // The line for sound always exists, as in the web app, even when nothing is on it.
        let sound = match &self.share.sound {
            Some(feed) => peer
                .pc()
                .add_transceiver(feed.track().into(), init(Vec::new())),
            None => peer
                .pc()
                .add_transceiver_for_media(MediaType::Audio, init(Vec::new())),
        }?;
        codecs::prefer(factory, &video, self.share.quality.codec);
        Ok(Watching {
            connection: ConnectionId::parse(&random_id(9)).ok_or(MediaError::Ended)?,
            video,
            sound: sound.sender(),
            peer,
            reception: Reception::Connecting,
            applied: None,
            meter: Meter::default(),
            network: LinkQuality::new(Direction::Outgoing),
            pressure: 0,
        })
    }

    /// Sets up the encoders once connected, and again when the settings, the size of what is
    /// shared or the needs of the call change. What did not work is tried again.
    fn adjust(&mut self) {
        let size = self.share.video.size();
        let preference = match self.share.quality.priority {
            Priority::Motion => DegradationPreference::MaintainFramerate,
            Priority::Clarity => DegradationPreference::MaintainResolution,
            Priority::Balanced => DegradationPreference::Balanced,
        };
        for viewer in self.viewers.values_mut() {
            let wanted = Some((size, self.share.quality, viewer.pressure));
            if viewer.reception != Reception::Watching || viewer.applied == wanted {
                continue;
            }
            let (quality, sound_kbps) = self.share.quality.under_pressure(viewer.pressure);
            let plan = encoding(&quality, size);
            let mut video = viewer.video.sender().parameters();
            video.set_degradation_preference(preference);
            for encoding in &mut video.encodings {
                encoding.max_bitrate = plan.max_bitrate;
                encoding.max_framerate = plan.max_framerate;
                encoding.scale_resolution_down_by = plan.scale_resolution_down_by;
            }
            let mut sound = viewer.sound.parameters();
            for encoding in &mut sound.encodings {
                encoding.max_bitrate = Some(u64::from(sound_kbps) * 1_000);
                encoding.priority = SendPriority::High;
            }
            let done = viewer
                .video
                .sender()
                .set_parameters(video)
                .and_then(|()| viewer.sound.set_parameters(sound));
            match done {
                Ok(()) => viewer.applied = wanted,
                Err(error) => {
                    tracing::debug!(kind = ?error.error_type, "encoder limits not applied");
                }
            }
        }
    }

    async fn measure(&mut self) {
        let wanted = f64::from(self.share.quality.preset_id.preset().frame_rate);
        let mut all = Vec::new();
        for (id, viewer) in &mut self.viewers {
            let (pc, meter) = (viewer.peer.pc(), &mut viewer.meter);
            let now = meter.read_one(pc, Direction::Outgoing, Some(wanted)).await;
            if let Some(now) = now {
                viewer.network.observe(&now, None);
                all.push((id.clone(), now));
            }
        }
        self.measured.send_replace(all);
        self.give_way();
    }

    /// The call and this share take the same way to somebody, and voices come first. One slow
    /// viewer changes nothing for the others, and without a call the engine finds the right
    /// size by itself.
    fn give_way(&mut self) {
        let balance = self.engine.balance();
        let ours = self.viewers.iter();
        let ours = ours.map(|(id, viewer)| (id.clone(), viewer.network.level().min(5)));
        balance.say(Side::Share, ours.collect());
        let call = balance.hear(Side::Call);
        for (id, viewer) in &mut self.viewers {
            viewer.pressure = call.as_ref().map_or(0, |call| {
                let theirs = call.get(id).copied().unwrap_or(0);
                theirs.max(viewer.network.level().min(5))
            });
        }
        self.adjust();
    }

    fn set_sound(&mut self, on: bool) {
        if let Some(feed) = &self.share.sound {
            feed.track().set_enabled(on);
            self.changed();
        }
    }

    async fn set_quality(&mut self, quality: QualitySettings) -> Result<(), MediaError> {
        let before = std::mem::replace(&mut self.share.quality, quality);
        if before.preset_id != quality.preset_id
            && let Err(error) = reshape(self.share.capture.as_mut(), quality).await
        {
            self.share.quality = before;
            return Err(error);
        }
        if before.codec != quality.codec {
            for viewer in self.viewers.values() {
                // It counts from the next offer on. The others stay in it, so there is a picture
                // even for somebody whose computer lacks this one.
                codecs::prefer(self.engine.share(), &viewer.video, quality.codec);
                viewer.peer.renegotiate();
            }
        }
        self.adjust();
        self.changed();
        Ok(())
    }

    async fn replace(&mut self, mut share: Share) -> Result<(), MediaError> {
        let quality = self.share.quality;
        if share.quality.preset_id != quality.preset_id {
            // Changed while the person was choosing.
            reshape(share.capture.as_mut(), quality).await?;
        }
        share.quality = quality;
        // The engine cannot take a track away again. One that nothing feeds is as good.
        let silence = self.engine.share_sound();
        for viewer in self.viewers.values() {
            if let Err(error) = viewer.send(&share, share.sound.as_ref().unwrap_or(&silence)) {
                let before = self.share.sound.as_ref().unwrap_or(&silence);
                for viewer in self.viewers.values() {
                    if let Err(error) = viewer.send(&self.share, before) {
                        tracing::warn!(%error, "a viewer did not get the old source back");
                    }
                }
                return Err(error);
            }
        }
        self.share = share; // The old capture stops here.
        self.adjust();
        self.changed();
        Ok(())
    }

    /// After a change: says so here and to the room.
    fn changed(&mut self) {
        let (sound, quality) = (self.share.sounds(), self.share.quality);
        self.state.send_if_modified(|view| {
            let changed = (view.sound, view.quality) != (sound, quality);
            (view.sound, view.quality) = (sound, quality);
            changed
        });
        self.tell();
    }

    /// Tells the room how the share is now, if it does not know. Called again until it does.
    fn tell(&mut self) {
        let now = Told::of(&self.share);
        let connected = self.client.status() == ConnectionStatus::Connected;
        if self.telling.is_some() || self.told == now || !connected {
            return;
        }
        let mut payload = json!({
            "sessionId": self.session, "quality": now.quality, "audio": now.audio
        });
        if self.told.source != now.source {
            payload["source"] = json!(now.source);
        }
        let (tx, answer) = oneshot::channel();
        let client = self.client.clone();
        tokio::spawn(async move {
            let result = client.request::<Value>("screen:quality:update", payload);
            let _ = tx.send(result.await.map(|_| ()));
        });
        self.telling = Some((now, answer));
    }

    fn on_told(&mut self, (what, answer): (Told, Result<(), AppError>)) {
        if let Err(error) = answer {
            tracing::debug!(code = ?error.code, "the room was not told how the share is now");
            if error.code.is_transient() {
                return; // Again in a second.
            }
        }
        self.told = what;
        self.tell(); // It may have changed meanwhile.
    }

    fn send(&self, to: ParticipantId, connection_id: ConnectionId, body: SignalBody) {
        if self.client.status() == ConnectionStatus::Connected {
            self.client.send_signal(&Signal {
                session_id: self.session.clone(),
                connection_id,
                peer: PeerAddress::web(to),
                body,
            });
        }
    }

    async fn on_signal(&mut self, signal: Signal) {
        if signal.session_id != self.session {
            return;
        }
        let from = signal.peer.participant_id;
        let known = self.viewers.get(&from);
        let current = known.is_some_and(|v| v.connection == signal.connection_id);
        match signal.body {
            SignalBody::Restart if !current => {
                // The viewer has no connection that matches ours: it reloaded, or gave up.
                self.viewers.remove(&from);
                let room = self.client.room();
                if room.is_some_and(|room| self.watching(&room).contains(&from)) {
                    self.connect(from).await;
                }
                self.publish();
            }
            _ if !current => {}
            SignalBody::Disconnect => {
                self.viewers.remove(&from);
                self.publish();
            }
            body => {
                if let Some(viewer) = known {
                    viewer.peer.signal(body);
                }
            }
        }
    }

    fn on_peer(&mut self, id: u64, event: PeerEvent) {
        let found = self.viewers.iter_mut().find(|(_, v)| v.peer.id == id);
        let Some((participant, viewer)) = found else {
            return;
        };
        match event {
            PeerEvent::Signal(body) => {
                let (to, connection) = (participant.clone(), viewer.connection.clone());
                self.send(to, connection, body);
            }
            PeerEvent::State(state) => {
                viewer.reception = match state {
                    PeerConnectionState::Connected => Reception::Watching,
                    PeerConnectionState::Disconnected => Reception::Reconnecting,
                    PeerConnectionState::Failed | PeerConnectionState::Closed => Reception::Failed,
                    // A repair begins anew.
                    _ if viewer.applied.is_some() => Reception::Reconnecting,
                    _ => Reception::Connecting,
                };
                if viewer.reception == Reception::Watching {
                    viewer.applied = None;
                    self.adjust();
                }
                self.publish();
            }
            PeerEvent::Track(_) => {} // Viewers send nothing.
            PeerEvent::Channel(channel) => channel.close(),
        }
    }

    fn publish(&self) {
        let room = self.client.room();
        let people = room.iter().flat_map(|room| &room.participants);
        let audience: Vec<_> = people
            .filter_map(|person| {
                Some(Audience {
                    id: person.id.clone(),
                    reception: self.viewers.get(&person.id)?.reception,
                })
            })
            .collect();
        self.state.send_if_modified(|view| {
            let changed = view.audience != audience;
            view.audience = audience;
            changed
        });
    }
}

fn encoding(quality: &QualitySettings, (width, height): (u32, u32)) -> RtpEncodingParameters {
    let plan = quality.plan(width, height);
    RtpEncodingParameters {
        max_bitrate: Some(plan.max_bitrate_bps),
        max_framerate: Some(plan.max_framerate),
        scale_resolution_down_by: Some(plan.scale_down_by),
        ..Default::default()
    }
}

async fn reshape(capture: &mut dyn Screen, quality: QualitySettings) -> Result<(), MediaError> {
    let preset = quality.preset_id.preset();
    let reshaping = capture.reshape((preset.width, preset.height), preset.frame_rate);
    match tokio::time::timeout(PATIENCE, reshaping).await {
        Ok(result) => Ok(result?),
        Err(_) => Err(CaptureError::System("no answer".into()).into()),
    }
}

/// Never answers while nothing was asked.
async fn answered(
    telling: &mut Option<(Told, oneshot::Receiver<Result<(), AppError>>)>,
) -> (Told, Result<(), AppError>) {
    let Some((what, answer)) = telling else {
        return std::future::pending().await;
    };
    let (what, answer) = (*what, answer.await);
    *telling = None;
    let lost = |_| Err(ErrorCode::Disconnected.into());
    (what, answer.unwrap_or_else(lost))
}
