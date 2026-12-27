export const ERROR_CODES = [
  "VALIDATION_FAILED",
  "UNAUTHORIZED",
  "FORBIDDEN",
  "ROOM_NOT_FOUND",
  "ROOM_FULL",
  "ROOM_LOCKED",
  "SESSION_INVALID",
  "SESSION_EXPIRED",
  "SESSION_ACTIVE",
  "PAIRING_INVALID",
  "ALREADY_IN_ROOM",
  "NOT_IN_ROOM",
  "PARTICIPANT_NOT_FOUND",
  "RATE_LIMITED",
  "STALE_REVISION",
  "DUPLICATE_COMMAND",
  "WRONG_MODE",
  "PRESENTER_ACTIVE",
  "NO_ACTIVE_SESSION",
  "CALL_FULL",
  "NOT_IN_CALL",
  "INVALID_TARGET",
  "PROTOCOL_MISMATCH",
  "TURN_UNAVAILABLE",
  "LIVEKIT_UNAVAILABLE",
  "REMOVED_FROM_ROOM",
  "TIMEOUT",
  "DISCONNECTED",
  "INTERNAL_ERROR",
] as const;

export type ErrorCode = (typeof ERROR_CODES)[number];

export interface AppErrorShape {
  code: ErrorCode;
  message: string;
}

/** Error carrying a protocol error code; thrown server side and by the socket client. */
export class AppError extends Error implements AppErrorShape {
  readonly code: ErrorCode;

  constructor(code: ErrorCode, message?: string) {
    super(message ?? defaultErrorMessage(code));
    this.name = "AppError";
    this.code = code;
  }

  toJSON(): AppErrorShape {
    return { code: this.code, message: this.message };
  }
}

export function isAppError(value: unknown): value is AppError {
  return value instanceof AppError;
}

const MESSAGES: Record<ErrorCode, string> = {
  VALIDATION_FAILED: "That didn’t work. Check what you entered and try again.",
  UNAUTHORIZED: "You’re not in this room any more. Reload the page to rejoin.",
  FORBIDDEN: "You can’t do that right now.",
  ROOM_NOT_FOUND: "This room has closed, or the link isn’t quite right.",
  ROOM_FULL: "This room is full.",
  ROOM_LOCKED: "The host has locked this room.",
  SESSION_INVALID: "Your place in the room has expired. Join again with the link.",
  SESSION_EXPIRED: "Your place in the room has expired. Join again with the link.",
  SESSION_ACTIVE: "You’re already in this room in another tab.",
  PAIRING_INVALID: "That code isn’t right, or it has run out. Get a new one in the Vibe app.",
  ALREADY_IN_ROOM: "This connection already belongs to a room.",
  NOT_IN_ROOM: "Join a room first.",
  PARTICIPANT_NOT_FOUND: "That participant is no longer in the room.",
  RATE_LIMITED: "That’s a lot at once. Wait a moment, then try again.",
  STALE_REVISION: "Playback changed in the meantime.",
  DUPLICATE_COMMAND: "This command was already processed.",
  WRONG_MODE: "That isn’t available in this mode.",
  PRESENTER_ACTIVE: "Someone else is already sharing. Wait for them to stop first.",
  NO_ACTIVE_SESSION: "Nobody is sharing their screen right now.",
  CALL_FULL: "The call is full right now.",
  NOT_IN_CALL: "Join the call first.",
  INVALID_TARGET: "The target participant cannot receive this message.",
  PROTOCOL_MISMATCH: "Vibe was updated. Reload the page to continue.",
  TURN_UNAVAILABLE: "Connection helpers aren’t set up on this server.",
  LIVEKIT_UNAVAILABLE: "The call server isn’t available for this call right now.",
  REMOVED_FROM_ROOM: "You were removed from the room.",
  TIMEOUT: "Vibe took too long to answer. Check your connection and try again.",
  DISCONNECTED: "You’re offline. Check your internet connection.",
  INTERNAL_ERROR: "Something went wrong on our side. Try again in a moment.",
};

export function defaultErrorMessage(code: ErrorCode): string {
  return MESSAGES[code];
}
