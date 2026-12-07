import type {
  CallState,
  Participant,
  PlaybackState,
  RoomSettings,
  RoomState,
  ScreenState,
  ViewingMode,
} from "@together/shared";
import { create } from "zustand";

interface RoomMeta {
  id: string;
  ownerId: string | null;
  mode: ViewingMode;
  settings: RoomSettings;
  participantLimit: number;
  screen: ScreenState;
  call: CallState;
  createdAt: number;
  expiresAt: number | null;
  revision: number;
}

interface RoomStore {
  room: RoomMeta | null;
  setRoom: (room: RoomMeta | null) => void;
}

interface ParticipantStore {
  participants: Participant[];
  setParticipants: (participants: Participant[]) => void;
}

interface PlaybackStore {
  playback: PlaybackState | null;
  setPlayback: (playback: PlaybackState | null) => void;
}

/** Room metadata: owner, mode, settings, screen-sharing session, call. */
export const useRoomStore = create<RoomStore>((set) => ({
  room: null,
  setRoom: (room) => set({ room }),
}));

/** Participants and their connection / readiness status. */
export const useParticipantStore = create<ParticipantStore>((set) => ({
  participants: [],
  setParticipants: (participants) => set({ participants }),
}));

/** Authoritative Netflix playback state. */
export const usePlaybackStore = create<PlaybackStore>((set) => ({
  playback: null,
  setPlayback: (playback) => set({ playback }),
}));

/** Splits a server snapshot into the separate stores. */
export function applyRoomSnapshot(state: RoomState | null): void {
  if (!state) {
    useRoomStore.getState().setRoom(null);
    useParticipantStore.getState().setParticipants([]);
    usePlaybackStore.getState().setPlayback(null);
    return;
  }
  useRoomStore.getState().setRoom({
    id: state.id,
    ownerId: state.ownerId,
    mode: state.mode,
    settings: state.settings,
    participantLimit: state.participantLimit,
    screen: state.screen,
    call: state.call,
    createdAt: state.createdAt,
    expiresAt: state.expiresAt,
    revision: state.revision,
  });
  useParticipantStore.getState().setParticipants(state.participants);
  usePlaybackStore.getState().setPlayback(state.playback);
}
