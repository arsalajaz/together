//! A Socket.IO v5 client over WebSocket, as small as Vibe needs it.
//!
//! `rust_socketio` 0.6.0 was tried first against the real server (docs/DESKTOP.md): a lost
//! acknowledgement never times out there, and a refused handshake looks like a connection.
//!
//! Everything received is handled on one task, in order: an acknowledgement's handler runs
//! before the next event is read, so a state update that follows a join is never missed.

use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::tungstenite::{
    self, Message, client::IntoClientRequest, http::HeaderValue, protocol::WebSocketConfig,
};
use url::Url;
use vibe_protocol::{AppError, ErrorCode, PROTOCOL_VERSION, SOCKET_PATH};

const ACK_TIMEOUT: Duration = Duration::from_secs(8);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const RECONNECT_MIN: Duration = Duration::from_millis(500);
const RECONNECT_MAX: Duration = Duration::from_secs(5);
/// A full chat history is a few hundred kilobytes.
const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct SocketConfig {
    pub server_url: Url,
    /// Sent as `Origin`: the server only accepts its own web app's.
    pub origin: String,
    pub protocol_version: u32,
}

impl SocketConfig {
    pub fn new(server_url: Url, origin: String) -> Self {
        Self {
            server_url,
            origin,
            protocol_version: PROTOCOL_VERSION,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SocketEvent {
    Connected,
    /// The connection dropped, or an attempt failed. Another attempt follows.
    Reconnecting,
    /// The server ended the connection on purpose, or refused it for good. No more attempts.
    Closed(Option<ErrorCode>),
    Message {
        event: String,
        data: Value,
    },
}

type AckHandler = Box<dyn FnOnce(Result<Value, AppError>) + Send>;

enum Command {
    Request {
        event: &'static str,
        payload: Value,
        handler: AckHandler,
        late: bool,
    },
    /// Drops the current connection as a network failure would (tests).
    Interrupt,
    Close,
}

struct Pending {
    handler: Option<AckHandler>,
    deadline: Instant,
}

/// Handle to the connection task. Dropping it closes the connection.
pub struct Socket {
    commands: mpsc::UnboundedSender<Command>,
}

impl Socket {
    /// Connects, and keeps reconnecting until closed. `on_event` runs on the connection's task.
    pub fn connect(
        config: SocketConfig,
        on_event: impl FnMut(SocketEvent) + Send + 'static,
    ) -> Self {
        // Rustls panics on the first https connection unless a provider was chosen. Fails only if
        // there is one already, which is as good.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let (commands, receiver) = mpsc::unbounded_channel();
        tokio::spawn(run(config, receiver, Box::new(on_event)));
        Self { commands }
    }

    /// Sends an event. `handler` gets the acknowledged data, the server's error, or
    /// `Timeout`/`Disconnected`. It always runs, exactly once.
    pub fn request_with(
        &self,
        event: &'static str,
        payload: Value,
        handler: impl FnOnce(Result<Value, AppError>) + Send + 'static,
    ) {
        self.send(event, payload, Box::new(handler), false);
    }

    /// As `request_with`, but an acknowledgement that arrives after the timeout still reaches
    /// the handler instead of the timeout: `handler` runs when the outcome is known for certain.
    pub fn request_until_known(
        &self,
        event: &'static str,
        payload: Value,
        handler: impl FnOnce(Result<Value, AppError>) + Send + 'static,
    ) {
        self.send(event, payload, Box::new(handler), true);
    }

    fn send(&self, event: &'static str, payload: Value, handler: AckHandler, late: bool) {
        let command = Command::Request {
            event,
            payload,
            handler,
            late,
        };
        if let Err(mpsc::error::SendError(Command::Request { handler, .. })) =
            self.commands.send(command)
        {
            handler(Err(ErrorCode::Disconnected.into()));
        }
    }

    pub async fn request(&self, event: &'static str, payload: Value) -> Result<Value, AppError> {
        let (tx, rx) = oneshot::channel();
        self.request_with(event, payload, move |result| {
            let _ = tx.send(result);
        });
        rx.await
            .unwrap_or_else(|_| Err(ErrorCode::Disconnected.into()))
    }

    pub fn close(&self) {
        let _ = self.commands.send(Command::Close);
    }

    pub fn interrupt(&self) {
        let _ = self.commands.send(Command::Interrupt);
    }
}

enum End {
    /// Asked for by this side.
    Closed,
    /// The server said goodbye (`41`): evicted, removed, or the room closed.
    ByServer,
    Refused(String),
    Lost,
}

type OnEvent = Box<dyn FnMut(SocketEvent) + Send>;

async fn run(
    config: SocketConfig,
    mut commands: mpsc::UnboundedReceiver<Command>,
    mut on_event: OnEvent,
) {
    let mut failures = 0u32;
    loop {
        let end = session(&config, &mut commands, &mut on_event, &mut failures).await;
        let closed = match end {
            End::Closed => Some(None),
            End::ByServer => Some(None),
            End::Refused(reason) if reason == "PROTOCOL_MISMATCH" => {
                Some(Some(ErrorCode::ProtocolMismatch))
            }
            End::Refused(_) | End::Lost => None,
        };
        if let Some(code) = closed {
            on_event(SocketEvent::Closed(code));
            break;
        }
        on_event(SocketEvent::Reconnecting);
        failures = failures.saturating_add(1);
        if !wait_offline(backoff(failures), &mut commands).await {
            on_event(SocketEvent::Closed(None));
            break;
        }
    }
    // Requests still queued are answered, never dropped silently.
    commands.close();
    while let Some(command) = commands.recv().await {
        reject(command);
    }
}

fn reject(command: Command) {
    if let Command::Request { handler, .. } = command {
        handler(Err(ErrorCode::Disconnected.into()));
    }
}

/// Waits before the next attempt, failing requests meanwhile. False when asked to close.
async fn wait_offline(delay: Duration, commands: &mut mpsc::UnboundedReceiver<Command>) -> bool {
    let wake = sleep(delay);
    tokio::pin!(wake);
    loop {
        tokio::select! {
            () = &mut wake => return true,
            command = commands.recv() => match command {
                None | Some(Command::Close) => return false,
                Some(command) => reject(command),
            }
        }
    }
}

/// 0.5 s doubling to 5 s, plus or minus half, so clients of a restarted server spread out.
fn backoff(failures: u32) -> Duration {
    let base = RECONNECT_MIN
        .saturating_mul(1 << failures.saturating_sub(1).min(8))
        .min(RECONNECT_MAX);
    let mut byte = [128u8];
    let _ = getrandom::fill(&mut byte);
    base.mul_f64(0.5 + f64::from(byte[0]) / 255.0)
}

fn websocket_url(server: &Url) -> Option<Url> {
    let mut url = server.clone();
    let scheme = if server.scheme() == "https" {
        "wss"
    } else {
        "ws"
    };
    url.set_scheme(scheme).ok()?;
    url.set_path(SOCKET_PATH);
    url.set_query(Some("EIO=4&transport=websocket"));
    url.set_fragment(None);
    Some(url)
}

/// One connection, from the handshake to its end.
async fn session(
    config: &SocketConfig,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    on_event: &mut OnEvent,
    failures: &mut u32,
) -> End {
    let Some(request) = websocket_url(&config.server_url)
        .and_then(|url| url.as_str().into_client_request().ok())
        .and_then(|mut request| {
            let origin = HeaderValue::from_str(&config.origin).ok()?;
            request.headers_mut().insert("Origin", origin);
            Some(request)
        })
    else {
        return End::Refused("PROTOCOL_MISMATCH".into());
    };
    let limits = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE_BYTES));
    let connecting = tokio_tungstenite::connect_async_with_config(request, Some(limits), true);
    tokio::pin!(connecting);
    let give_up = sleep(HANDSHAKE_TIMEOUT);
    tokio::pin!(give_up);
    let stream = loop {
        tokio::select! {
            result = &mut connecting => match result {
                Ok((stream, _)) => break stream,
                Err(error) => {
                    tracing::debug!(kind = error_kind(&error), "socket did not connect");
                    return End::Lost;
                }
            },
            () = &mut give_up => return End::Lost,
            command = commands.recv() => match command {
                None | Some(Command::Close) => return End::Closed,
                Some(command) => reject(command),
            }
        }
    };
    let (mut sink, mut stream) = stream.split();

    let mut pending: HashMap<u64, Pending> = HashMap::new();
    let mut next_id = 0u64;
    let mut open = false;
    let mut silence = HANDSHAKE_TIMEOUT;
    let mut heard = Instant::now();
    let end = loop {
        let next_deadline = pending
            .values()
            .filter(|p| p.handler.is_some())
            .map(|p| p.deadline)
            .chain([heard + silence])
            .min()
            .unwrap_or_else(|| Instant::now() + silence);
        tokio::select! {
            frame = stream.next() => {
                heard = Instant::now();
                let text = match frame {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break End::Lost,
                    Some(Ok(_)) => continue,
                };
                match Packet::parse(text.as_str()) {
                    Packet::Open { silence: allowed } => {
                        silence = allowed;
                        let auth = serde_json::json!({ "protocolVersion": config.protocol_version });
                        if sink.send(Message::text(format!("40{auth}"))).await.is_err() {
                            break End::Lost;
                        }
                    }
                    Packet::Ping => {
                        if sink.send(Message::text("3")).await.is_err() {
                            break End::Lost;
                        }
                    }
                    Packet::Connected => {
                        open = true;
                        *failures = 0;
                        on_event(SocketEvent::Connected);
                    }
                    Packet::Refused(reason) => break End::Refused(reason),
                    Packet::Disconnected => break End::ByServer,
                    Packet::Event(event, data) => on_event(SocketEvent::Message { event, data }),
                    Packet::Ack(id, data) => {
                        if let Some(handler) = pending.remove(&id).and_then(|p| p.handler) {
                            handler(unwrap_ack(data));
                        }
                    }
                    Packet::EngineClosed => break End::Lost,
                    Packet::Other => {}
                }
            }
            command = commands.recv() => match command {
                None | Some(Command::Close) => {
                    let _ = timeout(Duration::from_millis(500), async {
                        let _ = sink.send(Message::text("41")).await;
                        let _ = sink.close().await;
                    }).await;
                    break End::Closed;
                }
                Some(Command::Interrupt) => break End::Lost,
                Some(command @ Command::Request { .. }) if !open => reject(command),
                Some(Command::Request { event, payload, handler, late }) => {
                    let id = next_id;
                    next_id += 1;
                    let packet = serde_json::json!([event, payload]);
                    let wait = if late { ACK_TIMEOUT * 4 } else { ACK_TIMEOUT };
                    pending.insert(id, Pending {
                        handler: Some(handler),
                        deadline: Instant::now() + wait,
                    });
                    if sink.send(Message::text(format!("42{id}{packet}"))).await.is_err() {
                        break End::Lost;
                    }
                }
            },
            () = tokio::time::sleep_until(next_deadline) => {
                let now = Instant::now();
                if now >= heard + silence {
                    // The server pings every 20 s. Nothing at all means the network is gone.
                    break End::Lost;
                }
                let expired: Vec<u64> =
                    pending.iter().filter(|(_, p)| now >= p.deadline).map(|(id, _)| *id).collect();
                for id in expired {
                    if let Some(handler) = pending.remove(&id).and_then(|p| p.handler) {
                        handler(Err(ErrorCode::Timeout.into()));
                    }
                }
            }
        }
    };
    for (_, entry) in pending.drain() {
        if let Some(handler) = entry.handler {
            handler(Err(ErrorCode::Disconnected.into()));
        }
    }
    end
}

/// What failed, without addresses.
fn error_kind(error: &tungstenite::Error) -> &'static str {
    match error {
        tungstenite::Error::Io(_) => "network",
        tungstenite::Error::Tls(_) => "tls",
        tungstenite::Error::Http(_) => "refused by the server",
        _ => "other",
    }
}

/// `{ ok: true, data }` or `{ ok: false, error }`.
fn unwrap_ack(data: Value) -> Result<Value, AppError> {
    let Value::Object(mut result) = data else {
        return Err(ErrorCode::InternalError.into());
    };
    match result.get("ok") {
        Some(Value::Bool(true)) => Ok(result.remove("data").unwrap_or(Value::Null)),
        Some(Value::Bool(false)) => Err(result
            .remove("error")
            .and_then(|error| serde_json::from_value(error).ok())
            .unwrap_or_else(|| ErrorCode::InternalError.into())),
        _ => Err(ErrorCode::InternalError.into()),
    }
}

#[derive(Debug, PartialEq)]
enum Packet {
    Open { silence: Duration },
    EngineClosed,
    Ping,
    Connected,
    Refused(String),
    Disconnected,
    Event(String, Value),
    Ack(u64, Value),
    Other,
}

impl Packet {
    fn parse(text: &str) -> Self {
        Self::try_parse(text).unwrap_or(Self::Other)
    }

    fn try_parse(text: &str) -> Option<Self> {
        let (engine, rest) = text.split_at_checked(1)?;
        Some(match engine {
            "0" => {
                let open: Value = serde_json::from_str(rest).ok()?;
                let ms = |key| open.get(key).and_then(Value::as_u64);
                let silence = ms("pingInterval")? + ms("pingTimeout")?;
                Self::Open {
                    silence: Duration::from_millis(silence.clamp(1_000, 300_000)),
                }
            }
            "1" => Self::EngineClosed,
            "2" => Self::Ping,
            "4" => {
                let (kind, rest) = rest.split_at_checked(1)?;
                match kind {
                    "0" => Self::Connected,
                    "1" => Self::Disconnected,
                    "4" => {
                        let error: Value = serde_json::from_str(rest).unwrap_or_default();
                        let message = error.get("message").and_then(Value::as_str);
                        Self::Refused(message.unwrap_or_default().to_owned())
                    }
                    "2" | "3" => {
                        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
                        let (id, body) = rest.split_at(digits);
                        let mut items = match serde_json::from_str(body).ok()? {
                            Value::Array(items) => items.into_iter(),
                            _ => return None,
                        };
                        if kind == "3" {
                            Self::Ack(id.parse().ok()?, items.next().unwrap_or_default())
                        } else {
                            let Some(Value::String(event)) = items.next() else {
                                return None;
                            };
                            Self::Event(event, items.next().unwrap_or_default())
                        }
                    }
                    _ => return None,
                }
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_every_packet_vibe_uses() {
        assert_eq!(
            Packet::parse(r#"0{"sid":"x","upgrades":[],"pingInterval":20000,"pingTimeout":20000}"#),
            Packet::Open {
                silence: Duration::from_secs(40)
            }
        );
        assert_eq!(Packet::parse("2"), Packet::Ping);
        assert_eq!(Packet::parse(r#"40{"sid":"y"}"#), Packet::Connected);
        assert_eq!(Packet::parse("41"), Packet::Disconnected);
        assert_eq!(
            Packet::parse(r#"44{"message":"PROTOCOL_MISMATCH"}"#),
            Packet::Refused("PROTOCOL_MISMATCH".into())
        );
        assert_eq!(
            Packet::parse(r#"42["room:state",{"revision":1}]"#),
            Packet::Event("room:state".into(), json!({ "revision": 1 }))
        );
        assert_eq!(
            Packet::parse(r#"4312[{"ok":true,"data":null}]"#),
            Packet::Ack(12, json!({ "ok": true, "data": null }))
        );
        for junk in ["", "4", "42", "42nonsense", "43[]", "é", "9", "42[1]"] {
            assert_eq!(Packet::parse(junk), Packet::Other, "{junk}");
        }
    }

    #[test]
    fn acknowledgements_become_results() {
        assert_eq!(unwrap_ack(json!({ "ok": true, "data": 1 })), Ok(json!(1)));
        let error = unwrap_ack(json!({
            "ok": false, "error": { "code": "ROOM_FULL", "message": "full" }
        }));
        assert_eq!(error.map_err(|e| e.code), Err(ErrorCode::RoomFull));
        assert!(unwrap_ack(json!("surprise")).is_err());
    }

    #[test]
    fn asks_for_the_path_without_a_trailing_slash() {
        let url = |s: &str| {
            websocket_url(&Url::parse(s).expect("valid"))
                .expect("url")
                .to_string()
        };
        assert_eq!(
            url("https://vibe.example/"),
            "wss://vibe.example/socket.io?EIO=4&transport=websocket"
        );
        assert!(url("http://localhost:4000").starts_with("ws://localhost:4000/socket.io?"));
    }

    #[test]
    fn waits_longer_after_each_failure_up_to_a_limit() {
        for (failures, base) in [(1, 0.5), (2, 1.0), (3, 2.0), (4, 4.0), (5, 5.0), (60, 5.0)] {
            let delay = backoff(failures).as_secs_f64();
            assert!(
                (base * 0.5..=base * 1.5).contains(&delay),
                "{failures}: {delay}"
            );
        }
    }
}
