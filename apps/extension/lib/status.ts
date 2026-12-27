import type { ExtensionStatus } from "@vibe/shared/extension-protocol";
import {
  EMPTY_OFFSCREEN_STATE,
  type NetflixContext,
  type NetflixTabStatus,
  type OffscreenState,
} from "./messages";

/**
 * Status shown to the web app (through the bridge). Contains no secrets. While the extension
 * belongs to somebody in the Vibe app, web pages see it as not connected: it is not theirs.
 */
export function toExtensionStatus(
  version: string,
  session: OffscreenState,
  netflix: NetflixTabStatus | null,
  netflixTabOpen: boolean,
): ExtensionStatus {
  if (session.paired)
    return toExtensionStatus(version, { ...EMPTY_OFFSCREEN_STATE }, null, netflixTabOpen);
  return {
    version,
    connection: session.connection,
    roomId: session.roomId,
    mode: session.room?.mode ?? null,
    netflix: {
      tabOpen: netflixTabOpen,
      available: netflix?.available ?? false,
      phase: netflix?.sync?.phase ?? null,
      mediaId: netflix?.mediaId ?? null,
      title: netflix?.title ?? null,
      driftMs: netflix?.sync?.driftMs ?? null,
    },
    sharing: session.sharing.active,
  };
}

/** What the Netflix tab should do given the room state. */
export function netflixContextFor(session: OffscreenState, isRoomTab: boolean): NetflixContext {
  const room = session.room;
  const active =
    isRoomTab && session.connection === "connected" && !!room && room.mode === "netflix";
  return {
    active,
    autoSync: room?.settings.autoSync ?? true,
    canControl: !room || !room.settings.hostOnlyControls || room.ownerId === session.participantId,
    clockOffsetMs: session.clockOffsetMs,
    playback: room?.playback ?? null,
  };
}
