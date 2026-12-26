use std::collections::HashSet;
use vibe_protocol::{chat::ChatMessage, limits::CHAT_HISTORY_MAX};

/// The room's messages. The same message can arrive three ways (history, the acknowledgement
/// of sending it, and the broadcast), in any order: it is kept once, by id.
#[derive(Debug, Clone, Default)]
pub struct ChatLog {
    messages: Vec<ChatMessage>,
    ids: HashSet<String>,
}

impl ChatLog {
    pub fn messages(&self) -> &[ChatMessage] {
        &self.messages
    }

    /// Adds what is new, in the order it was sent. Returns whether anything changed.
    pub fn merge(&mut self, incoming: impl IntoIterator<Item = ChatMessage>) -> bool {
        let before = self.messages.len();
        for message in incoming {
            if self.ids.insert(message.id.clone()) {
                self.messages.push(message);
            }
        }
        if self.messages.len() == before {
            return false;
        }
        // Stable: messages of the same millisecond stay in the order they arrived.
        self.messages.sort_by_key(|m| m.sent_at);
        let excess = self.messages.len().saturating_sub(CHAT_HISTORY_MAX);
        for old in self.messages.drain(..excess) {
            self.ids.remove(&old.id);
        }
        true
    }

    pub fn clear(&mut self) {
        self.messages.clear();
        self.ids.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vibe_protocol::ParticipantId;

    fn message(n: u64) -> ChatMessage {
        ChatMessage {
            id: format!("message-{n:04}"),
            participant_id: ParticipantId::parse("aaaaaaaaaaaaaaaa").expect("valid"),
            display_name: "Alice".into(),
            text: format!("{n}"),
            sent_at: n,
        }
    }

    #[test]
    fn history_acknowledgement_and_broadcast_count_once() {
        let mut log = ChatLog::default();
        assert!(log.merge([message(2)])); // broadcast
        assert!(!log.merge([message(2)])); // acknowledgement
        assert!(log.merge([message(1), message(2), message(3)])); // history, after a reconnect
        let texts: Vec<_> = log.messages().iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts, ["1", "2", "3"]);
    }

    #[test]
    fn keeps_as_many_as_the_server_does() {
        let mut log = ChatLog::default();
        log.merge((0..250).map(message));
        assert_eq!(log.messages().len(), CHAT_HISTORY_MAX);
        assert_eq!(log.messages()[0].sent_at, 150);
        // A message that was dropped for its age does not come back as a new one at the end.
        log.merge([message(0)]);
        assert_eq!(log.messages()[0].sent_at, 150);
    }
}
