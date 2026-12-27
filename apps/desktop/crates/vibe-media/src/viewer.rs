//! Watching somebody else's screen, as `ViewerSession` in `packages/webrtc` does it: the
//! presenter offers, this side answers, and asks again when nothing comes.

use crate::engine::Engine;
use crate::ice::IceCache;
use crate::meter::{MEASURING, Meter, StreamStats};
use crate::peer::{Peer, PeerEvent, PeerOptions, Sound};
use crate::sink::{AudioListener, Pump, VideoSink};
use crate::stats::{self, Direction, MediaStats};
use libwebrtc::media_stream_track::MediaStreamTrack;
use libwebrtc::peer_connection::PeerConnectionState;
use libwebrtc::prelude::RtcAudioTrack;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;
use vibe_client::{ClientEvent, ConnectionStatus, RoomClient};
use vibe_protocol::signaling::{PeerAddress, SdpKind, Signal, SignalBody};
use vibe_protocol::{ConnectionId, SessionId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewerPhase {
    /// The presenter has not called yet.
    Waiting,
    Connecting,
    Connected,
    /// It worked, was interrupted, and is being repaired.
    Reconnecting,
    Failed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ViewerView {
    pub phase: ViewerPhase,
    /// How loud the share is played: 0 is silent, and 1 is how it was sent.
    pub volume: f32,
}

enum Command {
    Volume(f32),
    Stats(oneshot::Sender<MediaStats>),
}

/// Watches one share. Dropping it stops: the connection closes and the picture is cleared.
pub struct Viewer {
    session: SessionId,
    commands: mpsc::UnboundedSender<Command>,
    view: watch::Receiver<ViewerView>,
    readings: watch::Receiver<Option<StreamStats>>,
}

impl Viewer {
    /// `presenter` and `session` come from the room's state. Sound plays by itself; a
    /// `listener` only hears it too.
    pub fn start(
        engine: &Engine,
        client: &RoomClient,
        session: SessionId,
        presenter: PeerAddress,
        sink: Arc<dyn VideoSink>,
        listener: Option<AudioListener>,
    ) -> Self {
        let (commands, queue) = mpsc::unbounded_channel();
        let (state, view) = watch::channel(ViewerView {
            phase: ViewerPhase::Waiting,
            volume: 1.0,
        });
        let (measured, readings) = watch::channel(None);
        let (peer_events, incoming) = mpsc::unbounded_channel();
        let worker = Worker {
            engine: engine.clone(),
            client: client.clone(),
            session: session.clone(),
            presenter,
            sink,
            listener,
            ice: IceCache::new(engine),
            peer_events,
            current: None,
            progress: Instant::now(),
            state,
            measured,
        };
        tokio::spawn(worker.run(client.subscribe(), incoming, queue));
        Self {
            session,
            commands,
            view,
            readings,
        }
    }

    pub fn session(&self) -> &SessionId {
        &self.session
    }

    pub fn view(&self) -> watch::Receiver<ViewerView> {
        self.view.clone()
    }

    /// Only the share, and not the voices of a call. Stays when the connection is made again.
    pub fn set_volume(&self, volume: f32) {
        let _ = self.commands.send(Command::Volume(volume.clamp(0.0, 1.0)));
    }

    /// What arrives, measured once a second. `None` without a connection.
    pub fn readings(&self) -> watch::Receiver<Option<StreamStats>> {
        self.readings.clone()
    }

    pub async fn stats(&self) -> MediaStats {
        let (tx, rx) = oneshot::channel();
        let _ = self.commands.send(Command::Stats(tx));
        rx.await.unwrap_or_default()
    }
}

/// One connection to the presenter, with what it delivers.
struct Current {
    connection: ConnectionId,
    peer: Peer,
    sound: Option<RtcAudioTrack>,
    pumps: Vec<Pump>,
    meter: Meter,
}

struct Worker {
    engine: Engine,
    client: RoomClient,
    session: SessionId,
    presenter: PeerAddress,
    sink: Arc<dyn VideoSink>,
    listener: Option<AudioListener>,
    ice: IceCache,
    peer_events: mpsc::UnboundedSender<(u64, PeerEvent)>,
    current: Option<Current>,
    /// When something last went forward.
    progress: Instant,
    state: watch::Sender<ViewerView>,
    measured: watch::Sender<Option<StreamStats>>,
}

impl Worker {
    async fn run(
        mut self,
        mut room: mpsc::UnboundedReceiver<ClientEvent>,
        mut incoming: mpsc::UnboundedReceiver<(u64, PeerEvent)>,
        mut commands: mpsc::UnboundedReceiver<Command>,
    ) {
        let _speakers = self.engine.open_audio();
        let mut health = tokio::time::interval(Duration::from_millis(250));
        let mut second = tokio::time::interval(MEASURING);
        loop {
            tokio::select! {
                event = room.recv() => match event {
                    None | Some(ClientEvent::Ended(_)) => break,
                    Some(ClientEvent::Room) if self.is_over() => break,
                    Some(ClientEvent::Signal(signal)) => self.on_signal(signal).await,
                    Some(ClientEvent::Resumed) if self.phase() != ViewerPhase::Connected => {
                        self.ask_for_connection();
                    }
                    Some(_) => {}
                },
                Some((id, event)) = incoming.recv() => self.on_peer(id, event),
                command = commands.recv() => match command {
                    None => break,
                    Some(Command::Volume(volume)) => self.set_volume(volume),
                    Some(Command::Stats(reply)) => {
                        let stats = match &self.current {
                            Some(current) => {
                                stats::read(current.peer.pc(), Direction::Incoming).await
                            }
                            None => MediaStats::default(),
                        };
                        let _ = reply.send(stats);
                    }
                },
                _ = health.tick() => self.check_health(),
                _ = second.tick() => self.measure().await,
            }
        }
        if let Some(current) = self.current.take() {
            self.send(current.connection.clone(), SignalBody::Disconnect);
        }
        self.sink.clear();
    }

    /// The room says that this share ended, or that another one took its place.
    fn is_over(&self) -> bool {
        self.client.room().is_none_or(|room| {
            room.screen
                .live()
                .is_none_or(|(session, ..)| *session != self.session)
        })
    }

    fn phase(&self) -> ViewerPhase {
        self.state.borrow().phase
    }

    fn set_phase(&self, phase: ViewerPhase) {
        self.state.send_if_modified(|view| {
            let changed = view.phase != phase;
            view.phase = phase;
            changed
        });
    }

    fn set_volume(&self, volume: f32) {
        self.state.send_modify(|view| view.volume = volume);
        if let Some(track) = self.current.as_ref().and_then(|c| c.sound.as_ref()) {
            track.set_volume(volume.into());
        }
    }

    async fn measure(&mut self) {
        let wanted = self.client.room().map(|room| {
            let quality = room.screen.quality.unwrap_or_default();
            f64::from(quality.preset_id.preset().frame_rate)
        });
        let now = match &mut self.current {
            Some(current) => {
                let (pc, meter) = (current.peer.pc(), &mut current.meter);
                meter.read_one(pc, Direction::Incoming, wanted).await
            }
            None => None,
        };
        self.measured.send_replace(now);
    }

    fn send(&self, connection_id: ConnectionId, body: SignalBody) {
        if self.client.status() == ConnectionStatus::Connected {
            self.client.send_signal(&Signal {
                session_id: self.session.clone(),
                connection_id,
                peer: self.presenter.clone(),
                body,
            });
        }
    }

    fn ask_for_connection(&mut self) {
        if self.client.status() != ConnectionStatus::Connected {
            return;
        }
        self.progress = Instant::now();
        let connection = self
            .current
            .as_ref()
            .map_or_else(ConnectionId::none, |c| c.connection.clone());
        self.send(connection, SignalBody::Restart);
    }

    async fn on_signal(&mut self, signal: Signal) {
        if signal.session_id != self.session || signal.peer != self.presenter {
            return; // From an earlier share, or somebody else.
        }
        let known = |c: &Current| c.connection == signal.connection_id;
        if !self.current.as_ref().is_some_and(known) {
            let is_offer =
                matches!(&signal.body, SignalBody::Description(d) if d.kind == SdpKind::Offer);
            if !is_offer {
                return; // About a connection that is gone.
            }
            self.current = None;
            self.connect(signal.connection_id.clone()).await;
        }
        if signal.body == SignalBody::Disconnect {
            self.current = None;
            self.sink.clear();
            self.progress = Instant::now();
            self.set_phase(ViewerPhase::Waiting);
        } else if let Some(current) = &self.current {
            current.peer.signal(signal.body);
        }
    }

    async fn connect(&mut self, connection: ConnectionId) {
        self.set_phase(ViewerPhase::Connecting);
        self.progress = Instant::now();
        let options = PeerOptions {
            polite: true,
            sound: Sound::Media,
            configuration: self.ice.get(&self.client).await,
            timing: self.engine.timing(),
            start_bitrate: None, // Sends nothing.
            before_answer: None,
        };
        match Peer::new(self.engine.main(), options, self.peer_events.clone()) {
            Ok(peer) => {
                self.current = Some(Current {
                    connection,
                    peer,
                    sound: None,
                    pumps: Vec::new(),
                    meter: Meter::default(),
                });
            }
            Err(error) => tracing::warn!(%error, "no connection to watch with"),
        }
    }

    fn on_peer(&mut self, id: u64, event: PeerEvent) {
        let volume = self.state.borrow().volume;
        let Some(current) = self.current.as_mut().filter(|c| c.peer.id == id) else {
            return; // A track or state of a connection that was replaced.
        };
        match event {
            PeerEvent::Signal(body) => {
                let connection = current.connection.clone();
                self.send(connection, body);
            }
            PeerEvent::Track(event) => match event.track {
                MediaStreamTrack::Video(track) => {
                    current.pumps.push(Pump::video(track, self.sink.clone()));
                }
                MediaStreamTrack::Audio(track) => {
                    track.set_volume(volume.into());
                    if let Some(listener) = &self.listener {
                        let pump = Pump::audio(track.clone(), 2, listener.clone());
                        current.pumps.push(pump);
                    }
                    current.sound = Some(track);
                }
            },
            PeerEvent::Channel(channel) => channel.close(), // A film needs none.
            PeerEvent::State(state) => match state {
                PeerConnectionState::Connected => {
                    self.progress = Instant::now();
                    self.set_phase(ViewerPhase::Connected);
                }
                PeerConnectionState::Disconnected => self.set_phase(ViewerPhase::Reconnecting),
                PeerConnectionState::Failed => self.set_phase(ViewerPhase::Failed),
                PeerConnectionState::New | PeerConnectionState::Connecting => {
                    if self.phase() != ViewerPhase::Reconnecting {
                        self.set_phase(ViewerPhase::Connecting);
                    }
                }
                PeerConnectionState::Closed => {}
            },
        }
    }

    fn check_health(&mut self) {
        let phase = self.phase();
        if phase == ViewerPhase::Connected {
            self.progress = Instant::now();
            return;
        }
        let timing = self.engine.timing();
        let limit = if phase == ViewerPhase::Waiting {
            timing.offer
        } else {
            timing.connect
        };
        if self.progress.elapsed() <= limit {
            return;
        }
        if matches!(phase, ViewerPhase::Failed | ViewerPhase::Reconnecting) {
            // Beyond repair: a new connection instead of another restart.
            self.current = None;
            self.set_phase(ViewerPhase::Reconnecting);
        }
        self.ask_for_connection();
    }
}
