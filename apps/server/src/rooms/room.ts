import {
  CLIENT_KINDS,
  type CallState,
  type ChatMessage,
  type ClientKind,
  type Participant,
  type ParticipantPlaybackStatus,
  type PlaybackState,
  type RoomSettings,
  type RoomState,
  type ScreenState,
  type ViewingMode,
} from "@vibe/shared";

export interface ConnectionRecord {
  socketId: string;
  connectedAt: number;
  /** An extension that was paired with a code. */
  paired: boolean;
}

/** Server-side participant record. `nonce` and socket ids never leave the server. */
export interface ParticipantRecord {
  id: string;
  displayName: string;
  joinedAt: number;
  /** Bound into session tokens; a new record (after removal) gets a new nonce. */
  nonce: string;
  /** Bound into the tokens of a paired extension instead. Null while there is no pairing. */
  pairingNonce: string | null;
  connections: Partial<Record<ClientKind, ConnectionRecord>>;
  disconnectedAt: number | null;
  /** When their own client went away, even if an extension is still there. */
  webDisconnectedAt: number | null;
  playback: ParticipantPlaybackStatus;
  lastReadyBroadcast: { at: number; driftMs: number | null; key: string };
}

export interface RoomRecord {
  id: string;
  ownerId: string | null;
  mode: ViewingMode;
  participants: Map<string, ParticipantRecord>;
  screen: ScreenState;
  /** When the presenter's capturing client disconnected (grace period running). */
  presenterDisconnectedAt: number | null;
  call: CallState;
  /** Call members whose web client disconnected, and when (grace period running). */
  callDisconnectedAt: Map<string, number>;
  /**
   * When a call on LiveKit became smaller than `CALL_SFU_MIN_MEMBERS`: it goes back to the mesh
   * once that has lasted a while, so someone leaving and rejoining does not move everyone twice.
   */
  callShrankAt: number | null;
  /** The current call's end-to-end encryption key (LiveKit with `LIVEKIT_E2EE`), never public. */
  callE2eeKey: string | null;
  /** Participants given LiveKit access for the current call: removed from LiveKit when they leave. */
  callLiveKitMembers: Set<string>;
  /** Recent chat messages, oldest first (at most `LIMITS.chatHistoryMax`). Memory only. */
  chat: ChatMessage[];
  playback: PlaybackState;
  settings: RoomSettings;
  createdAt: number;
  /** Set while no participant is connected. */
  emptySince: number | null;
  revision: number;
  /** Recently processed playback command ids (idempotency), insertion ordered. */
  processedCommands: Map<string, number>;
}

export const PROCESSED_COMMAND_LIMIT = 256;

export function isConnected(participant: ParticipantRecord): boolean {
  return CLIENT_KINDS.some((kind) => participant.connections[kind] !== undefined);
}

export function connectedClients(participant: ParticipantRecord): ClientKind[] {
  return CLIENT_KINDS.filter((kind) => participant.connections[kind] !== undefined);
}

export function isCallMember(room: RoomRecord, participantId: string): boolean {
  return room.call.members.some((member) => member.participantId === participantId);
}

export function hasConnectedParticipants(room: RoomRecord): boolean {
  for (const participant of room.participants.values()) {
    if (isConnected(participant)) return true;
  }
  return false;
}

export function toPublicParticipant(participant: ParticipantRecord): Participant {
  return {
    id: participant.id,
    displayName: participant.displayName,
    status: isConnected(participant) ? "connected" : "disconnected",
    clients: connectedClients(participant),
    joinedAt: participant.joinedAt,
    disconnectedAt: participant.disconnectedAt,
    playback: participant.playback,
  };
}

export function toPublicState(
  room: RoomRecord,
  now: number,
  limits: { expirationMs: number; participantLimit: number },
): RoomState {
  return {
    id: room.id,
    ownerId: room.ownerId,
    mode: room.mode,
    participants: [...room.participants.values()]
      .sort((a, b) => a.joinedAt - b.joinedAt)
      .map(toPublicParticipant),
    screen: room.screen,
    call: room.call,
    playback: room.playback,
    settings: room.settings,
    participantLimit: limits.participantLimit,
    createdAt: room.createdAt,
    expiresAt: room.emptySince === null ? null : room.emptySince + limits.expirationMs,
    revision: room.revision,
    serverTime: now,
  };
}
