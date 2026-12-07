"use client";

import type { Participant } from "@together/shared";
import type { TogetherClient } from "@together/socket-client";
import { createContext, useContext } from "react";
import { useConnectionStore } from "@/stores/connection-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";

export const RoomClientContext = createContext<TogetherClient | null>(null);

export function useRoomClient(): TogetherClient {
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
