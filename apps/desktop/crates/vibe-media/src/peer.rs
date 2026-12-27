//! One peer connection and its negotiation, as `packages/webrtc/src/peer-session.ts` does it.
//!
//! All steps of a negotiation run on one task, one after another, so a candidate can never
//! overtake the description it belongs to. The engine's callbacks only put work in the queue.
//!
//! The impolite side offers and wins when both sides offer at once. The polite side only
//! answers: when something is wrong, it asks the other side to restart.

use crate::MediaError;
use crate::engine::Timing;
use crate::sdp;
use libwebrtc::data_channel::DataChannel;
use libwebrtc::ice_candidate::IceCandidate;
use libwebrtc::peer_connection::{
    AnswerOptions, BitrateSettings, IceGatheringState, OfferOptions, PeerConnection,
    PeerConnectionState, SignalingState, TrackEvent,
};
use libwebrtc::peer_connection_factory::{PeerConnectionFactory, RtcConfiguration};
use libwebrtc::session_description::{SdpType, SessionDescription};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::Instant;
use vibe_protocol::signaling::{Candidate, Description, SdpKind, SignalBody};

const MAX_RESTARTS: u32 = 5;
const RESTART_SPACING: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sound {
    /// Stereo, for a shared screen.
    Media,
    Voice,
}

pub(crate) enum PeerEvent {
    /// Send this to the other side.
    Signal(SignalBody),
    State(PeerConnectionState),
    Track(TrackEvent),
    /// The other side opened one.
    Channel(DataChannel),
}

/// Attaches the tracks that an answer should send, after the offer was applied.
pub(crate) type BeforeAnswer = Box<dyn FnMut(&PeerConnection) + Send>;

pub(crate) struct PeerOptions {
    pub polite: bool,
    pub sound: Sound,
    pub configuration: RtcConfiguration,
    pub timing: Timing,
    /// What to assume about the network until it was measured, in bit/s. Without it the engine
    /// begins with a tiny picture and takes many seconds to reach full size.
    pub start_bitrate: Option<u64>,
    pub before_answer: Option<BeforeAnswer>,
}

enum Command {
    Signal(SignalBody),
    /// Something changed that needs an offer. Counts up.
    Negotiate(u64),
    LocalCandidate(Option<Candidate>),
    State(PeerConnectionState),
}

impl Command {
    /// For the log: says what happened without addresses or descriptions.
    fn name(&self) -> String {
        match self {
            Self::Signal(SignalBody::Description(d)) => format!("got {:?}", d.kind),
            Self::Signal(SignalBody::Candidate(_)) => "got an address".into(),
            Self::Signal(body) => format!("got {body:?}"),
            Self::Negotiate(number) => format!("negotiation {number} needed"),
            Self::LocalCandidate(candidate) => match candidate {
                Some(_) => "found an address".into(),
                None => "found all addresses".into(),
            },
            Self::State(state) => format!("{state:?}"),
        }
    }
}

/// Dropping it closes the connection.
pub(crate) struct Peer {
    /// Tells its events apart from those of an earlier connection to the same person.
    pub id: u64,
    pc: PeerConnection,
    commands: UnboundedSender<Command>,
    requested: Arc<AtomicU64>,
}

impl Peer {
    pub fn new(
        factory: &PeerConnectionFactory,
        options: PeerOptions,
        events: UnboundedSender<(u64, PeerEvent)>,
    ) -> Result<Self, MediaError> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let pc = factory.create_peer_connection(options.configuration)?;
        if options.start_bitrate.is_some() {
            pc.set_bitrate(BitrateSettings {
                start_bitrate_bps: options.start_bitrate,
                ..Default::default()
            })?;
        }
        let (commands, queue) = unbounded_channel();
        let requested = Arc::new(AtomicU64::new(0));

        pc.on_negotiation_needed(Some(Box::new({
            let (commands, requested) = (commands.clone(), requested.clone());
            move |_| {
                let number = requested.fetch_add(1, Ordering::SeqCst) + 1;
                let _ = commands.send(Command::Negotiate(number));
            }
        })));
        pc.on_ice_candidate(Some(Box::new({
            let commands = commands.clone();
            move |candidate| {
                let _ = commands.send(Command::LocalCandidate(Some(Candidate {
                    candidate: candidate.candidate(),
                    sdp_mid: Some(candidate.sdp_mid()),
                    sdp_m_line_index: u32::try_from(candidate.sdp_mline_index()).ok(),
                    username_fragment: None,
                })));
            }
        })));
        pc.on_ice_gathering_state_change(Some(Box::new({
            let commands = commands.clone();
            move |state| {
                if state == IceGatheringState::Complete {
                    let _ = commands.send(Command::LocalCandidate(None));
                }
            }
        })));
        pc.on_connection_state_change(Some(Box::new({
            let commands = commands.clone();
            move |state| {
                let _ = commands.send(Command::State(state));
            }
        })));
        pc.on_track(Some(Box::new({
            let events = events.clone();
            move |event| {
                let _ = events.send((id, PeerEvent::Track(event)));
            }
        })));
        pc.on_data_channel(Some(Box::new({
            let events = events.clone();
            move |channel| {
                let _ = events.send((id, PeerEvent::Channel(channel)));
            }
        })));

        let requests = requested.clone();
        let negotiator = Negotiator {
            id,
            pc: pc.clone(),
            polite: options.polite,
            sound: options.sound,
            timing: options.timing,
            before_answer: options.before_answer,
            events,
            requested,
            offered: 0,
            offer_again: false,
            remote_set: false,
            early: Vec::new(),
            restarts: 0,
            last_restart: None,
            disconnected_at: None,
        };
        tokio::spawn(negotiator.run(queue));
        Ok(Self {
            id,
            pc,
            commands,
            requested: requests,
        })
    }

    pub fn pc(&self) -> &PeerConnection {
        &self.pc
    }

    /// Offers again, for a change that the engine does not ask for by itself: another codec.
    pub fn renegotiate(&self) {
        let number = self.requested.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = self.commands.send(Command::Negotiate(number));
    }

    /// Handles a message from the other side.
    pub fn signal(&self, body: SignalBody) {
        let _ = self.commands.send(Command::Signal(body));
    }

    pub fn configure(&self, configuration: RtcConfiguration) {
        if let Err(error) = self.pc.set_configuration(configuration) {
            tracing::debug!(kind = ?error.error_type, "connection servers not updated");
        }
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        // Callbacks hold the queue open: without them, the task ends with its connection.
        self.pc.on_negotiation_needed(None);
        self.pc.on_ice_candidate(None);
        self.pc.on_ice_gathering_state_change(None);
        self.pc.on_connection_state_change(None);
        self.pc.on_track(None);
        self.pc.on_data_channel(None);
        self.pc.close();
    }
}

struct Negotiator {
    id: u64,
    pc: PeerConnection,
    polite: bool,
    sound: Sound,
    timing: Timing,
    before_answer: Option<BeforeAnswer>,
    events: UnboundedSender<(u64, PeerEvent)>,
    requested: Arc<AtomicU64>,
    /// The last request that an offer has covered.
    offered: u64,
    offer_again: bool,
    remote_set: bool,
    /// Candidates that arrived before the description they belong to.
    early: Vec<Candidate>,
    restarts: u32,
    last_restart: Option<Instant>,
    disconnected_at: Option<Instant>,
}

impl Negotiator {
    async fn run(mut self, mut queue: UnboundedReceiver<Command>) {
        loop {
            let give_up = self.disconnected_at.map(|at| at + self.timing.disconnected);
            let interrupted_too_long = async {
                match give_up {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                command = queue.recv() => {
                    let Some(command) = command else { return };
                    if let Err(error) = self.handle(command).await {
                        // It was closed in the middle of something.
                        if self.pc.signaling_state() == SignalingState::Closed {
                            return;
                        }
                        tracing::warn!(polite = self.polite, %error, "signaling failed");
                    }
                }
                () = interrupted_too_long => {
                    self.disconnected_at = None;
                    self.recover();
                }
            }
        }
    }

    fn emit(&self, event: PeerEvent) {
        let _ = self.events.send((self.id, event));
    }

    async fn handle(&mut self, command: Command) -> Result<(), MediaError> {
        tracing::debug!(peer = self.id, polite = self.polite, "{}", command.name());
        match command {
            Command::Negotiate(number) => {
                if number > self.offered {
                    self.offer().await?;
                }
            }
            Command::LocalCandidate(candidate) => {
                self.emit(PeerEvent::Signal(SignalBody::Candidate(candidate)));
            }
            Command::Signal(SignalBody::Description(description)) => {
                self.describe(description).await?;
            }
            Command::Signal(SignalBody::Candidate(candidate)) => {
                if let Some(candidate) = candidate.filter(|c| !c.candidate.is_empty()) {
                    self.add_candidate(candidate).await;
                }
            }
            Command::Signal(SignalBody::Restart) => self.restart(),
            Command::Signal(SignalBody::Disconnect) => {}
            Command::State(state) => {
                self.disconnected_at = None;
                match state {
                    PeerConnectionState::Connected => {
                        self.restarts = 0;
                        self.last_restart = None;
                    }
                    PeerConnectionState::Disconnected => {
                        self.disconnected_at = Some(Instant::now());
                    }
                    PeerConnectionState::Failed => self.recover(),
                    _ => {}
                }
                self.emit(PeerEvent::State(state));
            }
        }
        Ok(())
    }

    async fn offer(&mut self) -> Result<(), MediaError> {
        if self.polite {
            return Ok(()); // The answers below already carry what this side sends.
        }
        if self.pc.signaling_state() != SignalingState::Stable {
            self.offer_again = true;
            return Ok(());
        }
        self.offer_again = false;
        self.offered = self.requested.load(Ordering::SeqCst);
        let options = OfferOptions {
            ice_restart: false, // Follows from `restart_ice()` where it is wanted.
            // Unset, or the engine stops receiving on the lines that should do both.
            offer_to_receive_audio: None,
            offer_to_receive_video: None,
        };
        let offer = self.pc.create_offer(options).await?;
        self.pc.set_local_description(offer.clone()).await?;
        let mut sdp = offer.to_string();
        if self.sound == Sound::Voice {
            sdp = sdp::ask_for_voice(&sdp);
        }
        self.emit(PeerEvent::Signal(SignalBody::Description(Description {
            kind: SdpKind::Offer,
            sdp,
        })));
        Ok(())
    }

    async fn describe(&mut self, description: Description) -> Result<(), MediaError> {
        let is_offer = description.kind == SdpKind::Offer;
        let state = self.pc.signaling_state();
        if is_offer && state != SignalingState::Stable {
            return Ok(()); // Both offered: ours counts.
        }
        if !is_offer && state != SignalingState::HaveLocalOffer {
            return Ok(()); // An answer to nothing: a late or repeated message.
        }
        let kind = if is_offer {
            SdpType::Offer
        } else {
            SdpType::Answer
        };
        let remote = SessionDescription::parse(&description.sdp, kind)
            .map_err(|_| MediaError::Rtc(libwebrtc::RtcErrorType::InvalidSdp))?;
        self.pc.set_remote_description(remote).await?;
        self.remote_set = true;
        for candidate in std::mem::take(&mut self.early) {
            self.add_candidate(candidate).await;
        }
        if is_offer {
            self.answer().await?;
        } else if self.offer_again {
            self.offer().await?;
        }
        Ok(())
    }

    async fn answer(&mut self) -> Result<(), MediaError> {
        if let Some(prepare) = &mut self.before_answer {
            prepare(&self.pc);
        }
        let mut answer = self.pc.create_answer(AnswerOptions::default()).await?;
        if self.sound == Sound::Media {
            let sdp = sdp::ask_for_stereo(&answer.to_string());
            answer = SessionDescription::parse(&sdp, SdpType::Answer)
                .map_err(|_| MediaError::Rtc(libwebrtc::RtcErrorType::InvalidSdp))?;
        }
        self.pc.set_local_description(answer.clone()).await?;
        let mut sdp = answer.to_string();
        if self.sound == Sound::Voice {
            sdp = sdp::ask_for_voice(&sdp);
        }
        self.emit(PeerEvent::Signal(SignalBody::Description(Description {
            kind: SdpKind::Answer,
            sdp,
        })));
        Ok(())
    }

    async fn add_candidate(&mut self, candidate: Candidate) {
        if !self.remote_set {
            self.early.push(candidate);
            return;
        }
        let mid = candidate.sdp_mid.unwrap_or_default();
        let index = candidate.sdp_m_line_index.unwrap_or(0);
        let index = i32::try_from(index).unwrap_or(0);
        let added = match IceCandidate::parse(&mid, index, &candidate.candidate) {
            Ok(candidate) => self.pc.add_ice_candidate(candidate).await.is_ok(),
            Err(_) => false,
        };
        if !added {
            // Usually from before a restart. The others still work.
            tracing::debug!("a remote address was not usable");
        }
    }

    fn restart(&mut self) {
        let recently = |at: Instant| at.elapsed() < RESTART_SPACING;
        if self.last_restart.is_some_and(recently) {
            return;
        }
        self.last_restart = Some(Instant::now());
        if self.polite {
            self.emit(PeerEvent::Signal(SignalBody::Restart));
        } else {
            self.pc.restart_ice(); // Asks for a new offer by itself.
        }
    }

    fn recover(&mut self) {
        if self.restarts < MAX_RESTARTS {
            self.restarts += 1;
            self.restart();
        }
    }
}
