import {
  AppError,
  CALL_SFU_MIN_MEMBERS,
  EMPTY_PARTICIPANT_PLAYBACK_STATUS,
  IDLE_CALL_STATE,
  IDLE_SCREEN_STATE,
  LIMITS,
  PAIRING_CODE_TTL_MS,
  initialPlaybackState,
  samePeer,
  type AppErrorShape,
  type CallMediaRequest,
  type CallState,
  type ChatHistoryResponse,
  type ChatMessage,
  type ClientKind,
  type IceServersResponse,
  type LiveKitAccess,
  type PairingCode,
  type ParticipantLeaveReason,
  type PeerAddress,
  type PlaybackReadyRequest,
  type PlaybackState,
  type RoomPreview,
  type RoomSettingsPatch,
  type RoomState,
  type ScreenQualityUpdateRequest,
  type ScreenStartRequest,
  type ScreenState,
  type ServerToClientEvents,
  type SessionGrant,
  type SessionRefreshResponse,
  type ViewingMode,
} from "@vibe/shared";
import { generateE2eeKey, type LiveKitGateway } from "../calls/livekit";
import type { ServerConfig } from "../config/env";
import type { Clock } from "../lib/clock";
import {
  generateMessageId,
  generateNonce,
  generatePairingCode,
  generateParticipantId,
  generateRoomId,
  generateSessionId,
} from "../lib/ids";
import type { SessionTokenService } from "../participants/session-tokens";
import { buildIceServers } from "../signaling/turn-credentials";
import {
  applyPlaybackCommand,
  endBufferingHold,
  releaseHold,
  startBufferingHold,
  systemPause,
  type PlaybackChange,
  type PlaybackCommandInput,
} from "../synchronization/playback-service";
import {
  hasConnectedParticipants,
  isCallMember,
  isConnected,
  toPublicParticipant,
  toPublicState,
  type ParticipantRecord,
  type RoomRecord,
} from "./room";
import type { RoomRepository } from "./room-repository";

type ServerEvent = keyof ServerToClientEvents;
type ServerPayload<E extends ServerEvent> = Parameters<ServerToClientEvents[E]>[0];

/** Side effects requested by the service; implemented by the Socket.IO gateway. */
export interface RoomEventSink {
  /** Broadcast an event to every connection in a room. */
  broadcast<E extends ServerEvent>(roomId: string, event: E, payload: ServerPayload<E>): void;
  /** Send an event to a single connection. */
  send<E extends ServerEvent>(socketId: string, event: E, payload: ServerPayload<E>): void;
  /** Subscribe a connection to room broadcasts. */
  joinChannel(socketId: string, roomId: string): void;
  /** Unsubscribe a connection from room broadcasts (voluntary leave). */
  leaveChannel(socketId: string, roomId: string): void;
  /** Remove a connection from the room (removed, replaced, room deleted) and disconnect it. */
  evict(socketId: string, roomId: string, error: AppErrorShape): void;
}

/** Identity of an authenticated connection. */
export interface ConnectionContext {
  roomId: string;
  participantId: string;
  client: ClientKind;
  socketId: string;
}

export interface RoomServiceDeps {
  config: ServerConfig;
  repository: RoomRepository;
  tokens: SessionTokenService;
  clock: Clock;
  sink: RoomEventSink;
  /** LiveKit, when configured: calls of `CALL_SFU_MIN_MEMBERS` or more move to it. */
  livekit?: LiveKitGateway | null;
  logger?: { info(obj: object, msg?: string): void; warn(obj: object, msg?: string): void };
}

const READY_BROADCAST_MIN_INTERVAL_MS = 2_000;
const READY_DRIFT_DELTA_MS = 150;

/** Whom a pairing code speaks for, until it is used or runs out. */
interface Pairing {
  roomId: string;
  participantId: string;
  expiresAt: number;
}

/**
 * How long a call on LiveKit must stay smaller than `CALL_SFU_MIN_MEMBERS` before it goes back to
 * the mesh. Someone who leaves (or reloads) and joins again soon does not move everyone twice.
 */
export const CALL_SFU_RELEASE_DELAY_MS = 15_000;

/**
 * Authoritative room state machine. All mutations go through this service, which validates
 * authorization, updates the repository and asks the sink to notify connections.
 */
export class RoomService {
  private readonly config: ServerConfig;
  private readonly repository: RoomRepository;
  private readonly tokens: SessionTokenService;
  private readonly clock: Clock;
  private readonly sink: RoomEventSink;
  private readonly livekit: LiveKitGateway | null;
  private readonly logger: RoomServiceDeps["logger"];
  /** socket id → connection identity. */
  private readonly connections = new Map<string, ConnectionContext>();
  /** Codes waiting to be typed into an extension. At most one per participant. */
  private readonly pairings = new Map<string, Pairing>();

  constructor(deps: RoomServiceDeps) {
    this.config = deps.config;
    this.repository = deps.repository;
    this.tokens = deps.tokens;
    this.clock = deps.clock;
    this.sink = deps.sink;
    this.livekit = deps.livekit ?? null;
    this.logger = deps.logger;
  }

  // -------------------------------------------------------------------------
  // Queries
  // -------------------------------------------------------------------------

  contextFor(socketId: string): ConnectionContext | null {
    return this.connections.get(socketId) ?? null;
  }

  requireContext(socketId: string): ConnectionContext {
    const ctx = this.connections.get(socketId);
    if (!ctx) throw new AppError("NOT_IN_ROOM");
    return ctx;
  }

  getPublicState(roomId: string): RoomState | null {
    const room = this.repository.get(roomId);
    return room ? this.publicState(room) : null;
  }

  stats(): { rooms: number; connections: number } {
    return { rooms: this.repository.count(), connections: this.connections.size };
  }

  // -------------------------------------------------------------------------
  // Joining
  // -------------------------------------------------------------------------

  createRoom(input: { displayName: string; client: ClientKind; socketId: string }): SessionGrant {
    this.assertUnbound(input.socketId);
    if (this.repository.count() >= this.config.rooms.maxRooms) {
      throw new AppError("ROOM_FULL", "The server has reached its room limit. Try again later.");
    }
    const now = this.clock.now();
    const room: RoomRecord = {
      id: generateRoomId(),
      ownerId: null,
      mode: "screen",
      participants: new Map(),
      screen: IDLE_SCREEN_STATE,
      presenterDisconnectedAt: null,
      call: IDLE_CALL_STATE,
      callDisconnectedAt: new Map(),
      callShrankAt: null,
      callE2eeKey: null,
      callLiveKitMembers: new Set(),
      chat: [],
      playback: initialPlaybackState(now),
      settings: {
        maxParticipants: this.config.rooms.defaultMaxParticipants,
        locked: false,
        hostOnlyControls: false,
        syncBuffering: true,
        autoSync: true,
      },
      createdAt: now,
      emptySince: null,
      revision: 0,
      processedCommands: new Map(),
    };
    const participant = this.newParticipant(input.displayName, now);
    room.participants.set(participant.id, participant);
    room.ownerId = participant.id;
    this.attach(room, participant, input.client, input.socketId, now);
    this.repository.save(room);
    this.logger?.info({ participants: 1 }, "room created");
    return this.grant(room, participant, input.client);
  }

  /** What an invitation page shows before joining (see `roomPreviewSchema`). Changes nothing. */
  previewRoom(roomId: string): RoomPreview {
    const room = this.requireRoom(roomId);
    const now = this.clock.now();
    // As in joinRoom: a place held past its reconnect grace is free for a newcomer.
    const pruning = hasConnectedParticipants(room);
    let participantCount = 0;
    for (const participant of room.participants.values()) {
      if (!(pruning && this.graceElapsed(participant, now))) participantCount++;
    }
    const host = room.ownerId ? room.participants.get(room.ownerId) : undefined;
    return {
      hostName: host?.displayName ?? null,
      participantCount,
      maxParticipants: room.settings.maxParticipants,
      mode: room.mode,
      locked: room.settings.locked,
      full: participantCount >= room.settings.maxParticipants,
      sharing: room.screen.status === "live",
      inCall: room.call.members.length,
    };
  }

  joinRoom(input: {
    roomId: string;
    displayName: string;
    client: ClientKind;
    socketId: string;
  }): SessionGrant {
    this.assertUnbound(input.socketId);
    const room = this.requireRoom(input.roomId);
    const now = this.clock.now();
    if (room.settings.locked) throw new AppError("ROOM_LOCKED");
    if (room.participants.size >= room.settings.maxParticipants) {
      // Free slots held by participants whose reconnect grace already elapsed.
      this.pruneTimedOut(room, now, true);
      if (room.participants.size >= room.settings.maxParticipants) throw new AppError("ROOM_FULL");
    }
    const participant = this.newParticipant(input.displayName, now);
    room.participants.set(participant.id, participant);
    if (!room.ownerId || !room.participants.has(room.ownerId)) room.ownerId = participant.id;
    this.attach(room, participant, input.client, input.socketId, now);
    this.sink.broadcast(room.id, "participant:joined", {
      participant: toPublicParticipant(participant),
    });
    this.commit(room);
    return this.grant(room, participant, input.client);
  }

  resumeRoom(input: {
    roomId: string;
    sessionToken: string;
    client: ClientKind;
    exclusive: boolean;
    socketId: string;
  }): SessionGrant {
    const claims = this.tokens.verify(input.sessionToken);
    if (claims.roomId !== input.roomId) throw new AppError("SESSION_INVALID");
    const room = this.requireRoom(input.roomId);
    const participant = room.participants.get(claims.participantId);
    if (!participant) throw new AppError("SESSION_INVALID");
    const paired = claims.client !== undefined;
    if (paired) {
      // A paired extension stays one: its token never becomes the person's own client.
      if (claims.client !== input.client || participant.pairingNonce !== claims.nonce)
        throw new AppError("SESSION_INVALID");
    } else if (participant.nonce !== claims.nonce) {
      throw new AppError("SESSION_INVALID");
    }

    const bound = this.connections.get(input.socketId);
    if (bound) {
      if (
        bound.roomId === room.id &&
        bound.participantId === participant.id &&
        bound.client === input.client
      ) {
        return this.grant(room, participant, input.client);
      }
      throw new AppError("ALREADY_IN_ROOM");
    }

    if (participant.connections[input.client] && input.exclusive)
      throw new AppError("SESSION_ACTIVE");
    return this.take(room, participant, input.client, input.socketId, paired);
  }

  /** Connects a client as an existing participant, in place of one of the same kind. */
  private take(
    room: RoomRecord,
    participant: ParticipantRecord,
    client: ClientKind,
    socketId: string,
    paired: boolean,
  ): SessionGrant {
    const existing = participant.connections[client];
    if (existing) {
      this.connections.delete(existing.socketId);
      delete participant.connections[client];
      this.sink.evict(existing.socketId, room.id, {
        code: "SESSION_ACTIVE",
        message: "This session was opened in another tab or window.",
      });
    }

    const wasConnected = isConnected(participant);
    this.attach(room, participant, client, socketId, this.clock.now(), paired);
    if (
      room.screen.status === "live" &&
      room.screen.presenterId === participant.id &&
      room.screen.presenterClient === client
    ) {
      room.presenterDisconnectedAt = null;
    }
    if (!wasConnected)
      this.sink.broadcast(room.id, "participant:reconnected", { participantId: participant.id });
    this.commit(room);
    return this.grant(room, participant, client);
  }

  refreshSession(ctx: ConnectionContext): SessionRefreshResponse {
    const { room, participant } = this.requireMember(ctx);
    const { sessionToken, sessionExpiresAt } = this.issueToken(room, participant, ctx.client);
    return { sessionToken, sessionExpiresAt };
  }

  // -------------------------------------------------------------------------
  // Pairing: the Vibe app has no browser to hand its session to, so the person carries a code
  // -------------------------------------------------------------------------

  /** A code that connects one extension to this participant. Replaces the one before. */
  createPairing(ctx: ConnectionContext): PairingCode {
    const { room, participant } = this.requireMember(ctx);
    if (ctx.client !== "web") throw new AppError("FORBIDDEN");
    this.forgetPairingCode(participant.id);
    let code = generatePairingCode();
    while (this.pairings.has(code)) code = generatePairingCode();
    const expiresAt = this.clock.now() + PAIRING_CODE_TTL_MS;
    this.pairings.set(code, { roomId: room.id, participantId: participant.id, expiresAt });
    return { code, expiresAt };
  }

  /**
   * Connects an extension as whoever made the code. What it gets is good for an extension only
   * and ends with the pairing. The person's place in the room is still the one they had.
   */
  redeemPairing(input: { code: string; socketId: string }): SessionGrant {
    this.assertUnbound(input.socketId);
    const pairing = this.pairings.get(input.code);
    this.pairings.delete(input.code);
    if (!pairing || pairing.expiresAt <= this.clock.now()) throw new AppError("PAIRING_INVALID");
    const room = this.repository.get(pairing.roomId);
    const participant = room?.participants.get(pairing.participantId);
    if (!room || !participant) throw new AppError("PAIRING_INVALID");
    participant.pairingNonce = generateNonce();
    return this.take(room, participant, "extension", input.socketId, true);
  }

  /** Disconnects a paired extension for good, from either side. Harmless without one. */
  endPairing(ctx: ConnectionContext): void {
    const { room, participant } = this.requireMember(ctx);
    if (ctx.client === "web") {
      this.forgetPairingCode(participant.id);
    } else if (!participant.connections.extension?.paired) {
      throw new AppError("FORBIDDEN");
    }
    if (participant.pairingNonce === null) return;
    participant.pairingNonce = null;
    const connection = participant.connections.extension;
    if (!connection?.paired) return;
    if (ctx.client === "extension") this.sink.leaveChannel(ctx.socketId, room.id);
    else
      this.sink.evict(connection.socketId, room.id, {
        code: "SESSION_INVALID",
        message: "The Vibe app disconnected this extension.",
      });
    // Nothing to wait for: what it shared ends now.
    if (
      samePeer(this.presenterAddress(room), { participantId: participant.id, client: "extension" })
    )
      this.endScreen(room);
    this.detachSocket(connection.socketId);
  }

  private forgetPairingCode(participantId: string): void {
    for (const [code, pairing] of this.pairings) {
      if (pairing.participantId === participantId) this.pairings.delete(code);
    }
  }

  /** A socket disconnected (network loss, tab closed). Not a permanent departure. */
  detachSocket(socketId: string): void {
    const ctx = this.connections.get(socketId);
    if (!ctx) return;
    this.connections.delete(socketId);
    const room = this.repository.get(ctx.roomId);
    const participant = room?.participants.get(ctx.participantId);
    if (!room || !participant) return;
    if (participant.connections[ctx.client]?.socketId !== socketId) return;

    const now = this.clock.now();
    delete participant.connections[ctx.client];

    if (ctx.client === "extension") this.resetPlaybackStatus(room, participant, now);
    if (
      room.screen.status === "live" &&
      room.screen.presenterId === participant.id &&
      room.screen.presenterClient === ctx.client
    ) {
      room.presenterDisconnectedAt = now;
    }
    if (ctx.client === "web") participant.webDisconnectedAt = now;
    // Calls run in the web client. Keep the seat for a short grace so a brief network drop does
    // not tear down the other members' working peer connections.
    if (ctx.client === "web" && isCallMember(room, participant.id)) {
      room.callDisconnectedAt.set(participant.id, now);
    }
    if (!isConnected(participant)) {
      participant.disconnectedAt = now;
      this.sink.broadcast(room.id, "participant:disconnected", { participantId: participant.id });
    }
    if (!hasConnectedParticipants(room)) room.emptySince = now;
    this.commit(room);
  }

  /** Explicit, permanent departure. A paired extension only takes itself out. */
  leave(ctx: ConnectionContext): void {
    const { room, participant } = this.requireMember(ctx);
    if (participant.connections[ctx.client]?.paired) {
      this.endPairing(ctx);
      return;
    }
    this.connections.delete(ctx.socketId);
    delete participant.connections[ctx.client];
    this.sink.leaveChannel(ctx.socketId, room.id);
    this.removeParticipant(room, participant, "left", this.clock.now());
  }

  // -------------------------------------------------------------------------
  // Room management
  // -------------------------------------------------------------------------

  changeMode(ctx: ConnectionContext, mode: ViewingMode): void {
    const { room } = this.requireMember(ctx);
    this.assertControl(room, ctx.participantId);
    if (room.mode === mode) return;
    const now = this.clock.now();
    if (room.mode === "screen" && room.screen.status === "live") this.endScreen(room);
    if (room.mode === "netflix") {
      const change = systemPause(room, now);
      if (change) this.broadcastPlayback(room, change);
    }
    room.mode = mode;
    this.commit(room);
  }

  updateSettings(ctx: ConnectionContext, patch: RoomSettingsPatch): void {
    const { room } = this.requireMember(ctx);
    this.assertOwner(room, ctx.participantId);
    if (patch.maxParticipants !== undefined) {
      if (patch.maxParticipants > this.config.rooms.participantLimit) {
        throw new AppError(
          "VALIDATION_FAILED",
          `This server allows at most ${this.config.rooms.participantLimit} participants.`,
        );
      }
      if (patch.maxParticipants < room.participants.size) {
        throw new AppError(
          "VALIDATION_FAILED",
          "The limit cannot be lower than the current participant count.",
        );
      }
    }
    room.settings = { ...room.settings, ...patch };
    if (patch.syncBuffering === false && room.playback.hold) {
      const change = releaseHold(room, this.clock.now());
      if (change) this.broadcastPlayback(room, change);
    }
    this.commit(room);
  }

  transferOwnership(ctx: ConnectionContext, targetId: string): void {
    const { room } = this.requireMember(ctx);
    this.assertOwner(room, ctx.participantId);
    if (!room.participants.has(targetId)) throw new AppError("PARTICIPANT_NOT_FOUND");
    if (targetId === room.ownerId) return;
    room.ownerId = targetId;
    this.commit(room);
  }

  setLocked(ctx: ConnectionContext, locked: boolean): void {
    const { room } = this.requireMember(ctx);
    this.assertOwner(room, ctx.participantId);
    room.settings = { ...room.settings, locked };
    this.commit(room);
  }

  updateParticipant(ctx: ConnectionContext, displayName: string): void {
    const { room, participant } = this.requireMember(ctx);
    if (participant.displayName === displayName) return;
    participant.displayName = displayName;
    this.sink.broadcast(room.id, "participant:updated", {
      participant: toPublicParticipant(participant),
    });
    this.commit(room);
  }

  kickParticipant(ctx: ConnectionContext, targetId: string): void {
    const { room } = this.requireMember(ctx);
    this.assertOwner(room, ctx.participantId);
    if (targetId === ctx.participantId)
      throw new AppError("INVALID_TARGET", "Use “Leave room” to leave.");
    const target = room.participants.get(targetId);
    if (!target) throw new AppError("PARTICIPANT_NOT_FOUND");
    this.removeParticipant(room, target, "removed", this.clock.now());
  }

  // -------------------------------------------------------------------------
  // Playback (Netflix Party)
  // -------------------------------------------------------------------------

  playbackCommand(ctx: ConnectionContext, command: PlaybackCommandInput): { state: PlaybackState } {
    const { room } = this.requireMember(ctx);
    if (room.mode !== "netflix") throw new AppError("WRONG_MODE");
    this.assertControl(room, ctx.participantId);
    const change = applyPlaybackCommand(room, ctx.participantId, command, this.clock.now());
    if (change) this.broadcastPlayback(room, change);
    this.repository.save(room);
    return { state: room.playback };
  }

  syncRequest(ctx: ConnectionContext, scope: "self" | "all"): { state: PlaybackState } {
    const { room } = this.requireMember(ctx);
    if (scope === "all") {
      if (room.mode !== "netflix") throw new AppError("WRONG_MODE");
      this.assertControl(room, ctx.participantId);
      this.sink.broadcast(room.id, "netflix:sync:response", {
        state: room.playback,
        requestedBy: ctx.participantId,
      });
    }
    return { state: room.playback };
  }

  reportPlaybackStatus(ctx: ConnectionContext, status: PlaybackReadyRequest): void {
    const { room, participant } = this.requireMember(ctx);
    const now = this.clock.now();
    participant.playback = { ...participant.playback, ...status, updatedAt: now };
    this.maybeBroadcastReady(room, participant, now, false);
  }

  bufferingChanged(ctx: ConnectionContext, buffering: boolean, mediaId: string | null): void {
    const { room, participant } = this.requireMember(ctx);
    const now = this.clock.now();
    if (participant.playback.buffering !== buffering) {
      participant.playback = { ...participant.playback, buffering, updatedAt: now };
      this.sink.broadcast(
        room.id,
        buffering ? "netflix:buffering:start" : "netflix:buffering:end",
        {
          participantId: participant.id,
        },
      );
      this.maybeBroadcastReady(room, participant, now, true);
    }
    const change = buffering
      ? startBufferingHold(room, participant.id, mediaId, now)
      : endBufferingHold(room, participant.id, now);
    if (change) this.broadcastPlayback(room, change);
    this.repository.save(room);
  }

  // -------------------------------------------------------------------------
  // Screen sharing
  // -------------------------------------------------------------------------

  startScreen(ctx: ConnectionContext, request: ScreenStartRequest): ScreenState {
    const { room } = this.requireMember(ctx);
    if (room.mode !== "screen") throw new AppError("WRONG_MODE");
    const self: PeerAddress = { participantId: ctx.participantId, client: ctx.client };
    if (room.screen.status === "live" && !samePeer(this.presenterAddress(room), self)) {
      throw new AppError("PRESENTER_ACTIVE");
    }
    room.screen = {
      status: "live",
      sessionId: generateSessionId(),
      presenterId: ctx.participantId,
      presenterClient: ctx.client,
      source: request.source,
      audio: request.audio,
      quality: request.quality,
      startedAt: this.clock.now(),
      invitedPresenterId: null,
    };
    room.presenterDisconnectedAt = null;
    this.sink.broadcast(room.id, "screen:state", { screen: room.screen });
    this.commit(room);
    return room.screen;
  }

  stopScreen(ctx: ConnectionContext, sessionId: string): void {
    const { room } = this.requireMember(ctx);
    if (room.screen.status !== "live" || room.screen.sessionId !== sessionId)
      throw new AppError("NO_ACTIVE_SESSION");
    if (room.screen.presenterId !== ctx.participantId && room.ownerId !== ctx.participantId) {
      throw new AppError("FORBIDDEN");
    }
    this.endScreen(room);
    this.commit(room);
  }

  changePresenter(ctx: ConnectionContext, targetId: string): void {
    const { room } = this.requireMember(ctx);
    if (room.mode !== "screen") throw new AppError("WRONG_MODE");
    const current = room.screen.status === "live" ? room.screen.presenterId : null;
    const allowed =
      room.ownerId === ctx.participantId || current === ctx.participantId || current === null;
    if (!allowed) throw new AppError("FORBIDDEN");
    const target = room.participants.get(targetId);
    if (!target || !isConnected(target)) throw new AppError("PARTICIPANT_NOT_FOUND");
    if (current === targetId) return;
    if (room.screen.status === "live") this.endScreen(room);
    room.screen = { ...room.screen, invitedPresenterId: targetId };
    this.sink.broadcast(room.id, "screen:state", { screen: room.screen });
    this.sink.broadcast(room.id, "screen:presenter:change", {
      fromParticipantId: current ?? ctx.participantId,
      toParticipantId: targetId,
    });
    this.commit(room);
  }

  updateScreenQuality(ctx: ConnectionContext, request: ScreenQualityUpdateRequest): ScreenState {
    const { room } = this.requireMember(ctx);
    if (room.screen.status !== "live" || room.screen.sessionId !== request.sessionId) {
      throw new AppError("NO_ACTIVE_SESSION");
    }
    if (
      !samePeer(this.presenterAddress(room), {
        participantId: ctx.participantId,
        client: ctx.client,
      })
    ) {
      throw new AppError("FORBIDDEN");
    }
    room.screen = {
      ...room.screen,
      quality: request.quality,
      audio: request.audio ?? room.screen.audio,
      source: request.source ?? room.screen.source,
    };
    this.sink.broadcast(room.id, "screen:state", { screen: room.screen });
    this.commit(room);
    return room.screen;
  }

  // -------------------------------------------------------------------------
  // Calls
  // -------------------------------------------------------------------------

  /**
   * Joins the room's call, starting it when nobody is in it yet. Calling it again as a member
   * updates the media flags; a client that reconnected uses this to reclaim its seat.
   */
  joinCall(ctx: ConnectionContext, media: CallMediaRequest): CallState {
    const { room } = this.requireMember(ctx);
    if (ctx.client !== "web")
      throw new AppError("FORBIDDEN", "Calls work on the Vibe website, not in the extension.");
    room.callDisconnectedAt.delete(ctx.participantId);
    const existing = room.call.members.find((m) => m.participantId === ctx.participantId);
    if (existing) {
      if (existing.audio === media.audio && existing.video === media.video) return room.call;
      this.setCallMedia(room, ctx.participantId, media);
      return room.call;
    }
    if (room.call.members.length >= LIMITS.callMembersMax) throw new AppError("CALL_FULL");
    const now = this.clock.now();
    room.call = {
      ...room.call,
      sessionId: room.call.sessionId ?? generateSessionId(),
      startedAt: room.call.startedAt ?? now,
      members: [
        ...room.call.members,
        { participantId: ctx.participantId, audio: media.audio, video: media.video, joinedAt: now },
      ],
    };
    this.updateCallTransport(room);
    this.sink.broadcast(room.id, "call:state", { call: room.call });
    this.commit(room);
    return room.call;
  }

  /** Leaves the call. The call ends when its last member leaves. Leaving twice is harmless. */
  leaveCall(ctx: ConnectionContext): void {
    const { room } = this.requireMember(ctx);
    if (this.removeCallMember(room, ctx.participantId)) this.commit(room);
  }

  /** A member turned their microphone or camera on or off. */
  updateCallMedia(ctx: ConnectionContext, media: CallMediaRequest): void {
    const { room } = this.requireMember(ctx);
    if (ctx.client !== "web" || !isCallMember(room, ctx.participantId))
      throw new AppError("NOT_IN_CALL");
    this.setCallMedia(room, ctx.participantId, media);
  }

  /**
   * Authorizes a WebRTC signaling message and resolves the recipient's socket. Signaling is
   * allowed within the current screen-sharing session (between the presenter and another
   * participant's client) or within the current call (between the web clients of two members).
   */
  routeSignal(
    ctx: ConnectionContext,
    sessionId: string,
    to: PeerAddress,
    callOnly = false,
  ): { socketId: string; from: PeerAddress } {
    const { room } = this.requireMember(ctx);
    const call = room.call.sessionId !== null && room.call.sessionId === sessionId;
    const screen = room.screen.status === "live" && room.screen.sessionId === sessionId;
    if (!call && (callOnly || !screen)) throw new AppError("NO_ACTIVE_SESSION");
    const from: PeerAddress = { participantId: ctx.participantId, client: ctx.client };
    if (to.participantId === from.participantId) throw new AppError("INVALID_TARGET");
    if (call) {
      const members =
        from.client === "web" &&
        to.client === "web" &&
        isCallMember(room, from.participantId) &&
        isCallMember(room, to.participantId);
      if (!members) throw new AppError("FORBIDDEN");
    } else {
      const presenter = this.presenterAddress(room);
      if (!samePeer(presenter, from) && !samePeer(presenter, to)) throw new AppError("FORBIDDEN");
    }
    const target = room.participants.get(to.participantId);
    const connection = target?.connections[to.client];
    if (!connection) throw new AppError("INVALID_TARGET");
    return { socketId: connection.socketId, from };
  }

  /**
   * Credentials for the call's LiveKit room. Only for a member's web client, and only while the
   * call runs on LiveKit. The member is removed from LiveKit when they leave the call.
   */
  liveKitAccess(ctx: ConnectionContext): LiveKitAccess {
    const { room } = this.requireMember(ctx);
    if (ctx.client !== "web" || !isCallMember(room, ctx.participantId))
      throw new AppError("NOT_IN_CALL");
    const sessionId = room.call.sessionId;
    if (!this.livekit || room.call.transport !== "livekit" || !sessionId)
      throw new AppError("LIVEKIT_UNAVAILABLE");
    room.callLiveKitMembers.add(ctx.participantId);
    return this.livekit.access({
      callSessionId: sessionId,
      participantId: ctx.participantId,
      e2eeKey: room.callE2eeKey,
      nowMs: this.clock.now(),
    });
  }

  iceServers(ctx: ConnectionContext): IceServersResponse {
    this.requireMember(ctx);
    return buildIceServers(this.config.ice, ctx.participantId, this.clock.now());
  }

  // -------------------------------------------------------------------------
  // Chat (memory only: messages last as long as the room, and are never logged)
  // -------------------------------------------------------------------------

  sendChat(ctx: ConnectionContext, text: string): ChatMessage {
    const { room, participant } = this.requireMember(ctx);
    const message: ChatMessage = {
      id: generateMessageId(),
      participantId: participant.id,
      displayName: participant.displayName,
      text,
      sentAt: this.clock.now(),
    };
    room.chat.push(message);
    if (room.chat.length > LIMITS.chatHistoryMax) {
      room.chat.splice(0, room.chat.length - LIMITS.chatHistoryMax);
    }
    this.repository.save(room);
    this.sink.broadcast(room.id, "chat:message", { message });
    return message;
  }

  chatHistory(ctx: ConnectionContext): ChatHistoryResponse {
    const { room } = this.requireMember(ctx);
    return { messages: [...room.chat] };
  }

  // -------------------------------------------------------------------------
  // Timers
  // -------------------------------------------------------------------------

  /** Periodic maintenance: expiry, reconnect grace periods, presenter grace, buffering holds. */
  sweep(): void {
    const now = this.clock.now();
    for (const [code, pairing] of this.pairings) {
      if (pairing.expiresAt <= now) this.pairings.delete(code);
    }
    for (const room of [...this.repository.all()]) {
      if (room.emptySince !== null && now - room.emptySince >= this.config.rooms.expirationMs) {
        this.deleteRoom(room);
        continue;
      }
      let changed = this.pruneTimedOut(room, now, false);

      if (
        room.screen.status === "live" &&
        room.presenterDisconnectedAt !== null &&
        now - room.presenterDisconnectedAt >= this.config.rooms.presenterGraceMs
      ) {
        this.endScreen(room);
        changed = true;
      }

      for (const [participantId, since] of room.callDisconnectedAt) {
        if (now - since >= this.config.rooms.callGraceMs) {
          if (this.removeCallMember(room, participantId)) changed = true;
        }
      }

      if (
        room.call.transport === "livekit" &&
        room.callShrankAt !== null &&
        now - room.callShrankAt >= CALL_SFU_RELEASE_DELAY_MS
      ) {
        // Small again for a while: back to peer to peer. Members move over on their own.
        room.callShrankAt = null;
        room.call = { ...room.call, transport: "mesh" };
        this.sink.broadcast(room.id, "call:state", { call: room.call });
        changed = true;
      }

      const hold = room.playback.hold;
      if (hold && now - hold.startedAt >= this.config.rooms.bufferingHoldTimeoutMs) {
        const change = releaseHold(room, now);
        if (change) this.broadcastPlayback(room, change);
        this.repository.save(room);
      }

      if (changed) this.commit(room);
    }
  }

  /** Close every room (graceful shutdown). */
  shutdown(): void {
    for (const room of [...this.repository.all()]) this.deleteRoom(room);
  }

  // -------------------------------------------------------------------------
  // Internals
  // -------------------------------------------------------------------------

  private newParticipant(displayName: string, now: number): ParticipantRecord {
    return {
      id: generateParticipantId(),
      displayName,
      joinedAt: now,
      nonce: generateNonce(),
      pairingNonce: null,
      connections: {},
      disconnectedAt: null,
      webDisconnectedAt: null,
      playback: { ...EMPTY_PARTICIPANT_PLAYBACK_STATUS, updatedAt: now },
      lastReadyBroadcast: { at: 0, driftMs: null, key: "" },
    };
  }

  private attach(
    room: RoomRecord,
    participant: ParticipantRecord,
    client: ClientKind,
    socketId: string,
    now: number,
    paired = false,
  ): void {
    participant.connections[client] = { socketId, connectedAt: now, paired };
    participant.disconnectedAt = null;
    if (client === "web") participant.webDisconnectedAt = null;
    room.emptySince = null;
    this.connections.set(socketId, {
      roomId: room.id,
      participantId: participant.id,
      client,
      socketId,
    });
    this.sink.joinChannel(socketId, room.id);
  }

  private grant(
    room: RoomRecord,
    participant: ParticipantRecord,
    client: ClientKind,
  ): SessionGrant {
    return {
      roomId: room.id,
      participantId: participant.id,
      ...this.issueToken(room, participant, client),
      state: this.publicState(room),
    };
  }

  /** What one of a participant's connections needs to come back. */
  private issueToken(
    room: RoomRecord,
    participant: ParticipantRecord,
    client: ClientKind,
  ): SessionRefreshResponse {
    const paired = participant.connections[client]?.paired && participant.pairingNonce !== null;
    const { token, expiresAt } = this.tokens.issue({
      roomId: room.id,
      participantId: participant.id,
      ...(paired ? { nonce: participant.pairingNonce!, client } : { nonce: participant.nonce }),
    });
    return { sessionToken: token, sessionExpiresAt: expiresAt };
  }

  private publicState(room: RoomRecord): RoomState {
    return toPublicState(room, this.clock.now(), this.config.rooms);
  }

  /** Bumps the room revision, persists, and broadcasts the full state. */
  private commit(room: RoomRecord): void {
    room.revision += 1;
    this.repository.save(room);
    this.sink.broadcast(room.id, "room:state", this.publicState(room));
  }

  private broadcastPlayback(room: RoomRecord, change: PlaybackChange): void {
    this.sink.broadcast(room.id, "netflix:state", { state: change.state, origin: change.origin });
  }

  private requireRoom(roomId: string): RoomRecord {
    const room = this.repository.get(roomId);
    if (!room) throw new AppError("ROOM_NOT_FOUND");
    return room;
  }

  private requireMember(ctx: ConnectionContext): {
    room: RoomRecord;
    participant: ParticipantRecord;
  } {
    const room = this.repository.get(ctx.roomId);
    const participant = room?.participants.get(ctx.participantId);
    if (!room || !participant || participant.connections[ctx.client]?.socketId !== ctx.socketId) {
      this.connections.delete(ctx.socketId);
      throw new AppError("UNAUTHORIZED");
    }
    return { room, participant };
  }

  private assertUnbound(socketId: string): void {
    if (this.connections.has(socketId)) throw new AppError("ALREADY_IN_ROOM");
  }

  private assertOwner(room: RoomRecord, participantId: string): void {
    if (room.ownerId !== participantId)
      throw new AppError("FORBIDDEN", "Only the host can do that.");
  }

  /** Playback and mode control: anyone, unless host-only controls are enabled. */
  private assertControl(room: RoomRecord, participantId: string): void {
    if (room.settings.hostOnlyControls && room.ownerId !== participantId) {
      throw new AppError("FORBIDDEN", "Only the host can control playback in this room.");
    }
  }

  private presenterAddress(room: RoomRecord): PeerAddress | null {
    if (room.screen.status !== "live" || !room.screen.presenterId || !room.screen.presenterClient)
      return null;
    return { participantId: room.screen.presenterId, client: room.screen.presenterClient };
  }

  private endScreen(room: RoomRecord): void {
    room.screen = { ...IDLE_SCREEN_STATE, invitedPresenterId: room.screen.invitedPresenterId };
    room.presenterDisconnectedAt = null;
    this.sink.broadcast(room.id, "screen:state", { screen: room.screen });
  }

  private setCallMedia(room: RoomRecord, participantId: string, media: CallMediaRequest): void {
    const member = room.call.members.find((m) => m.participantId === participantId);
    if (!member || (member.audio === media.audio && member.video === media.video)) return;
    room.call = {
      ...room.call,
      members: room.call.members.map((m) =>
        m.participantId === participantId ? { ...m, audio: media.audio, video: media.video } : m,
      ),
    };
    this.sink.broadcast(room.id, "call:state", { call: room.call });
    this.commit(room);
  }

  /** Removes a call member and broadcasts the call state. Returns false if they were not in it. */
  private removeCallMember(room: RoomRecord, participantId: string): boolean {
    room.callDisconnectedAt.delete(participantId);
    if (!isCallMember(room, participantId)) return false;
    // Their own client disconnects from LiveKit when it leaves; this makes sure of it (a removed
    // participant must not keep receiving the call).
    if (room.callLiveKitMembers.delete(participantId) && room.call.sessionId) {
      this.livekit?.removeParticipant(room.call.sessionId, participantId);
    }
    const members = room.call.members.filter((m) => m.participantId !== participantId);
    if (members.length === 0) {
      room.call = IDLE_CALL_STATE;
      room.callShrankAt = null;
      room.callE2eeKey = null;
      room.callLiveKitMembers.clear();
    } else {
      room.call = { ...room.call, members };
      this.updateCallTransport(room);
    }
    this.sink.broadcast(room.id, "call:state", { call: room.call });
    return true;
  }

  /**
   * Moves a call to LiveKit as soon as it reaches `CALL_SFU_MIN_MEMBERS` (when LiveKit is
   * configured). A call that gets smaller is moved back by `sweep` after a delay.
   */
  private updateCallTransport(room: RoomRecord): void {
    const large = room.call.members.length >= CALL_SFU_MIN_MEMBERS;
    if (large) {
      room.callShrankAt = null;
      if (this.livekit && room.call.transport === "mesh") {
        room.call = { ...room.call, transport: "livekit" };
        if (this.livekit.e2ee && !room.callE2eeKey) room.callE2eeKey = generateE2eeKey();
      }
    } else if (room.call.transport === "livekit" && room.callShrankAt === null) {
      room.callShrankAt = this.clock.now();
    }
  }

  private resetPlaybackStatus(room: RoomRecord, participant: ParticipantRecord, now: number): void {
    participant.playback = { ...EMPTY_PARTICIPANT_PLAYBACK_STATUS, updatedAt: now };
    this.maybeBroadcastReady(room, participant, now, true);
    const change = endBufferingHold(room, participant.id, now);
    if (change) this.broadcastPlayback(room, change);
  }

  private maybeBroadcastReady(
    room: RoomRecord,
    participant: ParticipantRecord,
    now: number,
    force: boolean,
  ): void {
    const p = participant.playback;
    const key = `${p.available}|${p.ready}|${p.buffering}|${p.mediaId}|${p.title}`;
    const last = participant.lastReadyBroadcast;
    const driftDelta =
      p.driftMs === null || last.driftMs === null
        ? p.driftMs === last.driftMs
          ? 0
          : Infinity
        : Math.abs(p.driftMs - last.driftMs);
    const significant =
      force ||
      key !== last.key ||
      (driftDelta >= READY_DRIFT_DELTA_MS && now - last.at >= READY_BROADCAST_MIN_INTERVAL_MS);
    if (!significant) return;
    participant.lastReadyBroadcast = { at: now, driftMs: p.driftMs, key };
    this.sink.broadcast(room.id, "participant:ready", {
      participantId: participant.id,
      playback: p,
    });
  }

  /**
   * Removes participants whose reconnect grace elapsed. While nobody is connected the room
   * is preserved as a whole (identities are kept until the room expires).
   */
  private pruneTimedOut(room: RoomRecord, now: number, commitEach: boolean): boolean {
    if (!hasConnectedParticipants(room)) return false;
    let changed = false;
    for (const participant of [...room.participants.values()]) {
      if (this.graceElapsed(participant, now)) {
        this.removeParticipant(room, participant, "timeout", now, commitEach);
        changed = true;
      }
    }
    return changed;
  }

  /**
   * Disconnected for longer than the reconnect grace period. A paired extension does not keep
   * the place of somebody whose app is gone: they would find the room full of themselves.
   */
  private graceElapsed(participant: ParticipantRecord, now: number): boolean {
    const since = isConnected(participant)
      ? participant.connections.extension?.paired
        ? participant.webDisconnectedAt
        : null
      : participant.disconnectedAt;
    return since !== null && now - since >= this.config.rooms.participantGraceMs;
  }

  private removeParticipant(
    room: RoomRecord,
    participant: ParticipantRecord,
    reason: ParticipantLeaveReason,
    now: number,
    commit = true,
  ): void {
    room.participants.delete(participant.id);
    this.forgetPairingCode(participant.id);
    const error: AppErrorShape =
      reason === "removed"
        ? { code: "REMOVED_FROM_ROOM", message: "You were removed from the room by its owner." }
        : { code: "SESSION_INVALID", message: "You left this room." };
    for (const connection of Object.values(participant.connections)) {
      if (!connection) continue;
      this.connections.delete(connection.socketId);
      this.sink.evict(connection.socketId, room.id, error);
    }
    participant.connections = {};

    if (room.screen.presenterId === participant.id && room.screen.status === "live")
      this.endScreen(room);
    if (room.screen.invitedPresenterId === participant.id)
      room.screen = { ...room.screen, invitedPresenterId: null };
    this.removeCallMember(room, participant.id);
    const change = endBufferingHold(room, participant.id, now);
    if (change) this.broadcastPlayback(room, change);

    if (room.ownerId === participant.id) room.ownerId = this.pickNextOwner(room);
    this.sink.broadcast(room.id, "participant:left", {
      participantId: participant.id,
      displayName: participant.displayName,
      reason,
    });
    if (!hasConnectedParticipants(room) && room.emptySince === null) room.emptySince = now;
    if (commit) this.commit(room);
  }

  /** Earliest-joined remaining participant, preferring connected ones. */
  private pickNextOwner(room: RoomRecord): string | null {
    const candidates = [...room.participants.values()].sort((a, b) => a.joinedAt - b.joinedAt);
    return (candidates.find(isConnected) ?? candidates[0])?.id ?? null;
  }

  private deleteRoom(room: RoomRecord): void {
    for (const participant of room.participants.values()) {
      this.forgetPairingCode(participant.id);
      for (const connection of Object.values(participant.connections)) {
        if (!connection) continue;
        this.connections.delete(connection.socketId);
        this.sink.evict(connection.socketId, room.id, {
          code: "ROOM_NOT_FOUND",
          message: "This room has closed.",
        });
      }
    }
    this.repository.delete(room.id);
    this.logger?.info({}, "room expired");
  }
}
