"use client";

import { Button } from "@together/ui/components/button";
import Link from "next/link";
import { Logo } from "@/components/logo";
import { useRoomClient } from "@/hooks/use-room";
import { enterRoom } from "@/services/room-service";
import { roomSessions } from "@/services/session-storage";
import { useConnectionStore } from "@/stores/connection-store";

const TITLES: Record<string, string> = {
  ROOM_NOT_FOUND: "This room doesn’t exist anymore",
  ROOM_FULL: "This room is full",
  ROOM_LOCKED: "This room is locked",
  REMOVED_FROM_ROOM: "You were removed from the room",
  SESSION_ACTIVE: "Open in another tab",
  PROTOCOL_MISMATCH: "Please reload",
};

export function RoomError({ roomId }: { roomId: string }) {
  const client = useRoomClient();
  const error = useConnectionStore((s) => s.error);
  const code = error?.code ?? "";
  const title = TITLES[code] ?? "Couldn’t join the room";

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
    <main className="flex min-h-dvh items-center justify-center p-5">
      <div
        className="flex w-full max-w-sm flex-col gap-4 rounded-xl border bg-card p-6"
        data-testid="room-error"
        data-code={code}
      >
        <Logo />
        <h1 className="text-lg font-semibold">{title}</h1>
        <p className="text-sm text-muted-foreground">
          {code === "SESSION_ACTIVE"
            ? "You opened this room somewhere else. Continue here to move your session to this tab."
            : error?.message}
        </p>
        <div className="flex gap-2">
          {code === "SESSION_ACTIVE" ? (
            <Button onClick={() => void continueHere()}>Use here</Button>
          ) : code === "ROOM_LOCKED" || code === "ROOM_FULL" ? (
            <Button onClick={() => void enterRoom(client, roomId)}>Try again</Button>
          ) : null}
          <Button variant="secondary" asChild>
            <Link href="/">Back to start</Link>
          </Button>
        </div>
      </div>
    </main>
  );
}
