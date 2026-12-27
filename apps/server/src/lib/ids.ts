import { randomBytes, randomInt } from "node:crypto";
import { LIMITS, PAIRING_CODE_ALPHABET } from "@vibe/shared";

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

/** A short code to read from one screen and type on another (40 bits, short-lived). */
export function generatePairingCode(): string {
  return Array.from(
    { length: LIMITS.pairingCodeLength },
    () => PAIRING_CODE_ALPHABET[randomInt(PAIRING_CODE_ALPHABET.length)],
  ).join("");
}

/** 72-bit chat message identifier (12 base64url chars). */
export function generateMessageId(): string {
  return randomBytes(9).toString("base64url");
}
