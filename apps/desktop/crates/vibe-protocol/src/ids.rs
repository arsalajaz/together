use serde::{Deserialize, Serialize};
use std::fmt;

fn is_base64url(text: &str) -> bool {
    text.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

macro_rules! id {
    ($(#[$doc:meta])* $name:ident, $min:literal..=$max:literal) => {
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            pub fn parse(text: &str) -> Option<Self> {
                (($min..=$max).contains(&text.len()) && is_base64url(text))
                    .then(|| Self(text.to_owned()))
            }
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        impl TryFrom<String> for $name {
            type Error = &'static str;
            fn try_from(text: String) -> Result<Self, Self::Error> {
                Self::parse(&text).ok_or(concat!("invalid ", stringify!($name)))
            }
        }
        impl From<$name> for String {
            fn from(id: $name) -> Self {
                id.0
            }
        }
        /// Shortened, as in the server's logs: enough to tell two apart, not enough to use.
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}…", &self.0[..4])
            }
        }
    };
}

id!(
    /// 128 random bits. Whoever has it can join the room, so it is a secret in logs.
    RoomId,
    22..=22
);
id!(ParticipantId, 16..=16);
id!(
    /// Scopes signaling to one screen share or one call.
    SessionId,
    16..=16
);
id!(
    /// One peer connection inside a session. The offering side picks it.
    ConnectionId,
    8..=32
);

impl ConnectionId {
    /// Sent by an answering side that has no connection yet (`NO_CONNECTION_ID`).
    pub fn none() -> Self {
        Self("00000000".to_owned())
    }
}

/// Proves who this participant is. Memory only, and never printed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionToken(String);

impl SessionToken {
    pub fn new(token: String) -> Self {
        Self(token)
    }
}

impl fmt::Debug for SessionToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionToken(redacted)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_checked_and_never_printed_whole() {
        let id = RoomId::parse("abcdefghijklmnopqrst_-").expect("valid");
        assert_eq!(format!("{id:?}"), "abcd…");
        assert!(RoomId::parse("short").is_none());
        assert!(RoomId::parse("abcdefghijklmnopqrst!-").is_none());
        assert!(serde_json::from_str::<ParticipantId>("\"nope\"").is_err());
        assert!(!format!("{:?}", SessionToken::new("s3cret".into())).contains("s3cret"));
    }
}
