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
  /** Characters of the code that connects the extension to the Vibe app (40 random bits). */
  pairingCodeLength: 8,
  /** Longest chat message, in characters. */
  chatMessageMaxLength: 500,
  /** Chat messages a room remembers (the oldest are dropped). Kept in server memory only. */
  chatHistoryMax: 100,
} as const;

/**
 * From this many members, a call moves from the peer-to-peer mesh to the LiveKit SFU (when the
 * server has LiveKit configured). Below it, the call goes back to the mesh after a short delay.
 */
export const CALL_SFU_MIN_MEMBERS = 3;

export const DEFAULTS = {
  roomMaxParticipants: 2,
  roomExpirationMinutes: 30,
  participantReconnectGraceSeconds: 300,
  presenterReconnectGraceSeconds: 20,
  callReconnectGraceSeconds: 20,
  sessionTtlMinutes: 240,
  bufferingHoldTimeoutSeconds: 30,
} as const;

/** Without I, L, O and U: nothing in a code can be mistaken for something else. */
export const PAIRING_CODE_ALPHABET = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/** How long a code can be used. It works once. */
export const PAIRING_CODE_TTL_MS = 5 * 60_000;

/** Display name used when a participant does not supply one. */
export const DEFAULT_DISPLAY_NAME = "Guest";

/** Socket.IO path used by both server and clients. */
export const SOCKET_PATH = "/socket.io";
