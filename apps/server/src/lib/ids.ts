import { randomBytes } from "node:crypto";

/** 128-bit room identifier (22 base64url chars); unguessable, used in invitation links. */
export function generateRoomId(): string {
  return randomBytes(16).toString("base64url");
}

/** 96-bit participant identifier (16 base64url chars). */
export function generateParticipantId(): string {
  return randomBytes(12).toString("base64url");
}

/** 96-bit screen-sharing session identifier. */
export function generateSessionId(): string {
  return randomBytes(12).toString("base64url");
}

/** Per-participant nonce bound into session tokens; rotating it revokes tokens. */
export function generateNonce(): string {
  return randomBytes(9).toString("base64url");
}

/** 72-bit chat message identifier (12 base64url chars). */
export function generateMessageId(): string {
  return randomBytes(9).toString("base64url");
}
