import type { ChatMessage } from "@vibe/shared";
import type { VibeClient } from "@vibe/socket-client";
import { resetChatStore, useChatStore } from "@/stores/chat-store";
import { useRoomUiStore } from "@/stores/room-ui-store";

const messageListeners = new Set<(message: ChatMessage) => void>();

/** Notified of each new message from someone else, as it arrives (not of the history). */
export function onChatMessage(listener: (message: ChatMessage) => void): () => void {
  messageListeners.add(listener);
  return () => messageListeners.delete(listener);
}

/**
 * Adds messages to the chat. `live`: they just arrived (not the history loaded on joining), so
 * the ones from others count as unread while the chat is closed, and are announced.
 */
function receive(client: VibeClient, messages: ChatMessage[], live: boolean): void {
  const added = useChatStore.getState().merge(messages);
  if (!live) return;
  const fromOthers = added.filter((m) => m.participantId !== client.participantId);
  if (fromOthers.length === 0) return;
  if (!useRoomUiStore.getState().chatOpen) useChatStore.getState().addUnread(fromOthers.length);
  fromOthers.forEach((message) => messageListeners.forEach((listener) => listener(message)));
}

/**
 * Keeps the chat in step with the room: new messages as they are sent, the history on joining,
 * and what was missed after a reconnect. Cleared when leaving the room.
 */
export function watchChat(client: VibeClient): () => void {
  let current: string | null = null;

  const load = (live: boolean) => {
    const roomId = client.session?.roomId;
    if (!roomId) return;
    client
      .request("chat:history", {})
      .then(({ messages }) => {
        if (client.session?.roomId === roomId) receive(client, messages, live);
      })
      .catch(() => undefined);
  };

  const follow = () => {
    const session = client.session;
    const key = session ? `${session.roomId}:${session.participantId}` : null;
    if (key === current) return;
    current = key;
    resetChatStore();
    if (key) load(false);
  };

  const offs = [
    client.onServer("chat:message", ({ message }) => {
      if (current) receive(client, [message], true);
    }),
    // A new room or identity starts a new chat; a token refresh changes nothing.
    client.on("session", follow),
    // Back after a network drop: fetch what was said meanwhile.
    client.on("resumed", () => load(true)),
  ];
  follow();
  return () => {
    offs.forEach((off) => off());
    resetChatStore();
  };
}

export async function sendChatMessage(client: VibeClient, text: string): Promise<void> {
  const message = await client.request("chat:send", { text });
  receive(client, [message], true);
}
