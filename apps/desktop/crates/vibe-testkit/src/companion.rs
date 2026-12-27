//! The Vibe extension in somebody's browser, as far as the server can tell.

use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::watch;
use vibe_client::{ServerConfig, Socket, SocketConfig, SocketEvent};
use vibe_protocol::room::SessionGrant;
use vibe_protocol::{AppError, ErrorCode};

const EXTENSION: &str = "chrome-extension://abcdefghijklmnopabcdefghijklmnop";

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Connecting,
    Connected,
    Gone,
}

/// Reports a player and presses its buttons, without a browser.
pub struct Companion {
    socket: Socket,
    state: watch::Receiver<State>,
}

impl Companion {
    pub async fn new(server: &ServerConfig) -> Self {
        Self::from(server, EXTENSION.into()).await
    }

    /// The same requests from a page of the web app, which has no business with a code.
    pub async fn from_the_website(server: &ServerConfig) -> Self {
        Self::from(server, server.origin()).await
    }

    async fn from(server: &ServerConfig, origin: String) -> Self {
        let (sender, mut state) = watch::channel(State::Connecting);
        let config = SocketConfig::new(server.server_url.clone(), origin);
        let socket = Socket::connect(config, move |event| {
            let next = match event {
                SocketEvent::Connected => State::Connected,
                SocketEvent::Closed(_) => State::Gone,
                SocketEvent::Reconnecting => State::Connecting,
                SocketEvent::Message { .. } => return,
            };
            sender.send_replace(next);
        });
        let connected = state.wait_for(|state| *state == State::Connected);
        tokio::time::timeout(Duration::from_secs(10), connected)
            .await
            .expect("the server answers")
            .expect("the server lets it in");
        Self { socket, state }
    }

    /// Types a code that the app shows.
    pub async fn pair(&self, code: &str) -> Result<SessionGrant, AppError> {
        let grant = self.ask("pairing:redeem", json!({ "code": code })).await?;
        serde_json::from_value(grant).map_err(|_| ErrorCode::Unknown.into())
    }

    pub async fn ask(&self, event: &'static str, payload: Value) -> Result<Value, AppError> {
        self.socket.request(event, payload).await
    }

    /// Says how the player is doing. `away`: how far it is from the room, in milliseconds.
    pub async fn plays(&self, title: &str, ready: bool, away: f64) -> Result<(), AppError> {
        let status = json!({
            "available": true, "ready": ready, "mediaId": "netflix:80000001", "title": title,
            "driftMs": away
        });
        self.ask("netflix:ready", status).await.map(|_| ())
    }

    /// The server ended the connection.
    pub fn is_gone(&self) -> bool {
        *self.state.borrow() == State::Gone
    }
}
