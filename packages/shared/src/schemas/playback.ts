import { z } from "zod";
import {
  commandIdSchema,
  mediaIdSchema,
  participantIdSchema,
  playbackPositionSchema,
  playbackRateSchema,
  timestampSchema,
  titleSchema,
} from "./common";

export const bufferingHoldSchema = z.object({
  /** Participants whose sustained buffering caused the hold. */
  participantIds: z.array(participantIdSchema),
  /** Whether playback resumes automatically when everyone is ready. */
  resumePlaying: z.boolean(),
  startedAt: timestampSchema,
});

export type BufferingHold = z.infer<typeof bufferingHoldSchema>;

/** Authoritative playback state, owned by the server. */
export const playbackStateSchema = z.object({
  mediaId: mediaIdSchema.nullable(),
  mediaUrl: z.url().nullable(),
  title: titleSchema.nullable(),
  positionSeconds: playbackPositionSchema,
  playing: z.boolean(),
  playbackRate: playbackRateSchema,
  /** Server time (ms since epoch) at which positionSeconds was captured. */
  updatedAt: timestampSchema,
  revision: z.number().int().nonnegative(),
  /** Participant id, or "system" for server-initiated changes. */
  updatedBy: z.string(),
  /** Command id that produced this revision, if any. */
  commandId: commandIdSchema.nullable(),
  hold: bufferingHoldSchema.nullable(),
});

export type PlaybackState = z.infer<typeof playbackStateSchema>;

export const PLAYBACK_ACTIONS = [
  "play",
  "pause",
  "seek",
  "rate",
  "media",
  "hold",
  "resume",
  "sync",
] as const;
export type PlaybackAction = (typeof PLAYBACK_ACTIONS)[number];

export const playbackOriginSchema = z.object({
  participantId: z.string(),
  commandId: commandIdSchema.nullable(),
  action: z.enum(PLAYBACK_ACTIONS),
});

export type PlaybackOrigin = z.infer<typeof playbackOriginSchema>;

/** Per-participant Netflix/player status shown to the room. */
export const participantPlaybackStatusSchema = z.object({
  /** True when the participant has a supported player page open. */
  available: z.boolean(),
  /** True when the player is loaded with the room's media and can play. */
  ready: z.boolean(),
  buffering: z.boolean(),
  mediaId: mediaIdSchema.nullable(),
  title: titleSchema.nullable(),
  /** Last reported drift from the authoritative position, in ms (positive = ahead). */
  driftMs: z.number().finite().nullable(),
  updatedAt: timestampSchema,
});

export type ParticipantPlaybackStatus = z.infer<typeof participantPlaybackStatusSchema>;

export const EMPTY_PARTICIPANT_PLAYBACK_STATUS: ParticipantPlaybackStatus = {
  available: false,
  ready: false,
  buffering: false,
  mediaId: null,
  title: null,
  driftMs: null,
  updatedAt: 0,
};

export function initialPlaybackState(now: number): PlaybackState {
  return {
    mediaId: null,
    mediaUrl: null,
    title: null,
    positionSeconds: 0,
    playing: false,
    playbackRate: 1,
    updatedAt: now,
    revision: 0,
    updatedBy: "system",
    commandId: null,
    hold: null,
  };
}

/** Canonical Netflix watch URL for a media id, or null for non-Netflix media. */
export function mediaUrlFor(mediaId: string | null): string | null {
  if (!mediaId) return null;
  const match = /^netflix:(\d{1,16})$/.exec(mediaId);
  return match ? `https://www.netflix.com/watch/${match[1]}` : null;
}
