import { z } from "zod";
import { LIMITS } from "../constants";

/** 128-bit random identifier encoded as base64url (22 chars). */
export const roomIdSchema = z.string().regex(/^[A-Za-z0-9_-]{22}$/, "Invalid room id");

/** 96-bit random identifier encoded as base64url (16 chars). */
export const participantIdSchema = z
  .string()
  .regex(/^[A-Za-z0-9_-]{16}$/, "Invalid participant id");

export const sessionIdSchema = z.string().regex(/^[A-Za-z0-9_-]{16}$/, "Invalid session id");

export const commandIdSchema = z.string().regex(/^[A-Za-z0-9_-]{8,64}$/, "Invalid command id");

export const sessionTokenSchema = z.string().min(16).max(LIMITS.sessionTokenMaxLength);

// Control characters and bidi overrides are not allowed in user-visible names.
// eslint-disable-next-line no-control-regex
const FORBIDDEN_NAME_CHARS = /[\u0000-\u001f\u007f-\u009f‪-‮⁦-⁩]/;

export const displayNameSchema = z
  .string()
  .trim()
  .min(1, "Enter a display name")
  .max(LIMITS.displayNameMaxLength, `At most ${LIMITS.displayNameMaxLength} characters`)
  .refine((v) => !FORBIDDEN_NAME_CHARS.test(v), "Display name contains invalid characters");

export const CLIENT_KINDS = ["web", "extension"] as const;
export const clientKindSchema = z.enum(CLIENT_KINDS);
export type ClientKind = z.infer<typeof clientKindSchema>;

export const VIEWING_MODES = ["screen", "netflix"] as const;
export const viewingModeSchema = z.enum(VIEWING_MODES);
export type ViewingMode = z.infer<typeof viewingModeSchema>;

export const timestampSchema = z.number().int().nonnegative();

export const titleSchema = z.string().trim().max(LIMITS.titleMaxLength);

/**
 * Media identifiers are namespaced by provider: `netflix:<videoId>` for Netflix titles and
 * `html5:<id>` for the local HTML5 test harness.
 */
export const mediaIdSchema = z
  .string()
  .regex(/^(netflix:\d{1,16}|html5:[A-Za-z0-9._-]{1,64})$/, "Invalid media id");

export const playbackPositionSchema = z
  .number()
  .finite()
  .min(0)
  .max(LIMITS.playbackPositionMaxSeconds);

export const playbackRateSchema = z
  .number()
  .finite()
  .min(LIMITS.playbackRateMin)
  .max(LIMITS.playbackRateMax);
