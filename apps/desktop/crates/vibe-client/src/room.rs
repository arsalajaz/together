//! The participant's session: joining, resuming after a reconnect, and leaving.

use crate::chat::ChatLog;
use crate::clock::Clock;
use crate::config::ServerConfig;
use crate::socket::{Socket, SocketConfig, SocketEvent};
use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::AbortHandle;
use vibe_protocol::chat::{ChatBroadcast, ChatHistory, ChatMessage};
use vibe_protocol::playback::PlaybackState;
use vibe_protocol::room::{
    CallState, PlaybackStatus, RoomPreview, RoomState, ScreenState, SessionGrant, SessionRefresh,
};
use vibe_protocol::signaling::Signal;
use vibe_protocol::{AppError, ErrorCode, ParticipantId, RoomId, SessionToken, validate_chat_text};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const ENTER_TIMEOUT: Duration = Duration::from_secs(8);
const LEAVE_TIMEOUT: Duration = Duration::from_secs(2);
const RESUME_RETRY: Duration = Duration::from_secs(2);
const CLOCK_TIMEOUT: Duration = Duration::from_secs(5);
const CLOCK_BURST: Duration = Duration::from_millis(250);
const CLOCK_PAUSE: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionStatus {
    /// Not connected, and not trying to be.
    Idle,
    Connecting,
    /// Connected, and back in the room if there is one.
    Connected,
    Reconnecting,
}

#[derive(Debug, Clone)]
pub enum ClientEvent {
    Status(ConnectionStatus),
    /// The room changed: read it with [`RoomClient::room`]. Not sent along, because an event
    /// that waited in a queue would bring an old room, and with it wrong decisions.
    Room,
    Chat,
    Signal(Signal),
    /// A call member's wishes for the camera we send them (`call:quality`).
    CallQuality(Value),
    /// The way to the server was measured: see [`RoomClient::round_trip_ms`].
    Clock,
    /// Back in the same room, as the same participant, after a reconnect.
    Resumed,
    /// No longer in the room: left (`None`), or why the session ended.
    Ended(Option<ErrorCode>),
}

struct Session {
    room_id: RoomId,
    participant_id: ParticipantId,
    token: SessionToken,
    expires_at: u64,
}

struct State {
    socket: Option<Arc<Socket>>,
    /// Tells events of a socket that was replaced from those of the current one.
    socket_generation: u64,
    socket_open: bool,
    status: watch::Sender<ConnectionStatus>,
    /// Why the server refused the last connection for good.
    refused: Option<ErrorCode>,
    session: Option<Session>,
    /// Changes whenever the session or an attempt to enter a room stops counting.
    epoch: u64,
    room: Option<Arc<RoomState>>,
    chat: ChatLog,
    clock: Clock,
    /// Asks the server for the time now and then.
    timing: Option<AbortHandle>,
    subscribers: Vec<mpsc::UnboundedSender<ClientEvent>>,
}

impl State {
    fn emit(&mut self, event: ClientEvent) {
        self.subscribers.retain(|s| s.send(event.clone()).is_ok());
    }

    fn set_status(&mut self, status: ConnectionStatus) {
        if *self.status.borrow() != status {
            self.status.send_replace(status);
            self.emit(ClientEvent::Status(status));
        }
    }

    /// Forgets the room. Returns false when there was none.
    fn end_session(&mut self, reason: Option<ErrorCode>) -> bool {
        self.epoch += 1;
        self.room = None;
        self.chat.clear();
        if self.session.take().is_none() {
            return false;
        }
        self.emit(ClientEvent::Ended(reason));
        true
    }

    fn drop_socket(&mut self) -> Option<Arc<Socket>> {
        self.socket_generation += 1;
        self.socket_open = false;
        let socket = self.socket.take();
        self.set_status(ConnectionStatus::Idle);
        socket
    }

    fn update_room(&mut self, change: impl FnOnce(&mut RoomState)) {
        if let Some(room) = &mut self.room {
            change(Arc::make_mut(room));
            self.emit(ClientEvent::Room);
        }
    }
}

struct Inner {
    config: ServerConfig,
    protocol_version: u32,
    state: Mutex<State>,
    status: watch::Receiver<ConnectionStatus>,
}

/// One participant's connection to Vibe. Cheap to clone; all clones share the same session.
/// Needs a Tokio runtime.
#[derive(Clone)]
pub struct RoomClient {
    inner: Arc<Inner>,
}

impl RoomClient {
    pub fn new(config: ServerConfig) -> Self {
        Self::with_protocol_version(config, vibe_protocol::PROTOCOL_VERSION)
    }

    #[doc(hidden)]
    pub fn with_protocol_version(config: ServerConfig, protocol_version: u32) -> Self {
        let (sender, status) = watch::channel(ConnectionStatus::Idle);
        let state = State {
            socket: None,
            socket_generation: 0,
            socket_open: false,
            status: sender,
            refused: None,
            session: None,
            epoch: 0,
            room: None,
            chat: ChatLog::default(),
            clock: Clock::default(),
            timing: None,
            subscribers: Vec::new(),
        };
        Self {
            inner: Arc::new(Inner {
                config,
                protocol_version,
                state: Mutex::new(state),
                status,
            }),
        }
    }

    pub fn config(&self) -> &ServerConfig {
        &self.inner.config
    }

    /// Everything that happens from now on, in order. Nothing is skipped for a slow reader.
    pub fn subscribe(&self) -> mpsc::UnboundedReceiver<ClientEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.inner.state.lock().subscribers.push(tx);
        rx
    }

    pub fn status(&self) -> ConnectionStatus {
        *self.inner.status.borrow()
    }

    pub fn room(&self) -> Option<Arc<RoomState>> {
        self.inner.state.lock().room.clone()
    }

    pub fn participant_id(&self) -> Option<ParticipantId> {
        self.inner
            .state
            .lock()
            .session
            .as_ref()
            .map(|s| s.participant_id.clone())
    }

    pub fn chat(&self) -> Vec<ChatMessage> {
        self.inner.state.lock().chat.messages().to_vec()
    }

    /// The server's clock now, in milliseconds. Its expiry times are measured on it.
    pub fn server_now(&self) -> u64 {
        let offset = self.inner.state.lock().clock.offset();
        (now_ms() + offset).max(0.0) as u64
    }

    /// How long a message to the server and its answer take, in milliseconds.
    pub fn round_trip_ms(&self) -> Option<f64> {
        self.inner.state.lock().clock.round_trip()
    }

    /// The server's clock minus ours, in milliseconds.
    pub fn clock_offset_ms(&self) -> f64 {
        self.inner.state.lock().clock.offset()
    }

    // --- Entering and leaving -------------------------------------------------------------

    pub async fn preview(&self, room_id: &RoomId) -> Result<RoomPreview, AppError> {
        let socket = self.ready().await?;
        read(
            socket
                .request("room:preview", json!({ "roomId": room_id }))
                .await?,
        )
    }

    pub async fn create(&self, display_name: &str) -> Result<(), AppError> {
        self.enter(
            "room:create",
            json!({ "displayName": display_name, "client": "web" }),
        )
        .await
    }

    pub async fn join(&self, room_id: &RoomId, display_name: &str) -> Result<(), AppError> {
        let payload = json!({ "roomId": room_id, "displayName": display_name, "client": "web" });
        self.enter("room:join", payload).await
    }

    async fn enter(&self, event: &'static str, payload: Value) -> Result<(), AppError> {
        if self.inner.state.lock().session.is_some() {
            return Err(ErrorCode::AlreadyInRoom.into());
        }
        let socket = self.ready().await?;
        let epoch = {
            let mut state = self.inner.state.lock();
            state.epoch += 1;
            state.epoch
        };
        let (tx, rx) = oneshot::channel();
        let (client, leaving) = (self.clone(), socket.clone());
        // Runs on the socket's task, before any later event: the grant's state is in place when
        // the next `room:state` arrives.
        socket.request_until_known(event, payload, move |result| {
            let outcome = result.and_then(read::<SessionGrant>).and_then(|grant| {
                if client.adopt(grant, epoch, false) {
                    Ok(())
                } else {
                    // Given up on (timeout, or left meanwhile), but the server let us in after
                    // all: give the place back, or it would block a two-person room.
                    leaving.request_with("room:leave", json!({}), |_| {});
                    Err(ErrorCode::Timeout.into())
                }
            });
            let _ = tx.send(outcome);
        });
        match tokio::time::timeout(ENTER_TIMEOUT, rx).await {
            Ok(result) => result.unwrap_or_else(|_| Err(ErrorCode::Disconnected.into())),
            Err(_) => {
                let mut state = self.inner.state.lock();
                if state.epoch == epoch && state.session.is_some() {
                    return Ok(()); // The grant arrived at the very last moment.
                }
                state.epoch += 1;
                Err(ErrorCode::Timeout.into())
            }
        }
    }

    /// Leaves for good and forgets the session, whatever the network does. Returns once the
    /// server knows, or could not be told in time.
    pub async fn leave(&self) {
        let (socket, was_open) = {
            let mut state = self.inner.state.lock();
            state.end_session(None);
            let was_open = state.socket_open;
            (state.drop_socket(), was_open)
        };
        if let Some(socket) = socket {
            if was_open {
                let leave = socket.request("room:leave", json!({}));
                let _ = tokio::time::timeout(LEAVE_TIMEOUT, leave).await;
            }
            socket.close();
        }
    }

    // --- In the room ----------------------------------------------------------------------

    /// Sends a request as a member of the room.
    pub async fn request<T: DeserializeOwned>(
        &self,
        event: &'static str,
        payload: Value,
    ) -> Result<T, AppError> {
        let socket = {
            let state = self.inner.state.lock();
            if *state.status.borrow() != ConnectionStatus::Connected {
                return Err(ErrorCode::Disconnected.into());
            }
            state.socket.clone().ok_or(ErrorCode::Disconnected)?
        };
        read(socket.request(event, payload).await?)
    }

    /// Sends a signaling message, in call order. Best effort: recovery retries what is lost.
    pub fn send_signal(&self, signal: &Signal) {
        let socket = self.inner.state.lock().socket.clone();
        if let Some(socket) = socket {
            let event = signal.event();
            socket.request_with(event, signal.to_payload(), move |result| {
                if let Err(error) = result {
                    tracing::debug!(event, code = ?error.code, "signal not delivered");
                }
            });
        }
    }

    pub async fn send_chat(&self, text: &str) -> Result<(), AppError> {
        let text = validate_chat_text(text).map_err(|_| ErrorCode::ValidationFailed)?;
        let epoch = self.inner.state.lock().epoch;
        let message: ChatMessage = self.request("chat:send", json!({ "text": text })).await?;
        self.merge_chat(epoch, [message]);
        Ok(())
    }

    // --- Internals ------------------------------------------------------------------------

    /// The connected socket, connecting first if needed.
    async fn ready(&self) -> Result<Arc<Socket>, AppError> {
        let mut status = self.inner.status.clone();
        {
            let mut state = self.inner.state.lock();
            if state.socket.is_none() {
                self.open_socket(&mut state);
            }
        }
        let settled = |s: &ConnectionStatus| {
            matches!(s, ConnectionStatus::Connected | ConnectionStatus::Idle)
        };
        let waited = tokio::time::timeout(CONNECT_TIMEOUT, status.wait_for(settled)).await;
        let state = self.inner.state.lock();
        match (waited, &state.socket) {
            (Ok(Ok(_)), Some(socket)) if state.socket_open => Ok(socket.clone()),
            (Err(_), _) => Err(ErrorCode::Timeout.into()),
            _ => Err(state.refused.unwrap_or(ErrorCode::Disconnected).into()),
        }
    }

    fn open_socket(&self, state: &mut State) {
        state.refused = None;
        state.socket_generation += 1;
        state.set_status(ConnectionStatus::Connecting);
        let generation = state.socket_generation;
        let config = SocketConfig {
            server_url: self.inner.config.server_url.clone(),
            origin: self.inner.config.origin(),
            protocol_version: self.inner.protocol_version,
        };
        // Weak: the socket's task must not keep the client that owns it alive.
        let weak = Arc::downgrade(&self.inner);
        state.socket = Some(Arc::new(Socket::connect(config, move |event| {
            if let Some(inner) = Weak::upgrade(&weak) {
                RoomClient { inner }.on_socket(generation, event);
            }
        })));
    }

    fn on_socket(&self, generation: u64, event: SocketEvent) {
        let mut state = self.inner.state.lock();
        if state.socket_generation != generation {
            return; // From a connection that was replaced or closed.
        }
        match event {
            SocketEvent::Connected => {
                state.socket_open = true;
                if state.session.is_some() {
                    drop(state);
                    self.resume();
                } else {
                    state.set_status(ConnectionStatus::Connected);
                }
            }
            SocketEvent::Reconnecting => {
                state.socket_open = false;
                let status = if state.session.is_some() {
                    ConnectionStatus::Reconnecting
                } else {
                    ConnectionStatus::Connecting
                };
                state.set_status(status);
            }
            SocketEvent::Closed(code) => {
                state.refused = code;
                // `room:error` normally came first and ended the session with its own reason.
                state.end_session(Some(code.unwrap_or(ErrorCode::SessionInvalid)));
                state.drop_socket();
            }
            SocketEvent::Message { event, data } => Self::on_message(&mut state, &event, data),
        }
    }

    fn on_message(state: &mut State, event: &str, data: Value) {
        let Some(session) = &state.session else {
            return; // Between rooms: late events of the last one.
        };
        match event {
            "room:state" => {
                let Ok(room) = read::<RoomState>(data) else {
                    tracing::warn!("unreadable room state");
                    return;
                };
                let newest = state.room.as_ref().map_or(0, |r| r.revision);
                if room.id != session.room_id || room.revision < newest {
                    return;
                }
                state.room = Some(Arc::new(room));
                state.emit(ClientEvent::Room);
            }
            "screen:state" => {
                if let Some(screen) = field::<ScreenState>(&data, "screen") {
                    state.update_room(|room| room.screen = screen);
                }
            }
            "call:state" => {
                if let Some(call) = field::<CallState>(&data, "call") {
                    state.update_room(|room| room.call = call);
                }
            }
            "netflix:state" | "netflix:sync:response" => {
                if let Some(playback) = field::<PlaybackState>(&data, "state")
                    && let Some(room) = &state.room
                    && playback.revision >= room.playback.revision
                {
                    state.update_room(|room| room.playback = playback);
                }
            }
            // Sent by itself, because it changes far more often than the rest of the room.
            "participant:ready" => {
                let id = field::<ParticipantId>(&data, "participantId");
                let playback = field::<PlaybackStatus>(&data, "playback");
                if let (Some(id), Some(playback)) = (id, playback) {
                    state.update_room(|room| {
                        if let Some(person) = room.participants.iter_mut().find(|p| p.id == id) {
                            person.playback = playback;
                        }
                    });
                }
            }
            "chat:message" => {
                if let Ok(ChatBroadcast { message }) = read(data)
                    && state.chat.merge([message])
                {
                    state.emit(ClientEvent::Chat);
                }
            }
            "call:quality" => state.emit(ClientEvent::CallQuality(data)),
            "room:error" => {
                if let Ok(error) = read::<AppError>(data)
                    && error.code.ends_session()
                {
                    state.end_session(Some(error.code));
                }
            }
            _ => {
                if let Some(signal) = Signal::from_event(event, &data) {
                    state.emit(ClientEvent::Signal(signal));
                }
            }
        }
    }

    /// After a reconnect: take our place in the room again.
    fn resume(&self) {
        let (socket, payload, epoch) = {
            let state = self.inner.state.lock();
            let (Some(session), Some(socket)) = (&state.session, &state.socket) else {
                return;
            };
            let payload = json!({
                "roomId": session.room_id,
                "sessionToken": session.token,
                "client": "web",
                // Our own old connection may still look alive to the server: replace it.
                "exclusive": false,
            });
            (socket.clone(), payload, state.epoch)
        };
        let client = self.clone();
        socket.request_with("room:resume", payload, move |result| {
            match result.and_then(read::<SessionGrant>) {
                Ok(grant) => {
                    client.adopt(grant, epoch, true);
                }
                Err(error) if error.code.ends_session() => {
                    let mut state = client.inner.state.lock();
                    if state.epoch == epoch {
                        state.end_session(Some(error.code));
                        state.set_status(ConnectionStatus::Connected);
                    }
                }
                Err(_) => {
                    // Timeout or rate limit. After a disconnect, `Connected` resumes anyway.
                    tokio::spawn(async move {
                        tokio::time::sleep(RESUME_RETRY).await;
                        let again = {
                            let state = client.inner.state.lock();
                            state.epoch == epoch
                                && state.socket_open
                                && *state.status.borrow() == ConnectionStatus::Reconnecting
                        };
                        if again {
                            client.resume();
                        }
                    });
                }
            }
        });
    }

    /// Takes a grant's session and state. False when it no longer matters.
    fn adopt(&self, grant: SessionGrant, epoch: u64, resumed: bool) -> bool {
        {
            let mut state = self.inner.state.lock();
            if state.epoch != epoch {
                return false;
            }
            state.clock.begin(grant.state.server_time as f64, now_ms());
            let asking = tokio::spawn(keep_time(Arc::downgrade(&self.inner), epoch));
            if let Some(before) = state.timing.replace(asking.abort_handle()) {
                before.abort();
            }
            state.session = Some(Session {
                room_id: grant.room_id,
                participant_id: grant.participant_id,
                token: grant.session_token,
                expires_at: grant.session_expires_at,
            });
            state.room = Some(Arc::new(grant.state));
            state.set_status(ConnectionStatus::Connected);
            state.emit(ClientEvent::Room);
            if resumed {
                state.emit(ClientEvent::Resumed);
            }
        }
        let client = self.clone();
        tokio::spawn(async move {
            // What was said before we came, or while we were away.
            if let Ok(history) = client
                .request::<ChatHistory>("chat:history", json!({}))
                .await
            {
                client.merge_chat(epoch, history.messages);
            }
        });
        if !resumed {
            tokio::spawn(keep_fresh(Arc::downgrade(&self.inner), epoch));
        }
        true
    }

    fn merge_chat(&self, epoch: u64, messages: impl IntoIterator<Item = ChatMessage>) {
        let mut state = self.inner.state.lock();
        if state.epoch == epoch && state.chat.merge(messages) {
            state.emit(ClientEvent::Chat);
        }
    }

    /// Drops the connection the way a network failure does (tests).
    #[doc(hidden)]
    pub fn interrupt(&self) {
        if let Some(socket) = &self.inner.state.lock().socket {
            socket.interrupt();
        }
    }
}

/// Renews the session token well before it expires, for as long as the session lasts.
async fn keep_fresh(inner: Weak<Inner>, epoch: u64) {
    loop {
        let delay = {
            let Some(inner) = inner.upgrade() else { return };
            let client = RoomClient { inner };
            let now = client.server_now();
            let state = client.inner.state.lock();
            match &state.session {
                Some(session) if state.epoch == epoch => {
                    refresh_delay(session.expires_at.saturating_sub(now))
                }
                _ => return,
            }
        };
        tokio::time::sleep(delay).await;
        let Some(inner) = inner.upgrade() else { return };
        let client = RoomClient { inner };
        if let Ok(fresh) = client
            .request::<SessionRefresh>("session:refresh", json!({}))
            .await
        {
            let mut state = client.inner.state.lock();
            if state.epoch == epoch
                && let Some(session) = &mut state.session
            {
                session.token = fresh.session_token;
                session.expires_at = fresh.session_expires_at;
            }
        }
    }
}

/// Asks for the server's time: a few times right away, then now and then.
async fn keep_time(inner: Weak<Inner>, epoch: u64) {
    for asked in 0u32.. {
        let Some(inner) = inner.upgrade() else { return };
        let client = RoomClient { inner };
        if client.inner.state.lock().epoch != epoch {
            return;
        }
        let sent = now_ms();
        let answer = client.request::<Value>("clock:ping", json!({ "t0": sent }));
        if let Ok(Ok(answer)) = tokio::time::timeout(CLOCK_TIMEOUT, answer).await
            && let Some(server) = answer["serverTime"].as_f64()
        {
            let now = now_ms();
            let mut state = client.inner.state.lock();
            state.clock.sample(sent, server, now);
            state.emit(ClientEvent::Clock);
        }
        drop(client);
        tokio::time::sleep(if asked < 5 { CLOCK_BURST } else { CLOCK_PAUSE }).await;
    }
}

/// A third of what is left, between 30 s and 30 min.
fn refresh_delay(remaining_ms: u64) -> Duration {
    Duration::from_millis((remaining_ms / 3).clamp(30_000, 30 * 60_000))
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1_000.0)
}

fn read<T: DeserializeOwned>(data: Value) -> Result<T, AppError> {
    serde_json::from_value(data).map_err(|_| ErrorCode::InternalError.into())
}

fn field<T: DeserializeOwned>(data: &Value, name: &str) -> Option<T> {
    T::deserialize(data.get(name)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_renewed_well_before_they_expire() {
        assert_eq!(refresh_delay(4 * 3_600_000), Duration::from_secs(30 * 60));
        assert_eq!(refresh_delay(30 * 60_000), Duration::from_secs(10 * 60));
        assert_eq!(refresh_delay(0), Duration::from_secs(30));
    }
}
