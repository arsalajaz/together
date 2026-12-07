import type { RoomPreview } from "@together/shared";
import type { ConnectionStatus } from "@together/socket-client";
import { create } from "zustand";

export type JoinPhase = "idle" | "resolving" | "needs-name" | "joining" | "joined" | "error";

interface ConnectionState {
  status: ConnectionStatus;
  phase: JoinPhase;
  roomId: string | null;
  participantId: string | null;
  error: { code: string | null; message: string } | null;
  /** The room as seen from its invitation page, before joining (null if unknown). */
  preview: RoomPreview | null;
  clockRttMs: number | null;
  clockOffsetMs: number;
  set: (patch: Partial<Omit<ConnectionState, "set" | "reset">>) => void;
  reset: () => void;
}

const initial = {
  status: "idle" as ConnectionStatus,
  phase: "idle" as JoinPhase,
  roomId: null,
  participantId: null,
  error: null,
  preview: null,
  clockRttMs: null,
  clockOffsetMs: 0,
};

/** Socket connection and room membership of this tab. */
export const useConnectionStore = create<ConnectionState>((set) => ({
  ...initial,
  set: (patch) => set(patch),
  reset: () => set(initial),
}));
