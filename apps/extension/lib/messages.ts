/**
 * Typed, validated messages between the extension's execution contexts:
 *
 *   popup ──┐                         ┌── offscreen document (socket, tab capture, WebRTC)
 *   bridge ─┼── background worker ────┤
 *   netflix ┘   (router, lifecycle)   └── netflix / bridge content scripts (tabs.sendMessage)
 *
 * Every receiver parses incoming messages with these schemas and ignores anything invalid.
 */
import {
  ERROR_CODES,
  commandIdSchema,
  displayNameSchema,
  mediaIdSchema,
  pairingCodeSchema,
  participantIdSchema,
  playbackOriginSchema,
  playbackPositionSchema,
  playbackRateSchema,
  playbackReadyRequestSchema,
  playbackStateSchema,
  qualitySettingsSchema,
  roomIdSchema,
  roomStateSchema,
  sessionTokenSchema,
  titleSchema,
  viewingModeSchema,
} from "@vibe/shared";
import {
  extensionStatusSchema,
  pageRequestSchema,
  shareBudgetRequestSchema,
} from "@vibe/shared/extension-protocol";
import { z } from "zod";

const commandBase = { commandId: commandIdSchema, baseRevision: z.number().int().nonnegative() };

export const playbackCommandSchema = z.discriminatedUnion("type", [
  z.object({
    type: z.enum(["play", "pause", "seek"]),
    ...commandBase,
    positionSeconds: playbackPositionSchema,
  }),
  z.object({ type: z.literal("rate"), ...commandBase, playbackRate: playbackRateSchema }),
  z.object({
    type: z.literal("media"),
    ...commandBase,
    mediaId: mediaIdSchema,
    title: titleSchema.nullable(),
    positionSeconds: playbackPositionSchema,
    playing: z.boolean(),
  }),
]);

export const commandOutcomeSchema = z.discriminatedUnion("ok", [
  z.object({ ok: z.literal(true), state: playbackStateSchema }),
  z.object({
    ok: z.literal(false),
    code: z.enum(ERROR_CODES),
    state: playbackStateSchema.nullable(),
  }),
]);

export const syncStatusSchema = z.object({
  phase: z.enum([
    "idle",
    "unavailable",
    "navigating",
    "waiting-media",
    "syncing",
    "synced",
    "drifting",
    "buffering",
    "blocked",
  ]),
  driftMs: z.number().nullable(),
  revision: z.number().int().nonnegative(),
  localMediaId: z.string().nullable(),
  roomMediaId: z.string().nullable(),
  autoplayBlocked: z.boolean(),
  controlDenied: z.boolean(),
  lastError: z.string().nullable(),
});

/** What the Netflix content script reports about its tab. */
export const netflixTabStatusSchema = z.object({
  available: z.boolean(),
  mediaId: mediaIdSchema.nullable(),
  title: titleSchema.nullable(),
  /** Null while the tab is not synchronizing (no room, other mode, another Netflix tab is active). */
  sync: syncStatusSchema.nullable(),
});
export type NetflixTabStatus = z.infer<typeof netflixTabStatusSchema>;

export const connectionStateSchema = z.enum(["disconnected", "connecting", "connected", "error"]);
export type ConnectionState = z.infer<typeof connectionStateSchema>;

/** Live state of the offscreen session host. */
export const offscreenStateSchema = z.object({
  connection: connectionStateSchema,
  error: z.string().nullable(),
  roomId: roomIdSchema.nullable(),
  participantId: participantIdSchema.nullable(),
  /** Acts for somebody who is in the room with the Vibe app. */
  paired: z.boolean(),
  room: roomStateSchema.nullable(),
  sharing: z.object({
    active: z.boolean(),
    starting: z.boolean(),
    viewers: z.number().int().nonnegative(),
    hasAudio: z.boolean(),
  }),
  clockOffsetMs: z.number(),
});
export type OffscreenState = z.infer<typeof offscreenStateSchema>;

export const EMPTY_OFFSCREEN_STATE: OffscreenState = {
  connection: "disconnected",
  error: null,
  roomId: null,
  participantId: null,
  paired: false,
  room: null,
  sharing: { active: false, starting: false, viewers: 0, hasAudio: false },
  clockOffsetMs: 0,
};

/** Everything the popup renders. */
export const popupStateSchema = z.object({
  session: offscreenStateSchema,
  netflix: netflixTabStatusSchema.nullable(),
  netflixTabOpen: z.boolean(),
  sharingTabId: z.number().int().nullable(),
});
export type PopupState = z.infer<typeof popupStateSchema>;

/** Context the background gives the Netflix content script. */
export const netflixContextSchema = z.object({
  /** Synchronize this tab (in a room, Netflix mode, and this is the room's Netflix tab). */
  active: z.boolean(),
  autoSync: z.boolean(),
  canControl: z.boolean(),
  clockOffsetMs: z.number(),
  playback: playbackStateSchema.nullable(),
});
export type NetflixContext = z.infer<typeof netflixContextSchema>;

export const INACTIVE_CONTEXT: NetflixContext = {
  active: false,
  autoSync: true,
  canControl: true,
  clockOffsetMs: 0,
  playback: null,
};

// ---------------------------------------------------------------------------
// Requests handled by the background worker
// ---------------------------------------------------------------------------

export const backgroundRequestSchema = z.discriminatedUnion("type", [
  z.object({ type: z.literal("popup:get-state") }),
  z.object({
    type: z.literal("popup:create-room"),
    displayName: displayNameSchema,
    mode: viewingModeSchema,
  }),
  z.object({
    type: z.literal("popup:join-room"),
    roomId: roomIdSchema,
    displayName: displayNameSchema,
  }),
  z.object({ type: z.literal("popup:pair"), code: pairingCodeSchema }),
  z.object({ type: z.literal("popup:leave") }),
  z.object({
    type: z.literal("popup:share-tab"),
    tabId: z.number().int().nonnegative(),
    audio: z.boolean(),
  }),
  z.object({ type: z.literal("popup:stop-share") }),
  z.object({ type: z.literal("popup:resync") }),
  z.object({ type: z.literal("popup:open-web") }),
  z.object({ type: z.literal("popup:open-netflix") }),
  z.object({ type: z.literal("bridge:request"), request: pageRequestSchema }),
  z.object({ type: z.literal("netflix:hello") }),
  z.object({ type: z.literal("netflix:command"), command: playbackCommandSchema }),
  z.object({ type: z.literal("netflix:ready"), status: playbackReadyRequestSchema }),
  z.object({
    type: z.literal("netflix:buffering"),
    buffering: z.boolean(),
    mediaId: mediaIdSchema.nullable(),
  }),
  z.object({ type: z.literal("netflix:status"), status: netflixTabStatusSchema }),
  z.object({ type: z.literal("offscreen:ready") }),
  z.object({ type: z.literal("offscreen:state"), state: offscreenStateSchema }),
  z.object({
    type: z.literal("offscreen:playback"),
    state: playbackStateSchema,
    origin: playbackOriginSchema.nullable(),
    force: z.boolean(),
  }),
  z.object({
    type: z.literal("offscreen:session"),
    roomId: roomIdSchema,
    sessionToken: sessionTokenSchema,
    paired: z.boolean(),
  }),
  z.object({ type: z.literal("offscreen:session-lost"), roomId: roomIdSchema.nullable() }),
]);
export type BackgroundRequest = z.infer<typeof backgroundRequestSchema>;

// ---------------------------------------------------------------------------
// Requests handled by the offscreen document
// ---------------------------------------------------------------------------

export const offscreenRequestSchema = z.discriminatedUnion("type", [
  shareBudgetRequestSchema,
  z.object({ type: z.literal("state:get") }),
  z.object({
    type: z.literal("session:resume"),
    roomId: roomIdSchema,
    sessionToken: sessionTokenSchema,
    paired: z.boolean(),
  }),
  z.object({ type: z.literal("session:pair"), code: pairingCodeSchema }),
  z.object({
    type: z.literal("session:create"),
    displayName: displayNameSchema,
    mode: viewingModeSchema,
  }),
  z.object({
    type: z.literal("session:join"),
    roomId: roomIdSchema,
    displayName: displayNameSchema,
  }),
  z.object({ type: z.literal("session:leave") }),
  z.object({ type: z.literal("session:disconnect") }),
  z.object({
    type: z.literal("share:start"),
    streamId: z.string().min(1).max(512),
    audio: z.boolean(),
    quality: qualitySettingsSchema,
  }),
  z.object({ type: z.literal("share:stop") }),
  z.object({ type: z.literal("netflix:command"), command: playbackCommandSchema }),
  z.object({ type: z.literal("netflix:ready"), status: playbackReadyRequestSchema }),
  z.object({
    type: z.literal("netflix:buffering"),
    buffering: z.boolean(),
    mediaId: mediaIdSchema.nullable(),
  }),
  z.object({ type: z.literal("room:resync") }),
]);
export type OffscreenRequest = z.infer<typeof offscreenRequestSchema>;

// ---------------------------------------------------------------------------
// Messages pushed to content scripts and the popup
// ---------------------------------------------------------------------------

export const netflixMessageSchema = z.discriminatedUnion("type", [
  z.object({ type: z.literal("context"), context: netflixContextSchema }),
  z.object({
    type: z.literal("playback"),
    state: playbackStateSchema,
    commandId: commandIdSchema.nullable(),
    force: z.boolean(),
  }),
]);
export type NetflixMessage = z.infer<typeof netflixMessageSchema>;

export const bridgeMessageSchema = z.object({
  type: z.literal("status"),
  status: extensionStatusSchema,
});
export type BridgeMessage = z.infer<typeof bridgeMessageSchema>;

export const popupMessageSchema = z.object({ type: z.literal("state"), state: popupStateSchema });
export type PopupMessage = z.infer<typeof popupMessageSchema>;

/** Envelope: every runtime message names its receiver so other contexts ignore it. */
export type Target = "background" | "offscreen" | "netflix" | "bridge" | "popup";
export interface Envelope<T> {
  to: Target;
  message: T;
}

export type Reply<T = unknown> = { ok: true; data: T } | { ok: false; error: string };

export function envelope<T>(to: Target, message: T): Envelope<T> {
  return { to, message };
}

/** Extracts and validates a message addressed to `to`; null for anything else. */
export function readEnvelope<S extends z.ZodType>(
  raw: unknown,
  to: Target,
  schema: S,
): z.infer<S> | null {
  if (!raw || typeof raw !== "object" || (raw as { to?: unknown }).to !== to) return null;
  const parsed = schema.safeParse((raw as { message?: unknown }).message);
  return parsed.success ? parsed.data : null;
}
