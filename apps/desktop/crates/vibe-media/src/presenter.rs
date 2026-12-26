//! Sharing this person's screen, as `PresenterSession` in `packages/webrtc` does it: one
//! capture, one track, and a connection to every viewer that this side offers.

use crate::MediaError;
use crate::codecs;
use crate::engine::Engine;
use crate::feed::{AudioFeed, CaptureGuard, VideoFeed};
use crate::ice::IceCache;
use crate::peer::{Peer, PeerEvent, PeerOptions, Sound};
use crate::stats::{self, Direction, MediaStats};
use libwebrtc::MediaType;
use libwebrtc::peer_connection::PeerConnectionState;
use libwebrtc::rtp_parameters::{
    DegradationPreference, Priority as SendPriority, RtpEncodingParameters,
};
use libwebrtc::rtp_sender::RtpSender;
use libwebrtc::rtp_transceiver::{RtpTransceiverDirection, RtpTransceiverInit};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};
use vibe_client::{ClientEvent, ConnectionStatus, RoomClient, random_id};
use vibe_protocol::quality::{Priority, QualitySettings};
use vibe_protocol::room::{CaptureSource, RoomState, ScreenStartRequest, ScreenState};
use vibe_protocol::signaling::{PeerAddress, Signal, SignalBody};
use vibe_protocol::{ConnectionId, ParticipantId, SessionId};

/// Bitrate of a film's sound: stereo, and never the first to give way.
const SOUND_BITRATE: u64 = 192_000;
const STREAM_ID: &str = "screen";
/// How often a picture that does not change is sent again.
const STILL: Duration = Duration::from_millis(200);

/// Enough for a sharp picture at once, and little enough for a slow line to recover from.
fn start_bitrate(max: Option<u64>) -> u64 {
    max.map_or(u64::MAX, |max| max * 6 / 10).min(2_500_000)
}

/// What is being shared. The guard keeps the capture running and is dropped when the share ends,
/// however it ends.
pub struct Share {
    pub source: CaptureSource,
    pub video: VideoFeed,
    pub sound: Option<AudioFeed>,
    pub quality: QualitySettings,
    pub capture: CaptureGuard,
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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PresenterView {
    /// People who have a connection, and how many of them it works for.
    pub viewers: usize,
    pub connected: usize,
    pub sound: bool,
    pub ended: Option<ShareEnd>,
}

enum Command {
    Stop(ShareEnd),
    Sound(bool),
    Stats(oneshot::Sender<Vec<MediaStats>>),
}

/// A running share. Dropping it stops the share and its capture.
pub struct Presenter {
    commands: mpsc::UnboundedSender<Command>,
    view: watch::Receiver<PresenterView>,
}

impl Presenter {
    /// Tells the room first: when somebody else is presenting, nothing is sent.
    pub async fn start(
        engine: &Engine,
        client: &RoomClient,
        share: Share,
    ) -> Result<Self, MediaError> {
        let events = client.subscribe();
        let request = ScreenStartRequest {
            source: share.source,
            audio: share.sound.is_some(),
            quality: share.quality,
        };
        let payload = serde_json::to_value(request).unwrap_or_default();
        let screen: ScreenState = client.request("screen:start", payload).await?;
        let session = screen.session_id.ok_or(MediaError::Ended)?;
        let (commands, queue) = mpsc::unbounded_channel();
        let (state, view) = watch::channel(PresenterView {
            sound: share.sound.is_some(),
            ..Default::default()
        });
        let (peer_events, incoming) = mpsc::unbounded_channel();
        let worker = Worker {
            engine: engine.clone(),
            client: client.clone(),
            session,
            share,
            ice: IceCache::new(engine),
            viewers: HashMap::new(),
            peer_events,
            state,
        };
        tokio::spawn(worker.run(events, incoming, queue));
        Ok(Self { commands, view })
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

    /// One entry per viewer.
    pub async fn stats(&self) -> Vec<MediaStats> {
        let (tx, rx) = oneshot::channel();
        let _ = self.commands.send(Command::Stats(tx));
        rx.await.unwrap_or_default()
    }
}

struct Watching {
    connection: ConnectionId,
    peer: Peer,
    video: RtpSender,
    sound: RtpSender,
    connected: bool,
    /// The picture size that the encoder is set up for.
    applied: Option<(u32, u32)>,
}

struct Worker {
    engine: Engine,
    client: RoomClient,
    session: SessionId,
    share: Share,
    ice: IceCache,
    viewers: HashMap<ParticipantId, Watching>,
    peer_events: mpsc::UnboundedSender<(u64, PeerEvent)>,
    state: watch::Sender<PresenterView>,
}

impl Worker {
    async fn run(
        mut self,
        mut room: mpsc::UnboundedReceiver<ClientEvent>,
        mut incoming: mpsc::UnboundedReceiver<(u64, PeerEvent)>,
        mut commands: mpsc::UnboundedReceiver<Command>,
    ) {
        let mut ended = self.follow().await;
        let mut second = tokio::time::interval(Duration::from_secs(1));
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
                    Some(Command::Sound(on)) => self.set_sound(on).await,
                    Some(Command::Stats(reply)) => {
                        let mut all = Vec::new();
                        for viewer in self.viewers.values() {
                            all.push(stats::read(viewer.peer.pc(), Direction::Outgoing).await);
                        }
                        let _ = reply.send(all);
                    }
                },
                _ = second.tick() => self.adjust(),
                _ = still.tick() => self.share.video.repeat_after(STILL),
            }
        }
        self.finish(ended.unwrap_or(ShareEnd::Stopped)).await;
    }

    async fn finish(mut self, reason: ShareEnd) {
        for (id, viewer) in self.viewers.drain().collect::<Vec<_>>() {
            self.send(id, viewer.connection.clone(), SignalBody::Disconnect);
        }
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
        let encoding = self.encoding(self.share.video.size());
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
            video: video.sender(),
            sound: sound.sender(),
            peer,
            connected: false,
            applied: None,
        })
    }

    fn encoding(&self, (width, height): (u32, u32)) -> RtpEncodingParameters {
        let plan = self.share.quality.plan(width, height);
        RtpEncodingParameters {
            max_bitrate: Some(plan.max_bitrate_bps),
            max_framerate: Some(plan.max_framerate),
            scale_resolution_down_by: Some(plan.scale_down_by),
            ..Default::default()
        }
    }

    /// Sets up the encoders once connected, and again when the shared window changes its size.
    fn adjust(&mut self) {
        let size = self.share.video.size();
        let plan = self.encoding(size);
        let preference = match self.share.quality.priority {
            Priority::Motion => DegradationPreference::MaintainFramerate,
            Priority::Clarity => DegradationPreference::MaintainResolution,
            Priority::Balanced => DegradationPreference::Balanced,
        };
        for viewer in self.viewers.values_mut() {
            if !viewer.connected || viewer.applied == Some(size) {
                continue;
            }
            let mut video = viewer.video.parameters();
            video.set_degradation_preference(preference);
            for encoding in &mut video.encodings {
                encoding.max_bitrate = plan.max_bitrate;
                encoding.max_framerate = plan.max_framerate;
                encoding.scale_resolution_down_by = plan.scale_resolution_down_by;
            }
            let mut sound = viewer.sound.parameters();
            for encoding in &mut sound.encodings {
                encoding.max_bitrate = Some(SOUND_BITRATE);
                encoding.priority = SendPriority::High;
            }
            let done = viewer
                .video
                .set_parameters(video)
                .and_then(|()| viewer.sound.set_parameters(sound));
            match done {
                Ok(()) => viewer.applied = Some(size),
                Err(error) => {
                    tracing::debug!(kind = ?error.error_type, "encoder limits not applied");
                }
            }
        }
    }

    async fn set_sound(&mut self, on: bool) {
        let Some(feed) = &self.share.sound else {
            return;
        };
        feed.track().set_enabled(on);
        self.state.send_modify(|view| view.sound = on);
        let payload = json!({
            "sessionId": self.session, "quality": self.share.quality, "audio": on
        });
        let update = self
            .client
            .request::<Value>("screen:quality:update", payload);
        if let Err(error) = update.await {
            tracing::debug!(code = ?error.code, "the room was not told about the sound");
        }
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
                viewer.connected = state == PeerConnectionState::Connected;
                if viewer.connected {
                    viewer.applied = None;
                    self.adjust();
                }
                self.publish();
            }
            PeerEvent::Track(_) => {} // Viewers send nothing.
        }
    }

    fn publish(&self) {
        let (viewers, connected) = (
            self.viewers.len(),
            self.viewers.values().filter(|v| v.connected).count(),
        );
        self.state.send_if_modified(|view| {
            let changed = (view.viewers, view.connected) != (viewers, connected);
            (view.viewers, view.connected) = (viewers, connected);
            changed
        });
    }
}
