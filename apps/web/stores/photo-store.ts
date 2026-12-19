import type { CallPhoto } from "@vibe/webrtc";
import { create } from "zustand";

export interface CallShot {
  id: string;
  participantId: string;
  /** Their name when the photo was taken: it stays if they leave. */
  name: string;
  status: "taking" | "ready" | "failed";
  /** Object URL of the JPEG, once it arrived. */
  url: string | null;
  width: number;
  height: number;
  takenAt: number;
  /** Why there is no photo. */
  error: string | null;
}

interface PhotoStore {
  /** Photos this tab took of others, newest first, until saved or discarded. */
  shots: CallShot[];
  /** Someone just took a photo of this participant: shown for a few seconds. */
  snappedBy: { participantId: string; name: string; at: number } | null;
  /** When each participant's tile last flashed for a photo, by participant id. */
  flashes: Record<string, number>;
  /** Starts a photo of someone: their tile flashes, and the photo waits in the tray. */
  start: (participantId: string, name: string) => string;
  ready: (id: string, photo: CallPhoto) => void;
  failed: (id: string, error: string) => void;
  discard: (id: string) => void;
  notice: (participantId: string, name: string) => void;
  /** Forget every photo (leaving the room). */
  clear: () => void;
}

const NOTICE_MS = 4_000;
const ERROR_MS = 6_000;
/** Longer than the flash lasts, so a tile shown later doesn't flash again. */
const FLASH_MS = 700;
let nextId = 0;

/**
 * Photos taken in calls (services/call-service.ts `takeCallPhoto`). They live only in memory and
 * outlive the call, so leaving it doesn't lose a photo that wasn't saved yet.
 */
export const usePhotoStore = create<PhotoStore>((set, get) => {
  const patch = (id: string, change: Partial<CallShot>) =>
    set((s) => ({
      shots: s.shots.map((shot) => (shot.id === id ? { ...shot, ...change } : shot)),
    }));

  return {
    shots: [],
    snappedBy: null,
    flashes: {},
    start: (participantId, name) => {
      const id = `photo-${++nextId}`;
      const now = Date.now();
      const shot: CallShot = {
        id,
        participantId,
        name,
        status: "taking",
        url: null,
        width: 0,
        height: 0,
        takenAt: now,
        error: null,
      };
      set((s) => ({ shots: [shot, ...s.shots], flashes: { ...s.flashes, [participantId]: now } }));
      setTimeout(() => {
        if (get().flashes[participantId] !== now) return;
        set((s) => {
          const { [participantId]: _done, ...flashes } = s.flashes;
          return { flashes };
        });
      }, FLASH_MS);
      return id;
    },
    ready: (id, photo) => {
      if (!get().shots.some((shot) => shot.id === id)) return;
      patch(id, {
        status: "ready",
        url: URL.createObjectURL(photo.blob),
        width: photo.width,
        height: photo.height,
      });
    },
    failed: (id, error) => {
      patch(id, { status: "failed", error });
      setTimeout(() => {
        if (get().shots.find((shot) => shot.id === id)?.status === "failed") get().discard(id);
      }, ERROR_MS);
    },
    discard: (id) => {
      const shot = get().shots.find((s) => s.id === id);
      if (shot?.url) URL.revokeObjectURL(shot.url);
      set((s) => ({ shots: s.shots.filter((entry) => entry.id !== id) }));
    },
    notice: (participantId, name) => {
      const snappedBy = { participantId, name, at: Date.now() };
      set({ snappedBy });
      setTimeout(() => {
        if (get().snappedBy === snappedBy) set({ snappedBy: null });
      }, NOTICE_MS);
    },
    clear: () => {
      for (const shot of get().shots) if (shot.url) URL.revokeObjectURL(shot.url);
      set({ shots: [], snappedBy: null, flashes: {} });
    },
  };
});
