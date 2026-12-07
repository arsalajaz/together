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
  VALIDATION_FAILED: "The request was invalid.",
  UNAUTHORIZED: "You are not part of this room.",
  FORBIDDEN: "You are not allowed to do that.",
  ROOM_NOT_FOUND: "This room does not exist or has expired.",
  ROOM_FULL: "This room is full.",
  ROOM_LOCKED: "This room is locked by its owner.",
  SESSION_INVALID: "Your session is no longer valid.",
  SESSION_EXPIRED: "Your session has expired.",
  SESSION_ACTIVE: "This session is already active in another tab.",
  ALREADY_IN_ROOM: "This connection already belongs to a room.",
  NOT_IN_ROOM: "Join a room first.",
  PARTICIPANT_NOT_FOUND: "That participant is no longer in the room.",
  RATE_LIMITED: "Too many requests. Slow down a little.",
  STALE_REVISION: "Playback changed in the meantime.",
  DUPLICATE_COMMAND: "This command was already processed.",
  WRONG_MODE: "That action is not available in the current viewing mode.",
  PRESENTER_ACTIVE: "Someone else is already sharing.",
  NO_ACTIVE_SESSION: "There is no active screen-sharing session.",
  CALL_FULL: "The call is full.",
  NOT_IN_CALL: "Join the call first.",
  INVALID_TARGET: "The target participant cannot receive this message.",
  PROTOCOL_MISMATCH: "Your app version is out of date. Reload the page.",
  TURN_UNAVAILABLE: "Relay servers are not configured.",
  REMOVED_FROM_ROOM: "You were removed from the room.",
  TIMEOUT: "The server did not respond in time.",
  DISCONNECTED: "Not connected to the server.",
  INTERNAL_ERROR: "Something went wrong on the server.",
};

export function defaultErrorMessage(code: ErrorCode): string {
  return MESSAGES[code];
}
