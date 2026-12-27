//! A Vibe room as seen by one participant: the Socket.IO connection, the session, the room
//! state and the chat. No interface and no media here.

mod chat;
mod clock;
mod config;
mod room;
mod socket;

pub use chat::ChatLog;
pub use config::{ConfigError, ServerConfig};
pub use room::{ClientEvent, ConnectionStatus, RoomClient};
pub use socket::{Socket, SocketConfig, SocketEvent};

/// A random base64url string, for connection ids.
pub fn random_id(bytes: usize) -> String {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let mut buffer = vec![0u8; bytes];
    // Without randomness there is no safe id to hand out.
    getrandom::fill(&mut buffer).expect("the operating system provides randomness");
    URL_SAFE_NO_PAD.encode(buffer)
}
