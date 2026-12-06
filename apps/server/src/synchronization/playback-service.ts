import {
  AppError,
  expectedPosition,
  mediaUrlFor,
  type MediaChangeRequest,
  type PauseRequest,
  type PlaybackOrigin,
  type PlaybackState,
  type PlayRequest,
  type RateChangeRequest,
  type SeekRequest,
} from "@together/shared";
import { PROCESSED_COMMAND_LIMIT, type RoomRecord } from "../rooms/room";

export type PlaybackCommandInput =
  | ({ type: "play" } & PlayRequest)
  | ({ type: "pause" } & PauseRequest)
  | ({ type: "seek" } & SeekRequest)
  | ({ type: "rate" } & RateChangeRequest)
  | ({ type: "media" } & MediaChangeRequest);

export interface PlaybackChange {
  state: PlaybackState;
  origin: PlaybackOrigin;
}

export const SYSTEM_ACTOR = "system";

/** The playback state re-anchored at `now` (position advanced by elapsed play time). */
function anchored(state: PlaybackState, now: number): PlaybackState {
  return { ...state, positionSeconds: expectedPosition(state, now), updatedAt: now };
}

/**
 * Applies a participant's playback command to the room's authoritative state.
 *
 * - Duplicate command ids are acknowledged with the current state and not re-applied.
 * - Commands based on an older revision are rejected (STALE_REVISION); the client then
 *   adopts the current state instead of overriding a concurrent change.
 *
 * Returns null for duplicates (nothing to broadcast).
 */
export function applyPlaybackCommand(
  room: RoomRecord,
  actorId: string,
  command: PlaybackCommandInput,
  now: number,
): PlaybackChange | null {
  if (room.processedCommands.has(command.commandId)) return null;
  if (command.baseRevision !== room.playback.revision) throw new AppError("STALE_REVISION");

  const base = anchored(room.playback, now);
  let next: PlaybackState;
  switch (command.type) {
    case "play":
      next = { ...base, playing: true, positionSeconds: command.positionSeconds, hold: null };
      break;
    case "pause":
      next = { ...base, playing: false, positionSeconds: command.positionSeconds, hold: null };
      break;
    case "seek":
      next = { ...base, positionSeconds: command.positionSeconds };
      break;
    case "rate":
      next = { ...base, playbackRate: command.playbackRate };
      break;
    case "media":
      next = {
        ...base,
        mediaId: command.mediaId,
        mediaUrl: mediaUrlFor(command.mediaId),
        title: command.title,
        positionSeconds: command.positionSeconds,
        playing: command.playing,
        hold: null,
      };
      break;
  }

  next = {
    ...next,
    revision: room.playback.revision + 1,
    updatedBy: actorId,
    commandId: command.commandId,
  };
  room.playback = next;
  recordCommand(room, command.commandId, next.revision);
  return {
    state: next,
    origin: { participantId: actorId, commandId: command.commandId, action: command.type },
  };
}

function recordCommand(room: RoomRecord, commandId: string, revision: number): void {
  room.processedCommands.set(commandId, revision);
  while (room.processedCommands.size > PROCESSED_COMMAND_LIMIT) {
    const oldest = room.processedCommands.keys().next().value;
    if (oldest === undefined) break;
    room.processedCommands.delete(oldest);
  }
}

/** Server-initiated pause (mode switch away from Netflix). */
export function systemPause(room: RoomRecord, now: number): PlaybackChange | null {
  if (!room.playback.playing) return null;
  room.playback = {
    ...anchored(room.playback, now),
    playing: false,
    hold: null,
    revision: room.playback.revision + 1,
    updatedBy: SYSTEM_ACTOR,
    commandId: null,
  };
  return {
    state: room.playback,
    origin: { participantId: SYSTEM_ACTOR, commandId: null, action: "pause" },
  };
}

/**
 * A participant started sustained buffering. When group buffering is enabled and the room is
 * playing the same media, everyone is paused until all buffering participants are ready.
 */
export function startBufferingHold(
  room: RoomRecord,
  participantId: string,
  mediaId: string | null,
  now: number,
): PlaybackChange | null {
  if (!room.settings.syncBuffering || room.mode !== "netflix") return null;
  if (!room.playback.mediaId || mediaId !== room.playback.mediaId) return null;

  const hold = room.playback.hold;
  if (hold) {
    if (hold.participantIds.includes(participantId)) return null;
    room.playback = {
      ...room.playback,
      hold: { ...hold, participantIds: [...hold.participantIds, participantId] },
      revision: room.playback.revision + 1,
      updatedBy: SYSTEM_ACTOR,
      commandId: null,
    };
    return {
      state: room.playback,
      origin: { participantId: SYSTEM_ACTOR, commandId: null, action: "hold" },
    };
  }

  if (!room.playback.playing) return null;
  room.playback = {
    ...anchored(room.playback, now),
    playing: false,
    hold: { participantIds: [participantId], resumePlaying: true, startedAt: now },
    revision: room.playback.revision + 1,
    updatedBy: SYSTEM_ACTOR,
    commandId: null,
  };
  return {
    state: room.playback,
    origin: { participantId: SYSTEM_ACTOR, commandId: null, action: "hold" },
  };
}

/** A participant stopped buffering (or left). Releases the hold when nobody is buffering. */
export function endBufferingHold(
  room: RoomRecord,
  participantId: string,
  now: number,
): PlaybackChange | null {
  const hold = room.playback.hold;
  if (!hold || !hold.participantIds.includes(participantId)) return null;
  const remaining = hold.participantIds.filter((id) => id !== participantId);
  if (remaining.length > 0) {
    room.playback = {
      ...room.playback,
      hold: { ...hold, participantIds: remaining },
      revision: room.playback.revision + 1,
      updatedBy: SYSTEM_ACTOR,
      commandId: null,
    };
    return {
      state: room.playback,
      origin: { participantId: SYSTEM_ACTOR, commandId: null, action: "hold" },
    };
  }
  return releaseHold(room, now);
}

/** Ends a buffering hold, resuming playback if it was playing before. */
export function releaseHold(room: RoomRecord, now: number): PlaybackChange | null {
  const hold = room.playback.hold;
  if (!hold) return null;
  room.playback = {
    ...room.playback,
    playing: hold.resumePlaying,
    updatedAt: now,
    hold: null,
    revision: room.playback.revision + 1,
    updatedBy: SYSTEM_ACTOR,
    commandId: null,
  };
  return {
    state: room.playback,
    origin: {
      participantId: SYSTEM_ACTOR,
      commandId: null,
      action: hold.resumePlaying ? "resume" : "hold",
    },
  };
}
