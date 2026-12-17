import type { CallTransport } from "@vibe/shared";
import type { CallDiagnostics, CallPeerInfo } from "@vibe/webrtc";
import { create } from "zustand";
import type { StageItem } from "@/lib/call-layout";

interface CallStore {
  /** This tab is in the room's call. */
  joined: boolean;
  /** Asking for the microphone/camera or joining. */
  joining: boolean;
  /** The pre-join check (camera preview, microphone level) is open. */
  lobbyOpen: boolean;
  /** Microphone captured and unmuted. */
  microphoneOn: boolean;
  /** A microphone track exists (muted or not). */
  hasMicrophone: boolean;
  cameraOn: boolean;
  /** Background noise reduction is on (it applies whenever there is a microphone). */
  noiseReduction: boolean;
  /** Local camera and microphone for the self view (never persisted). */
  localStream: MediaStream | null;
  /** One entry per other call member. */
  peers: CallPeerInfo[];
  network: CallDiagnostics[];
  /** Peer to peer, or through LiveKit (the server picks it from the call's size). */
  transport: CallTransport;
  /** Participant ids of members currently speaking. */
  speaking: string[];
  /** The last other member who spoke: the spotlight follows them. */
  activeSpeaker: string | null;
  /** Shown big on the stage while it exists (lib/call-layout.ts). */
  pinned: StageItem | null;
  /** The floating tile is collapsed to a small label. */
  floatingMinimized: boolean;
  /** The call's picture-in-picture window (Document Picture-in-Picture), while open. */
  popout: Window | null;
  set: (patch: Partial<Omit<CallStore, "set">>) => void;
}

const idle = {
  joined: false,
  joining: false,
  lobbyOpen: false,
  microphoneOn: false,
  hasMicrophone: false,
  cameraOn: false,
  noiseReduction: false,
  localStream: null,
  peers: [],
  network: [],
  transport: "mesh",
  speaking: [],
  activeSpeaker: null,
  pinned: null,
  floatingMinimized: false,
  popout: null,
} satisfies Partial<CallStore>;

/** This tab's side of the room's call. MediaStreams live only in memory. */
export const useCallStore = create<CallStore>((set) => ({
  ...idle,
  set: (patch) => set(patch),
}));

export function resetCallStore(): void {
  useCallStore.getState().set(idle);
}
