import type { CaptureSource } from "@together/shared";
import type { PeerInfo, ViewerState } from "@together/webrtc";
import { create } from "zustand";

interface ScreenStore {
  /** Local capture while presenting from this tab (never persisted). */
  localStream: MediaStream | null;
  localSource: CaptureSource | null;
  presenting: boolean;
  starting: boolean;
  audioEnabled: boolean;
  hasAudio: boolean;
  /** Remote stream while viewing. */
  remoteStream: MediaStream | null;
  viewerState: ViewerState | null;
  theater: boolean;
  set: (patch: Partial<Omit<ScreenStore, "set">>) => void;
}

/** Screen-sharing state of this tab. MediaStreams live only in memory. */
export const useScreenStore = create<ScreenStore>((set) => ({
  localStream: null,
  localSource: null,
  presenting: false,
  starting: false,
  audioEnabled: true,
  hasAudio: false,
  remoteStream: null,
  viewerState: null,
  theater: false,
  set: (patch) => set(patch),
}));

interface PeerStore {
  /** Presenter side: one entry per viewer connection. */
  peers: PeerInfo[];
  setPeers: (peers: PeerInfo[]) => void;
}

/** Peer-connection states (no RTCPeerConnection objects are stored). */
export const usePeerStore = create<PeerStore>((set) => ({
  peers: [],
  setPeers: (peers) => set({ peers }),
}));
