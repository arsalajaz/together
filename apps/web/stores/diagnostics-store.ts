import type { StreamStats } from "@together/webrtc";
import { create } from "zustand";

interface DiagnosticsStore {
  /** Viewer: inbound stats of the received stream. */
  inbound: StreamStats | null;
  setInbound: (stats: StreamStats | null) => void;
}

/** Latest connection statistics (updated at most once per second). */
export const useDiagnosticsStore = create<DiagnosticsStore>((set) => ({
  inbound: null,
  setInbound: (inbound) => set({ inbound }),
}));
