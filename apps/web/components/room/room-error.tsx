"use client";

import { Button } from "@vibe/ui/components/button";
import { RotateCwIcon } from "lucide-react";
import Link from "next/link";
import { LivingRoom } from "@/components/living-room";
import { Logo } from "@/components/logo";
import { useRoomClient } from "@/hooks/use-room";
import { enterRoom } from "@/services/room-service";
import { roomSessions } from "@/services/session-storage";
import { useConnectionStore } from "@/stores/connection-store";

interface ErrorCopy {
  title: string;
  /** Uses the host's name when known. */
  text: (host: string | null) => string;
}

const COPY: Record<string, ErrorCopy> = {
  ROOM_NOT_FOUND: {
    title: "This room has closed",
    text: () =>
      "Rooms close a little while after everyone leaves, or the link may be cut short. You can start a new one in a second.",
  },
  ROOM_FULL: {
    title: "This room is full",
    text: (host) =>
      `There’s no seat left right now. Ask ${host ?? "the host"} to make some room, then try again.`,
  },
  ROOM_LOCKED: {
    title: "This room is locked",
    text: (host) =>
      `${host ?? "The host"} has locked the door for now. Ask them to unlock it, then try again.`,
  },
  REMOVED_FROM_ROOM: {
    title: "You were removed from the room",
    text: () => "The host took you out of this room. You can start a room of your own.",
  },
  SESSION_ACTIVE: {
    title: "You’re already here in another tab",
    text: () => "This room is open in another tab or window. Continue here to move over.",
  },
  PROTOCOL_MISMATCH: {
    title: "Vibe was updated",
    text: () => "Reload the page to get the latest version, and you’ll be right back.",
  },
};

export function RoomError({ roomId }: { roomId: string }) {
  const client = useRoomClient();
  const error = useConnectionStore((s) => s.error);
  const host = useConnectionStore((s) => s.preview?.hostName ?? null);
  const code = error?.code ?? "";
  const copy = COPY[code];
  const title = copy?.title ?? "We couldn’t get you into the room";
  const text = copy?.text(host) ?? error?.message ?? "Something went wrong. Try again in a moment.";
  const hasAction = ["SESSION_ACTIVE", "ROOM_LOCKED", "ROOM_FULL", "PROTOCOL_MISMATCH"].includes(
    code,
  );

  async function continueHere() {
    const session = roomSessions.browser(roomId) ?? roomSessions.tab(roomId);
    useConnectionStore.getState().set({ phase: "resolving", error: null });
    if (session) {
      try {
        await client.resumeRoom(roomId, session.sessionToken, false);
        useConnectionStore.getState().set({ phase: "joined" });
        return;
      } catch {
        // Fall back to the normal entry flow.
      }
    }
    await enterRoom(client, roomId);
  }

  return (
    <main className="relative flex min-h-dvh flex-col items-center justify-end overflow-hidden p-5 sm:justify-center">
      <LivingRoom dim preload className="absolute inset-x-0 top-0 h-[60dvh] sm:h-[80dvh]" />
      <div
        className="glass relative flex w-full max-w-md flex-col gap-5 rounded-3xl p-6 duration-300 ease-out animate-in fade-in zoom-in-95 sm:mt-[18dvh] sm:p-8"
        data-testid="room-error"
        data-code={code}
      >
        <Logo />
        <div className="flex flex-col gap-2">
          <h1 className="font-display text-2xl font-bold">{title}</h1>
          <p className="text-muted-foreground">{text}</p>
        </div>
        <div className="flex flex-wrap gap-2">
          {code === "SESSION_ACTIVE" ? (
            <Button onClick={() => void continueHere()}>Use it here</Button>
          ) : code === "ROOM_LOCKED" || code === "ROOM_FULL" ? (
            <Button onClick={() => void enterRoom(client, roomId)} data-testid="room-error-retry">
              <RotateCwIcon /> Try again
            </Button>
          ) : code === "PROTOCOL_MISMATCH" ? (
            <Button onClick={() => window.location.reload()}>
              <RotateCwIcon /> Reload
            </Button>
          ) : null}
          <Button variant={hasAction ? "secondary" : "default"} asChild>
            <Link href="/">
              {code === "ROOM_NOT_FOUND" || code === "REMOVED_FROM_ROOM"
                ? "Start a new room"
                : "Back to start"}
            </Link>
          </Button>
        </div>
      </div>
    </main>
  );
}
