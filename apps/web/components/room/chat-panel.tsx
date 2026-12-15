"use client";

import { LIMITS, type ChatMessage } from "@vibe/shared";
import { Button } from "@vibe/ui/components/button";
import { Input } from "@vibe/ui/components/input";
import { Tooltip } from "@vibe/ui/components/tooltip";
import { cn } from "@vibe/ui/lib/utils";
import { MessageCircleIcon, SendHorizontalIcon, XIcon } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState, type FormEvent } from "react";
import { toast } from "sonner";
import { useRoomClient } from "@/hooks/use-room";
import { sendChatMessage } from "@/services/chat-service";
import { useChatStore } from "@/stores/chat-store";
import { useConnectionStore } from "@/stores/connection-store";
import { useRoomUiStore } from "@/stores/room-ui-store";
import { useScreenStore } from "@/stores/screen-store";

const PANEL_ID = "chat-panel";
/** Messages from the same person this close together share one name line. */
const GROUP_WITHIN_MS = 2 * 60_000;

const timeFormat = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });

export function useChatOpen(): boolean {
  const open = useRoomUiStore((s) => s.chatOpen);
  const theater = useScreenStore((s) => s.theater);
  return open && !theater;
}

/** Opens the chat from the header; shows how many messages came in while it was closed. */
export function ChatButton() {
  const open = useChatOpen();
  const setChatOpen = useRoomUiStore((s) => s.setChatOpen);
  const unread = useChatStore((s) => s.unread);
  const label = unread > 0 ? `Chat, ${unread} unread` : "Chat";
  return (
    <Tooltip content={open ? "Hide chat" : "Chat"}>
      <Button
        variant="ghost"
        size="icon-sm"
        className={cn("relative", open && "bg-foreground/[0.08]")}
        aria-label={label}
        aria-expanded={open}
        aria-controls={PANEL_ID}
        onClick={() => setChatOpen(!open)}
        data-testid="chat-toggle"
        data-unread={unread}
      >
        <MessageCircleIcon />
        {unread > 0 && (
          <span
            className="absolute -top-0.5 -right-0.5 flex h-4 min-w-4 items-center justify-center rounded-full bg-primary px-1 text-[10px] leading-none font-semibold text-primary-foreground"
            aria-hidden="true"
          >
            {unread > 9 ? "9+" : unread}
          </span>
        )}
      </Button>
    </Tooltip>
  );
}

/** The room's chat: a floating card in the people panel's place. Messages last as long as the room. */
export function ChatPanel() {
  const open = useChatOpen();
  const setChatOpen = useRoomUiStore((s) => s.setChatOpen);
  const markRead = useChatStore((s) => s.markRead);
  const ref = useRef<HTMLElement>(null);

  useEffect(() => {
    if (open) markRead();
  }, [open, markRead]);

  // Escape closes it while focus is inside, as for the people panel.
  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || !ref.current?.contains(document.activeElement)) return;
      setChatOpen(false);
      document.querySelector<HTMLElement>('[data-testid="chat-toggle"]')?.focus();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, setChatOpen]);

  if (!open) return null;
  return (
    <aside
      ref={ref}
      id={PANEL_ID}
      aria-label="Chat"
      className="glass absolute top-[4.75rem] right-3 z-30 flex h-[min(32rem,calc(100dvh-11rem))] w-[min(22rem,calc(100vw-1.5rem))] flex-col rounded-2xl duration-200 ease-out animate-in fade-in zoom-in-95 slide-in-from-top-1 sm:right-4"
      data-testid="chat-panel"
    >
      <div className="flex shrink-0 items-center justify-between px-4 pt-3 pb-2">
        <h2 className="text-sm font-semibold">Chat</h2>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Close chat"
          onClick={() => setChatOpen(false)}
        >
          <XIcon />
        </Button>
      </div>
      <MessageList />
      <Composer />
    </aside>
  );
}

function MessageList() {
  const messages = useChatStore((s) => s.messages);
  const me = useConnectionStore((s) => s.participantId);
  const ref = useRef<HTMLOListElement>(null);
  const pinnedToBottom = useRef(true);

  // Follow new messages, unless the reader scrolled up to read older ones.
  useLayoutEffect(() => {
    const list = ref.current;
    if (list && pinnedToBottom.current) list.scrollTop = list.scrollHeight;
  }, [messages]);

  if (messages.length === 0) {
    return (
      <p className="flex flex-1 items-center justify-center px-6 text-center text-sm text-muted-foreground">
        No messages yet. Messages stay while the room is open, and only for people in it.
      </p>
    );
  }
  return (
    <ol
      ref={ref}
      className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-4 pb-2"
      aria-live="polite"
      aria-label="Messages"
      onScroll={(event) => {
        const list = event.currentTarget;
        pinnedToBottom.current = list.scrollHeight - list.scrollTop - list.clientHeight < 24;
      }}
      data-testid="chat-messages"
    >
      {messages.map((message, index) => (
        <MessageItem
          key={message.id}
          message={message}
          mine={message.participantId === me}
          continued={continues(messages[index - 1], message)}
        />
      ))}
    </ol>
  );
}

function continues(previous: ChatMessage | undefined, message: ChatMessage): boolean {
  return (
    !!previous &&
    previous.participantId === message.participantId &&
    message.sentAt - previous.sentAt < GROUP_WITHIN_MS
  );
}

function MessageItem({
  message,
  mine,
  continued,
}: {
  message: ChatMessage;
  mine: boolean;
  continued: boolean;
}) {
  return (
    <li className={cn(!continued && "mt-2 first:mt-0")} data-testid="chat-message" data-mine={mine}>
      {!continued && (
        <div className="flex items-baseline gap-2">
          <span className={cn("truncate text-sm font-medium", mine && "text-primary")}>
            {mine ? "You" : message.displayName}
          </span>
          <time
            className="shrink-0 text-xs text-muted-foreground"
            dateTime={new Date(message.sentAt).toISOString()}
          >
            {timeFormat.format(message.sentAt)}
          </time>
        </div>
      )}
      <p className="text-sm break-words whitespace-pre-wrap" data-testid="chat-message-text">
        {message.text}
      </p>
    </li>
  );
}

function Composer() {
  const client = useRoomClient();
  const [text, setText] = useState("");
  const [sending, setSending] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => inputRef.current?.focus(), []);

  async function send(event: FormEvent) {
    event.preventDefault();
    const trimmed = text.trim();
    if (!trimmed || sending) return;
    setSending(true);
    try {
      await sendChatMessage(client, trimmed);
      setText("");
    } catch (error) {
      toast.error(error instanceof Error ? error.message : "Couldn’t send that message.");
    } finally {
      setSending(false);
      inputRef.current?.focus();
    }
  }

  return (
    <form
      className="flex shrink-0 items-center gap-2 border-t border-foreground/10 p-3"
      onSubmit={(event) => void send(event)}
    >
      <Input
        ref={inputRef}
        value={text}
        onChange={(event) => setText(event.target.value)}
        placeholder="Message everyone"
        maxLength={LIMITS.chatMessageMaxLength}
        aria-label="Message"
        autoComplete="off"
        enterKeyHint="send"
        data-testid="chat-input"
      />
      <Button
        type="submit"
        size="icon"
        aria-label="Send"
        disabled={sending || text.trim().length === 0}
        data-testid="chat-send"
      >
        <SendHorizontalIcon />
      </Button>
    </form>
  );
}
