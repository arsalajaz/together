import { z } from "zod";
import { LIMITS, PAIRING_CODE_ALPHABET } from "../constants";
import { qualitySettingsSchema } from "../quality";
import {
  clientKindSchema,
  commandIdSchema,
  displayNameSchema,
  mediaIdSchema,
  participantIdSchema,
  playbackPositionSchema,
  playbackRateSchema,
  roomIdSchema,
  sessionIdSchema,
  sessionTokenSchema,
  titleSchema,
  viewingModeSchema,
} from "./common";
import { captureSourceSchema, roomSettingsPatchSchema } from "./room";

// ---------------------------------------------------------------------------
// Room
// ---------------------------------------------------------------------------

export const createRoomRequestSchema = z.object({
  displayName: displayNameSchema,
  client: clientKindSchema,
});

/** A look at a room before joining it (the invitation page). */
export const roomPreviewRequestSchema = z.object({ roomId: roomIdSchema });

export const joinRoomRequestSchema = z.object({
  roomId: roomIdSchema,
  displayName: displayNameSchema,
  client: clientKindSchema,
});

export const resumeRoomRequestSchema = z.object({
  roomId: roomIdSchema,
  sessionToken: sessionTokenSchema,
  client: clientKindSchema,
  /**
   * When true the resume fails with SESSION_ACTIVE if the participant already has a
   * connected client of this kind (used when a session is recovered from another tab).
   * When false an existing connection of the same kind is replaced.
   */
  exclusive: z.boolean().default(false),
});

/**
 * The code that connects a browser extension to somebody in the Vibe app, as they typed it:
 * capitals, spaces and the dash do not matter, and letters that look like digits count as those.
 */
export const pairingCodeSchema = z
  .string()
  .max(32)
  .transform((typed) =>
    typed
      .toUpperCase()
      .replace(/[\s\-–—]/g, "")
      .replace(/O/g, "0")
      .replace(/[IL]/g, "1"),
  )
  .refine(
    (code) =>
      code.length === LIMITS.pairingCodeLength &&
      [...code].every((character) => PAIRING_CODE_ALPHABET.includes(character)),
    "That code isn’t complete",
  );

export const pairingRedeemRequestSchema = z.object({ code: pairingCodeSchema });

export const emptyRequestSchema = z.object({}).strict();

export const modeChangeRequestSchema = z.object({ mode: viewingModeSchema });

export const settingsUpdateRequestSchema = z.object({ settings: roomSettingsPatchSchema });

export const ownerTransferRequestSchema = z.object({ participantId: participantIdSchema });

export const lockRequestSchema = z.object({ locked: z.boolean() });

export const clockPingRequestSchema = z.object({ t0: z.number().finite() });

// ---------------------------------------------------------------------------
// Participants
// ---------------------------------------------------------------------------

export const participantUpdateRequestSchema = z.object({ displayName: displayNameSchema });

export const participantRemoveRequestSchema = z.object({ participantId: participantIdSchema });

// ---------------------------------------------------------------------------
// Netflix / playback
// ---------------------------------------------------------------------------

const commandBase = {
  commandId: commandIdSchema,
  /** Playback revision the client based this command on. */
  baseRevision: z.number().int().nonnegative(),
};

export const playRequestSchema = z.object({
  ...commandBase,
  positionSeconds: playbackPositionSchema,
});
export const pauseRequestSchema = z.object({
  ...commandBase,
  positionSeconds: playbackPositionSchema,
});
export const seekRequestSchema = z.object({
  ...commandBase,
  positionSeconds: playbackPositionSchema,
});
export const rateChangeRequestSchema = z.object({
  ...commandBase,
  playbackRate: playbackRateSchema,
});
export const mediaChangeRequestSchema = z.object({
  ...commandBase,
  mediaId: mediaIdSchema,
  title: titleSchema.nullable(),
  positionSeconds: playbackPositionSchema,
  playing: z.boolean(),
});

export type PlayRequest = z.infer<typeof playRequestSchema>;
export type PauseRequest = z.infer<typeof pauseRequestSchema>;
export type SeekRequest = z.infer<typeof seekRequestSchema>;
export type RateChangeRequest = z.infer<typeof rateChangeRequestSchema>;
export type MediaChangeRequest = z.infer<typeof mediaChangeRequestSchema>;

export const bufferingRequestSchema = z.object({ mediaId: mediaIdSchema.nullable() });

export const playbackReadyRequestSchema = z.object({
  available: z.boolean(),
  ready: z.boolean(),
  mediaId: mediaIdSchema.nullable(),
  title: titleSchema.nullable(),
  driftMs: z.number().finite().min(-86_400_000).max(86_400_000).nullable(),
});

export type PlaybackReadyRequest = z.infer<typeof playbackReadyRequestSchema>;

export const syncRequestSchema = z.object({
  /** "self": return the authoritative state; "all": ask every participant to resync. */
  scope: z.enum(["self", "all"]),
});

// ---------------------------------------------------------------------------
// Screen sharing
// ---------------------------------------------------------------------------

export const screenStartRequestSchema = z.object({
  source: captureSourceSchema,
  audio: z.boolean(),
  quality: qualitySettingsSchema,
});

export const screenStopRequestSchema = z.object({ sessionId: sessionIdSchema });

export const presenterChangeRequestSchema = z.object({ participantId: participantIdSchema });

export const screenQualityUpdateRequestSchema = z.object({
  sessionId: sessionIdSchema,
  quality: qualitySettingsSchema,
  audio: z.boolean().optional(),
  /** What is shared now, after changing the source. Older clients leave it out. */
  source: captureSourceSchema.optional(),
});

export type ScreenStartRequest = z.infer<typeof screenStartRequestSchema>;
export type ScreenQualityUpdateRequest = z.infer<typeof screenQualityUpdateRequestSchema>;

// ---------------------------------------------------------------------------
// Calls
// ---------------------------------------------------------------------------

/** `call:join` and `call:media:update`: whether the microphone and camera are on. */
export const callMediaRequestSchema = z.object({
  audio: z.boolean(),
  video: z.boolean(),
});

export type CallMediaRequest = z.infer<typeof callMediaRequestSchema>;
