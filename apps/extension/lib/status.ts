import type { ExtensionStatus } from "@together/shared/extension-protocol";
import type { NetflixContext, NetflixTabStatus, OffscreenState } from "./messages";

/** Status shown to the web app (through the bridge). Contains no secrets. */
export function toExtensionStatus(
  version: string,
  session: OffscreenState,
  netflix: NetflixTabStatus | null,
  netflixTabOpen: boolean,
): ExtensionStatus {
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
