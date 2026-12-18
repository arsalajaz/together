import { z } from "zod";
import { LIMITS } from "../constants";
import { clientKindSchema, participantIdSchema, sessionIdSchema } from "./common";

/** Identifies one client (web app or extension) of a participant. */
export const peerAddressSchema = z.object({
  participantId: participantIdSchema,
  client: clientKindSchema,
});

export type PeerAddress = z.infer<typeof peerAddressSchema>;

export function peerKey(address: PeerAddress): string {
  return `${address.participantId}:${address.client}`;
}

export function samePeer(
  a: PeerAddress | null | undefined,
  b: PeerAddress | null | undefined,
): boolean {
  return !!a && !!b && a.participantId === b.participantId && a.client === b.client;
}

export const sessionDescriptionSchema = z.object({
  type: z.enum(["offer", "answer"]),
  sdp: z.string().min(1).max(LIMITS.sdpMaxLength),
});

export const iceCandidateSchema = z.object({
  candidate: z.string().max(LIMITS.iceCandidateMaxLength),
  sdpMid: z.string().max(64).nullable().optional(),
  sdpMLineIndex: z.number().int().min(0).max(64).nullable().optional(),
  usernameFragment: z.string().max(256).nullable().optional(),
});

export type IceCandidatePayload = z.infer<typeof iceCandidateSchema>;

/**
 * Identifies one RTCPeerConnection pair inside a screen-sharing session. The presenter picks
 * a new id per peer connection; messages for another id are ignored, and a viewer that lost
 * its connection (e.g. after a reload) asks for a fresh one instead of renegotiating.
 */
export const connectionIdSchema = z
  .string()
  .regex(/^[A-Za-z0-9_-]{8,32}$/, "Invalid connection id");

/** Placeholder connection id used by a viewer that has no peer connection yet. */
export const NO_CONNECTION_ID = "00000000";

const signalBase = {
  sessionId: sessionIdSchema,
  connectionId: connectionIdSchema,
};

// Client → server (addressed with `to`).
export const offerRequestSchema = z.object({
  ...signalBase,
  to: peerAddressSchema,
  description: sessionDescriptionSchema.extend({ type: z.literal("offer") }),
});
export const answerRequestSchema = z.object({
  ...signalBase,
  to: peerAddressSchema,
  description: sessionDescriptionSchema.extend({ type: z.literal("answer") }),
});
export const iceCandidateRequestSchema = z.object({
  ...signalBase,
  to: peerAddressSchema,
  /** null signals end-of-candidates. */
  candidate: iceCandidateSchema.nullable(),
});
export const restartRequestSchema = z.object({
  ...signalBase,
  to: peerAddressSchema,
});
/** Directional camera ceilings. Only these coarse choices cross the signaling channel. */
export const callQualitySchema = z.object({
  sessionId: sessionIdSchema,
  to: peerAddressSchema,
  send: z.int().min(0).max(5),
  receive: z.int().min(0).max(5),
  congestion: z.int().min(0).max(5),
  // Detailed network limits for newer peers. The original 0–5 fields keep
  // their meaning for older clients (5 always means paused).
  sendNetwork: z.int().min(5).max(7).optional(),
  receiveNetwork: z.int().min(5).max(7).optional(),
});
export type CallQualityRequest = z.infer<typeof callQualitySchema>;
export type CallQualityMessage = Relayed<CallQualityRequest>;

export const disconnectRequestSchema = z.object({
  ...signalBase,
  to: peerAddressSchema,
});

export type OfferRequest = z.infer<typeof offerRequestSchema>;
export type AnswerRequest = z.infer<typeof answerRequestSchema>;
export type IceCandidateRequest = z.infer<typeof iceCandidateRequestSchema>;
export type RestartRequest = z.infer<typeof restartRequestSchema>;
export type DisconnectRequest = z.infer<typeof disconnectRequestSchema>;

// Server → client (carry `from` instead of `to`).
type Relayed<T extends { to: PeerAddress }> = Omit<T, "to"> & { from: PeerAddress };
export type OfferMessage = Relayed<OfferRequest>;
export type AnswerMessage = Relayed<AnswerRequest>;
export type IceCandidateMessage = Relayed<IceCandidateRequest>;
export type RestartMessage = Relayed<RestartRequest>;
export type DisconnectMessage = Relayed<DisconnectRequest>;

export interface IceServerConfig {
  urls: string[];
  username?: string;
  credential?: string;
}

export interface IceServersResponse {
  iceServers: IceServerConfig[];
  /** When the TURN credentials expire (ms since epoch); null without TURN. */
  expiresAt: number | null;
}
