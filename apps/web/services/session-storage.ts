import { z } from "zod";

const storedSchema = z.object({
  participantId: z.string(),
  sessionToken: z.string(),
  sessionExpiresAt: z.number(),
});

export type StoredRoomSession = z.infer<typeof storedSchema>;

const key = (roomId: string) => `together:session:${roomId}`;

function read(storage: Storage, roomId: string): StoredRoomSession | null {
  try {
    const raw = storage.getItem(key(roomId));
    if (!raw) return null;
    const parsed = storedSchema.safeParse(JSON.parse(raw));
    if (!parsed.success || parsed.data.sessionExpiresAt <= Date.now()) {
      storage.removeItem(key(roomId));
      return null;
    }
    return parsed.data;
  } catch {
    return null;
  }
}

/**
 * Session tokens are kept per tab (sessionStorage, survives reloads) and per browser
 * (localStorage, lets a closed tab rejoin as the same participant). Tokens are short-lived.
 */
export const roomSessions = {
  /** Session of this tab (resume may replace a stale connection). */
  tab(roomId: string): StoredRoomSession | null {
    return read(sessionStorage, roomId);
  },
  /** Session remembered by this browser (resume must not steal an active tab's connection). */
  browser(roomId: string): StoredRoomSession | null {
    return read(localStorage, roomId);
  },
  save(roomId: string, session: StoredRoomSession): void {
    const value = JSON.stringify(session);
    try {
      sessionStorage.setItem(key(roomId), value);
      localStorage.setItem(key(roomId), value);
    } catch {
      // Storage may be unavailable (private mode quotas); sessions then last for the page.
    }
  },
  clear(roomId: string): void {
    try {
      sessionStorage.removeItem(key(roomId));
      localStorage.removeItem(key(roomId));
    } catch {
      // Ignore.
    }
  },
  /** Remove expired entries left by old rooms. */
  prune(): void {
    try {
      for (let i = localStorage.length - 1; i >= 0; i--) {
        const k = localStorage.key(i);
        if (k?.startsWith("together:session:"))
          read(localStorage, k.slice("together:session:".length));
      }
    } catch {
      // Ignore.
    }
  },
};
