import { AppError, type RoomSettingsPatch, type ViewingMode } from "@together/shared";
import type { TogetherClient } from "@together/socket-client";
import { useConnectionStore } from "@/stores/connection-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { clearExtensionSession, handOffSession, sessionFromExtension } from "./extension-service";
import { roomSessions } from "./session-storage";

const RECOVERABLE_RESUME_ERRORS = new Set([
  "SESSION_INVALID",
  "SESSION_EXPIRED",
  "SESSION_ACTIVE",
  "UNAUTHORIZED",
]);

function joined(client: TogetherClient, roomId: string): void {
  const session = client.session;
  useConnectionStore
    .getState()
    .set({ phase: "joined", error: null, roomId, participantId: session?.participantId ?? null });
  const me = client.room?.participants.find((p) => p.id === session?.participantId);
  if (session && me) void handOffSession(roomId, session.sessionToken, me.displayName);
}

function fail(error: unknown): void {
  const code = error instanceof AppError ? error.code : null;
  const message = error instanceof Error ? error.message : "Could not join the room.";
  useConnectionStore.getState().set({ phase: "error", error: { code, message } });
}

/**
 * Enters a room on page load: restores this participant's identity when possible
 * (tab session → browser session → extension session), otherwise asks for a display name.
 */
export async function enterRoom(client: TogetherClient, roomId: string): Promise<void> {
  const store = useConnectionStore.getState();
  if (client.session?.roomId === roomId && client.room) {
    joined(client, roomId);
    return;
  }
  store.set({ phase: "resolving", roomId, error: null, preview: null });
  roomSessions.prune();

  const attempts: Array<{
    token: string;
    exclusive: boolean;
    source: "tab" | "browser" | "extension";
  }> = [];
  const tab = roomSessions.tab(roomId);
  if (tab) attempts.push({ token: tab.sessionToken, exclusive: false, source: "tab" });
  const browser = roomSessions.browser(roomId);
  if (browser && browser.sessionToken !== tab?.sessionToken)
    attempts.push({ token: browser.sessionToken, exclusive: true, source: "browser" });
  if (attempts.length === 0) {
    const fromExtension = await sessionFromExtension(roomId);
    if (fromExtension)
      attempts.push({ token: fromExtension.sessionToken, exclusive: true, source: "extension" });
  }

  for (const attempt of attempts) {
    try {
      await client.resumeRoom(roomId, attempt.token, attempt.exclusive);
      joined(client, roomId);
      return;
    } catch (error) {
      const code = error instanceof AppError ? error.code : null;
      if (code === "ROOM_NOT_FOUND") {
        roomSessions.clear(roomId);
        fail(error);
        return;
      }
      if (code && RECOVERABLE_RESUME_ERRORS.has(code)) {
        // SESSION_ACTIVE: another tab is this participant; join as someone new instead.
        if (attempt.source !== "browser" || code !== "SESSION_ACTIVE") roomSessions.clear(roomId);
        continue;
      }
      fail(error);
      return;
    }
  }
  // A newcomer: say whose room this is, and turn away early if they can't get in.
  try {
    const preview = await client.previewRoom(roomId);
    useConnectionStore.getState().set({ preview });
    if (preview.locked) return fail(new AppError("ROOM_LOCKED"));
    if (preview.full) return fail(new AppError("ROOM_FULL"));
  } catch (error) {
    if (error instanceof AppError && error.code === "ROOM_NOT_FOUND") return fail(error);
    // Otherwise the preview is only a nicety: ask for a name and let joining decide.
  }
  useConnectionStore.getState().set({ phase: "needs-name" });
}

export async function joinRoom(
  client: TogetherClient,
  roomId: string,
  displayName: string,
): Promise<void> {
  useConnectionStore.getState().set({ phase: "joining", error: null });
  usePreferencesStore.getState().update({ displayName });
  try {
    await client.joinRoom(roomId, displayName);
    joined(client, roomId);
  } catch (error) {
    const code = error instanceof AppError ? error.code : null;
    if (code === "ROOM_FULL" || code === "ROOM_LOCKED" || code === "ROOM_NOT_FOUND") {
      fail(error);
    } else {
      const message = error instanceof Error ? error.message : "Could not join.";
      useConnectionStore.getState().set({ phase: "needs-name", error: { code, message } });
    }
  }
}

export async function createRoom(client: TogetherClient, displayName: string): Promise<string> {
  usePreferencesStore.getState().update({ displayName });
  const grant = await client.createRoom(displayName);
  return grant.roomId;
}

export async function leaveRoom(client: TogetherClient): Promise<void> {
  const roomId = client.session?.roomId ?? useConnectionStore.getState().roomId;
  try {
    await client.leaveRoom();
  } finally {
    if (roomId) {
      roomSessions.clear(roomId);
      void clearExtensionSession(roomId);
    }
    useConnectionStore
      .getState()
      .set({ phase: "idle", roomId: null, participantId: null, error: null });
  }
}

export const roomActions = {
  changeMode: (client: TogetherClient, mode: ViewingMode) =>
    client.request("room:mode:change", { mode }),
  updateSettings: (client: TogetherClient, settings: RoomSettingsPatch) =>
    client.request("room:settings:update", { settings }),
  setLocked: (client: TogetherClient, locked: boolean) => client.request("room:lock", { locked }),
  transferOwnership: (client: TogetherClient, participantId: string) =>
    client.request("room:owner:transfer", { participantId }),
  removeParticipant: (client: TogetherClient, participantId: string) =>
    client.request("participant:remove", { participantId }),
  rename: async (client: TogetherClient, displayName: string) => {
    await client.request("participant:update", { displayName });
    usePreferencesStore.getState().update({ displayName });
  },
  invitePresenter: (client: TogetherClient, participantId: string) =>
    client.request("screen:presenter:change", { participantId }),
  resyncEveryone: (client: TogetherClient) =>
    client.request("netflix:sync:request", { scope: "all" }),
};

export function inviteUrl(webUrl: string, roomId: string): string {
  const base = typeof window !== "undefined" ? window.location.origin : webUrl;
  return `${base}/room/${roomId}`;
}
