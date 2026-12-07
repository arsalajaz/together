/** Version of the Socket.IO protocol. Bumped on breaking event/payload changes. */
export const PROTOCOL_VERSION = 1;

export const LIMITS = {
  displayNameMaxLength: 32,
  titleMaxLength: 200,
  sessionTokenMaxLength: 512,
  sdpMaxLength: 48_000,
  iceCandidateMaxLength: 2_048,
  /** Hard ceiling for the configurable participant limit. */
  participantsHardMax: 16,
  /** Maximum Socket.IO message size in bytes (enforced server side). */
  socketMaxPayloadBytes: 96_000,
  playbackPositionMaxSeconds: 60 * 60 * 24,
  playbackRateMin: 0.25,
  playbackRateMax: 4,
  /**
   * Most people in one call. Calls are a peer-to-peer mesh: everyone sends their camera and
   * microphone to everyone else, so upload and encoder work grow with each member.
   */
  callMembersMax: 8,
} as const;

export const DEFAULTS = {
  roomMaxParticipants: 2,
  roomExpirationMinutes: 30,
  participantReconnectGraceSeconds: 300,
  presenterReconnectGraceSeconds: 20,
  callReconnectGraceSeconds: 20,
  sessionTtlMinutes: 240,
  bufferingHoldTimeoutSeconds: 30,
} as const;

/** Display name used when a participant does not supply one. */
export const DEFAULT_DISPLAY_NAME = "Guest";

/** Socket.IO path used by both server and clients. */
export const SOCKET_PATH = "/socket.io";
