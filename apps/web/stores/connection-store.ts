import type { ConnectionStatus } from "@together/socket-client";
import { create } from "zustand";

export type JoinPhase = "idle" | "resolving" | "needs-name" | "joining" | "joined" | "error";

interface ConnectionState {
  status: ConnectionStatus;
  phase: JoinPhase;
  roomId: string | null;
  participantId: string | null;
  error: { code: string | null; message: string } | null;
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
  clockRttMs: null,
  clockOffsetMs: 0,
};

/** Socket connection and room membership of this tab. */
export const useConnectionStore = create<ConnectionState>((set) => ({
  ...initial,
  set: (patch) => set(patch),
  reset: () => set(initial),
}));
