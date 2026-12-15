import { LIMITS, type ChatMessage } from "@vibe/shared";
import { create } from "zustand";

interface ChatStore {
  /** The room's chat, oldest first. Lives in this tab's memory (and the server's) only. */
  messages: ChatMessage[];
  /** Messages from others that arrived while the chat was closed. */
  unread: number;
  /**
   * Adds messages, ignoring ones already here (a sent message arrives twice: in the reply and in
   * the broadcast). Returns the messages that were new.
   */
  merge: (messages: ChatMessage[]) => ChatMessage[];
  markRead: () => void;
  addUnread: (count: number) => void;
}

/** The room's text chat. */
export const useChatStore = create<ChatStore>((set, get) => ({
  messages: [],
  unread: 0,
  merge: (incoming) => {
    const known = new Set(get().messages.map((m) => m.id));
    const added = incoming.filter((m) => !known.has(m.id));
    if (added.length === 0) return [];
    const messages = [...get().messages, ...added]
      .sort((a, b) => a.sentAt - b.sentAt)
      .slice(-LIMITS.chatHistoryMax);
    set({ messages });
    return added;
  },
  markRead: () => set({ unread: 0 }),
  addUnread: (count) => set((s) => ({ unread: s.unread + count })),
}));

export function resetChatStore(): void {
  useChatStore.setState({ messages: [], unread: 0 });
}
