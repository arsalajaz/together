import type { CallPhoto } from "@vibe/webrtc";
import { create } from "zustand";
import { PHOTO_LOOK_NAMES, photoFileName, type PhotoLook } from "@/lib/call-photos";
import type { PhotoLooks } from "@/lib/photo/look";

export interface CallShot {
  id: string;
  participantId: string;
  /** Their name when the photo was taken: it stays if they leave. */
  name: string;
  status: "taking" | "ready" | "failed";
  /** Object URL of the JPEG as it came, once it arrived. */
  url: string | null;
  /** Object URLs of the photo with each look, if this computer could make them. */
  looks: Record<Exclude<PhotoLook, "original">, string> | null;
  /** The version shown, and saved: enhanced if there are looks. */
  look: PhotoLook;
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
  ready: (id: string, photo: CallPhoto, looks?: PhotoLooks | null) => void;
  setLook: (id: string, look: PhotoLook) => void;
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

function revoke(shot: CallShot) {
  if (shot.url) URL.revokeObjectURL(shot.url);
  if (shot.looks) for (const url of Object.values(shot.looks)) URL.revokeObjectURL(url);
}

/** The object URL of the version of the photo that is shown. */
export function shotUrl(shot: CallShot): string | null {
  return shot.looks && shot.look !== "original" ? shot.looks[shot.look] : shot.url;
}

/** The file name the shown version is saved under. */
export function shotFileName(shot: CallShot): string {
  const shownFirst = shot.looks ? "enhanced" : "original";
  const version = shot.look === shownFirst ? undefined : PHOTO_LOOK_NAMES[shot.look].toLowerCase();
  return photoFileName(shot.name, shot.takenAt, version);
}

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
        looks: null,
        look: "original",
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
    ready: (id, photo, looks) => {
      if (!get().shots.some((shot) => shot.id === id)) return;
      patch(id, {
        status: "ready",
        url: URL.createObjectURL(photo.blob),
        looks: looks
          ? {
              enhanced: URL.createObjectURL(looks.enhanced),
              smooth: URL.createObjectURL(looks.smooth),
            }
          : null,
        look: looks ? "enhanced" : "original",
        width: photo.width,
        height: photo.height,
      });
    },
    setLook: (id, look) => {
      const shot = get().shots.find((s) => s.id === id);
      if (shot && (look === "original" || shot.looks)) patch(id, { look });
    },
    failed: (id, error) => {
      patch(id, { status: "failed", error });
      setTimeout(() => {
        if (get().shots.find((shot) => shot.id === id)?.status === "failed") get().discard(id);
      }, ERROR_MS);
    },
    discard: (id) => {
      const shot = get().shots.find((s) => s.id === id);
      if (shot) revoke(shot);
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
      for (const shot of get().shots) revoke(shot);
      set({ shots: [], snappedBy: null, flashes: {} });
    },
  };
});
