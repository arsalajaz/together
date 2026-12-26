use crate::ids::ParticipantId;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub participant_id: ParticipantId,
    pub display_name: String,
    pub text: String,
    /// Server clock, in milliseconds.
    pub sent_at: u64,
}

/// Messages are never logged.
impl fmt::Debug for ChatMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChatMessage")
            .field("id", &self.id)
            .field("chars", &self.text.chars().count())
            .finish()
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatHistory {
    pub messages: Vec<ChatMessage>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatBroadcast {
    pub message: ChatMessage,
}
