use serde::{Deserialize, Serialize};

/// `ERROR_CODES` in `packages/shared/src/errors.ts`, plus `Unknown` for a newer server's codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    ValidationFailed,
    Unauthorized,
    Forbidden,
    RoomNotFound,
    RoomFull,
    RoomLocked,
    SessionInvalid,
    SessionExpired,
    SessionActive,
    PairingInvalid,
    AlreadyInRoom,
    NotInRoom,
    ParticipantNotFound,
    RateLimited,
    StaleRevision,
    DuplicateCommand,
    WrongMode,
    PresenterActive,
    NoActiveSession,
    CallFull,
    NotInCall,
    InvalidTarget,
    ProtocolMismatch,
    TurnUnavailable,
    LivekitUnavailable,
    RemovedFromRoom,
    Timeout,
    Disconnected,
    InternalError,
    #[serde(other)]
    Unknown,
}

impl ErrorCode {
    /// The session cannot be resumed after this: stop trying and tell the person.
    pub fn ends_session(self) -> bool {
        matches!(
            self,
            Self::SessionActive
                | Self::SessionInvalid
                | Self::SessionExpired
                | Self::RoomNotFound
                | Self::RemovedFromRoom
                | Self::Unauthorized
        )
    }

    /// Worth trying again: the request may never have been handled.
    pub fn is_transient(self) -> bool {
        matches!(
            self,
            Self::Disconnected | Self::Timeout | Self::RateLimited | Self::InternalError
        )
    }

    /// Plain words for the person using the app. The server's own text is written for the
    /// website ("reload the page"), so it is not shown.
    pub fn message(self) -> &'static str {
        match self {
            Self::ValidationFailed => "That didn’t work. Check what you entered and try again.",
            Self::Unauthorized => "You’re not in this room any more. Join again with the link.",
            Self::Forbidden => "You can’t do that right now.",
            Self::RoomNotFound => "This room has closed, or the link isn’t quite right.",
            Self::RoomFull => "This room is full.",
            Self::RoomLocked => "The host has locked this room.",
            Self::SessionInvalid | Self::SessionExpired => {
                "Your place in the room has expired. Join again with the link."
            }
            Self::SessionActive => "This session was opened somewhere else.",
            Self::PairingInvalid => "That code isn’t right, or it has run out. Get a new one.",
            Self::AlreadyInRoom => "You’re already in a room.",
            Self::NotInRoom => "Join a room first.",
            Self::ParticipantNotFound => "That person is no longer in the room.",
            Self::RateLimited => "That’s a lot at once. Wait a moment, then try again.",
            Self::StaleRevision | Self::DuplicateCommand => "The room changed in the meantime.",
            Self::WrongMode => {
                "This room is watching Netflix. Sharing works again once it switches back."
            }
            Self::PresenterActive => "Someone else is already sharing. Wait for them to stop.",
            Self::NoActiveSession => "Nobody is sharing right now.",
            Self::CallFull => "The call is full right now.",
            Self::NotInCall => "Join the call first.",
            Self::InvalidTarget => "That person can’t be reached right now.",
            Self::ProtocolMismatch => {
                "This version of Vibe doesn’t match the server. Update the app to continue."
            }
            Self::TurnUnavailable => "Connection helpers aren’t set up on this server.",
            Self::LivekitUnavailable => "The call server isn’t available right now.",
            Self::RemovedFromRoom => "You were removed from the room.",
            Self::Timeout => "Vibe took too long to answer. Check your connection and try again.",
            Self::Disconnected => {
                "Vibe can’t be reached. Check your internet connection and try again."
            }
            Self::InternalError | Self::Unknown => "Something went wrong. Try again in a moment.",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{code:?}")]
pub struct AppError {
    pub code: ErrorCode,
    #[serde(default)]
    pub message: String,
}

impl AppError {
    /// What to show the person.
    pub fn user_message(&self) -> &'static str {
        self.code.message()
    }
}

impl From<ErrorCode> for AppError {
    fn from(code: ErrorCode) -> Self {
        Self {
            code,
            message: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_use_the_wire_names_and_tolerate_new_ones() {
        let parse = |s: &str| serde_json::from_str::<ErrorCode>(s).expect("parses");
        assert_eq!(parse("\"ROOM_NOT_FOUND\""), ErrorCode::RoomNotFound);
        assert_eq!(
            parse("\"LIVEKIT_UNAVAILABLE\""),
            ErrorCode::LivekitUnavailable
        );
        assert_eq!(parse("\"ADDED_LATER\""), ErrorCode::Unknown);
    }
}
