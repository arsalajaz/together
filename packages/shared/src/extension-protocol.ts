/**
 * Messages exchanged between the Vibe web app and the browser extension.
 *
 * Transport: the page posts `PageEnvelope`s with window.postMessage; the extension's bridge
 * content script (only injected on trusted web-app origins) forwards them to the background
 * service worker and posts `ExtensionEnvelope`s back. Both sides validate every message.
 */
import { z } from "zod";
import {
  displayNameSchema,
  participantIdSchema,
  sessionIdSchema,
  roomIdSchema,
  sessionTokenSchema,
  viewingModeSchema,
} from "./schemas/common";

export const PAGE_SOURCE = "vibe:page";
export const EXTENSION_SOURCE = "vibe:extension";

const level = z.int().min(0).max(5);
export const sharePressureSchema = z.object({
  uplink: level,
  viewers: z.array(z.object({ participantId: participantIdSchema, level })).max(16),
});
export const shareBudgetRequestSchema = z.object({
  type: z.literal("share:budget"),
  sessionId: sessionIdSchema,
  pressure: sharePressureSchema,
});

export const pageRequestSchema = z.discriminatedUnion("type", [
  z.object({ type: z.literal("ping") }),
  shareBudgetRequestSchema,
  /** Share the page's participant session so the extension joins as the same participant. */
  z.object({
    type: z.literal("session:handoff"),
    roomId: roomIdSchema,
    sessionToken: sessionTokenSchema,
    displayName: displayNameSchema,
  }),
  /** Ask for a session the extension holds (room created/joined from the popup). */
  z.object({ type: z.literal("session:get"), roomId: roomIdSchema }),
  /** The page left the room: the extension should leave too. */
  z.object({ type: z.literal("session:clear"), roomId: roomIdSchema }),
  /** Open (or focus) a Netflix tab, optionally at a title. */
  z.object({ type: z.literal("netflix:open"), mediaUrl: z.url().nullable() }),
]);

export type PageRequest = z.infer<typeof pageRequestSchema>;

export const pageEnvelopeSchema = z.object({
  source: z.literal(PAGE_SOURCE),
  requestId: z.string().min(1).max(64),
  request: pageRequestSchema,
});

export type PageEnvelope = z.infer<typeof pageEnvelopeSchema>;

export const extensionStatusSchema = z.object({
  version: z.string(),
  connection: z.enum(["disconnected", "connecting", "connected", "error"]),
  roomId: roomIdSchema.nullable(),
  mode: viewingModeSchema.nullable(),
  netflix: z.object({
    tabOpen: z.boolean(),
    available: z.boolean(),
    phase: z.string().nullable(),
    mediaId: z.string().nullable(),
    title: z.string().nullable(),
    driftMs: z.number().nullable(),
  }),
  sharing: z.boolean(),
});

export type ExtensionStatus = z.infer<typeof extensionStatusSchema>;

export const extensionResponseSchema = z.discriminatedUnion("ok", [
  z.object({ ok: z.literal(true), data: z.unknown() }),
  z.object({ ok: z.literal(false), error: z.string() }),
]);

export type ExtensionResponse = z.infer<typeof extensionResponseSchema>;

export const extensionEnvelopeSchema = z.union([
  z.object({
    source: z.literal(EXTENSION_SOURCE),
    kind: z.literal("response"),
    requestId: z.string(),
    response: extensionResponseSchema,
  }),
  z.object({
    source: z.literal(EXTENSION_SOURCE),
    kind: z.literal("status"),
    status: extensionStatusSchema,
  }),
]);

export type ExtensionEnvelope = z.infer<typeof extensionEnvelopeSchema>;

export const sessionGetResponseSchema = z
  .object({ roomId: roomIdSchema, sessionToken: sessionTokenSchema })
  .nullable();
