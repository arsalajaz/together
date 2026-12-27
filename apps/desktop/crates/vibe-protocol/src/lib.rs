//! The wire contract of a Vibe room: everything here mirrors `packages/shared`.
//!
//! Types that hold secrets (session tokens, SDP, ICE candidates, chat text) have `Debug`
//! implementations that never print them, so no log statement can leak one by accident.

pub mod chat;
pub mod error;
pub mod ids;
pub mod invite;
pub mod playback;
pub mod quality;
pub mod room;
pub mod signaling;

/// Version of the Socket.IO protocol (`PROTOCOL_VERSION`). A test checks it against the server.
pub const PROTOCOL_VERSION: u32 = 1;

/// Socket.IO path. No trailing slash: Next.js answers `/socket.io/` with a redirect, which a
/// WebSocket upgrade cannot follow (docs/DECISIONS.md, D26).
pub const SOCKET_PATH: &str = "/socket.io";

/// `LIMITS` in `packages/shared/src/constants.ts`.
pub mod limits {
    pub const DISPLAY_NAME_MAX: usize = 32;
    pub const CHAT_MESSAGE_MAX: usize = 500;
    pub const CHAT_HISTORY_MAX: usize = 100;
    pub const SDP_MAX: usize = 48_000;
    pub const ICE_CANDIDATE_MAX: usize = 2_048;
    pub const SOCKET_MAX_PAYLOAD_BYTES: usize = 96_000;
}

pub use error::{AppError, ErrorCode};
pub use ids::{ConnectionId, ParticipantId, RoomId, SessionId, SessionToken};

/// Control characters and bidi overrides, which the server rejects in names and messages.
fn is_forbidden_char(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Length as JavaScript counts it (UTF-16 code units), which is what the server enforces.
fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Trims and checks a display name with the server's rules.
pub fn validate_display_name(name: &str) -> Result<String, &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Enter your name.");
    }
    if js_len(name) > limits::DISPLAY_NAME_MAX {
        return Err("Use at most 32 characters.");
    }
    if name.chars().any(is_forbidden_char) {
        return Err("That name has characters that can’t be used.");
    }
    Ok(name.to_owned())
}

/// Trims and checks a chat message with the server's rules.
pub fn validate_chat_text(text: &str) -> Result<String, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Write a message.");
    }
    if js_len(text) > limits::CHAT_MESSAGE_MAX {
        return Err("Messages can have at most 500 characters.");
    }
    if text.chars().any(is_forbidden_char) {
        return Err("That message has characters that can’t be sent.");
    }
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_messages_follow_the_server_rules() {
        assert_eq!(validate_display_name("  Alice "), Ok("Alice".into()));
        assert!(validate_display_name("   ").is_err());
        assert!(validate_display_name(&"a".repeat(33)).is_err());
        assert!(validate_display_name("evil\u{202e}name").is_err());
        assert!(validate_chat_text("two\nlines").is_err());
        assert_eq!(
            validate_chat_text(&"a".repeat(500)).map(|t| t.len()),
            Ok(500)
        );
        // An emoji is two UTF-16 units: 250 fit, 251 do not.
        assert!(validate_chat_text(&"😀".repeat(250)).is_ok());
        assert!(validate_chat_text(&"😀".repeat(251)).is_err());
    }
}
