"use client";

import type { Participant } from "@vibe/shared";
import type { VibeClient } from "@vibe/socket-client";
import { createContext, useContext } from "react";
import { useShallow } from "zustand/react/shallow";
import { useCallStore } from "@/stores/call-store";
import { useConnectionStore } from "@/stores/connection-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { useScreenStore } from "@/stores/screen-store";

export const RoomClientContext = createContext<VibeClient | null>(null);

export function useRoomClient(): VibeClient {
  const client = useContext(RoomClientContext);
  if (!client) throw new Error("useRoomClient must be used inside a room");
  return client;
}

export function useMe(): Participant | null {
  const me = useConnectionStore((s) => s.participantId);
  return useParticipantStore((s) => s.participants.find((p) => p.id === me) ?? null);
}

export function useIsOwner(): boolean {
  const me = useConnectionStore((s) => s.participantId);
  return useRoomStore((s) => !!me && s.room?.ownerId === me);
}

/** Whether this participant may control playback / mode (host-only setting). */
export function useCanControl(): boolean {
  const isOwner = useIsOwner();
  const hostOnly = useRoomStore((s) => s.room?.settings.hostOnlyControls ?? false);
  return isOwner || !hostOnly;
}

/** Whether this person is the only one here: the room's first job is then to invite. */
export function useAlone(): boolean {
  return useParticipantStore((s) => s.participants.length <= 1);
}

/**
 * Whether the room is about the content right now: someone is sharing, this tab is presenting,
 * or this tab is in the call. The room then gets out of the way (no illustration, controls that
 * fade when idle, people panel closed unless opened).
 */
export function useFocusMode(): boolean {
  const inCall = useCallStore((s) => s.joined);
  const presenting = useScreenStore((s) => s.presenting || s.starting);
  const live = useRoomStore((s) => s.room?.mode === "screen" && s.room.screen.status === "live");
  return inCall || presenting || live;
}

/** Names of the other people here, connected first: "Sarah", "Sarah and Sam". */
export function useOtherNames(): string[] {
  const me = useConnectionStore((s) => s.participantId);
  return useParticipantStore(
    useShallow((s) =>
      s.participants
        .filter((p) => p.id !== me)
        .sort((a, b) => Number(b.status === "connected") - Number(a.status === "connected"))
        .map((p) => p.displayName),
    ),
  );
}
