import {
  AppError,
  PROTOCOL_VERSION,
  answerRequestSchema,
  bufferingRequestSchema,
  callMediaRequestSchema,
  callQualitySchema,
  chatSendRequestSchema,
  clockPingRequestSchema,
  createRoomRequestSchema,
  disconnectRequestSchema,
  emptyRequestSchema,
  iceCandidateRequestSchema,
  joinRoomRequestSchema,
  lockRequestSchema,
  mediaChangeRequestSchema,
  modeChangeRequestSchema,
  offerRequestSchema,
  ownerTransferRequestSchema,
  pairingRedeemRequestSchema,
  participantRemoveRequestSchema,
  participantUpdateRequestSchema,
  pauseRequestSchema,
  playbackReadyRequestSchema,
  playRequestSchema,
  presenterChangeRequestSchema,
  rateChangeRequestSchema,
  restartRequestSchema,
  resumeRoomRequestSchema,
  roomPreviewRequestSchema,
  screenQualityUpdateRequestSchema,
  screenStartRequestSchema,
  screenStopRequestSchema,
  seekRequestSchema,
  settingsUpdateRequestSchema,
  syncRequestSchema,
  type AckResult,
  type AppErrorShape,
  type ClientToServerEvents,
  type ServerToClientEvents,
} from "@vibe/shared";
import type { Server, Socket } from "socket.io";
import type { z } from "zod";
import type { Clock } from "../lib/clock";
import { redactId } from "../lib/logger";
import {
  RateLimiter,
  SOCKET_RATE_LIMITS,
  type IpRateCategory,
  type SocketRateCategory,
} from "../middleware/rate-limiter";
import type { ConnectionContext, RoomEventSink, RoomService } from "../rooms/room-service";

export interface SocketData {
  ip: string;
  /** Connected from an extension, which is what pairing codes are for. */
  mayRedeemPairing: boolean;
}

export type VibeServer = Server<
  ClientToServerEvents,
  ServerToClientEvents,
  Record<string, never>,
  SocketData
>;
export type VibeSocket = Socket<
  ClientToServerEvents,
  ServerToClientEvents,
  Record<string, never>,
  SocketData
>;

export interface GatewayLogger {
  info(obj: object, msg?: string): void;
  warn(obj: object, msg?: string): void;
  error(obj: object, msg?: string): void;
  debug(obj: object, msg?: string): void;
}

export function roomChannel(roomId: string): string {
  return `room:${roomId}`;
}

type ServerEvent = keyof ServerToClientEvents;
type ServerPayload<E extends ServerEvent> = Parameters<ServerToClientEvents[E]>[0];

/** Loosely typed emitter used for generic event keys (payloads are typed by callers). */
interface LooseEmitter {
  emit(event: string, payload: unknown): void;
}

export function createSink(io: VibeServer): RoomEventSink {
  const emitTo = (target: string, event: string, payload: unknown) =>
    (io.to(target) as unknown as LooseEmitter).emit(event, payload);
  return {
    broadcast<E extends ServerEvent>(roomId: string, event: E, payload: ServerPayload<E>) {
      emitTo(roomChannel(roomId), event, payload);
    },
    send<E extends ServerEvent>(socketId: string, event: E, payload: ServerPayload<E>) {
      emitTo(socketId, event, payload);
    },
    joinChannel(socketId, roomId) {
      void io.sockets.sockets.get(socketId)?.join(roomChannel(roomId));
    },
    leaveChannel(socketId, roomId) {
      void io.sockets.sockets.get(socketId)?.leave(roomChannel(roomId));
    },
    evict(socketId, roomId, error) {
      const socket = io.sockets.sockets.get(socketId);
      if (!socket) return;
      void socket.leave(roomChannel(roomId));
      socket.emit("room:error", error);
      // Let the error frame flush before closing the connection.
      setTimeout(() => socket.disconnect(true), 50);
    },
  };
}

export interface GatewayDeps {
  io: VibeServer;
  service: RoomService;
  clock: Clock;
  logger: GatewayLogger;
  ipLimiter: RateLimiter<IpRateCategory>;
}

type Handler<S extends z.ZodType, R> = (
  ctx: ConnectionContext | null,
  payload: z.output<S>,
  socket: VibeSocket,
) => R;

/** Registers every Socket.IO event handler. */
export function attachGateway({
  io,
  service,
  clock,
  logger,
  ipLimiter,
}: GatewayDeps): RateLimiter<SocketRateCategory> {
  const limiter = new RateLimiter<SocketRateCategory>(SOCKET_RATE_LIMITS, clock);

  io.use((socket, next) => {
    const auth = socket.handshake.auth as { protocolVersion?: unknown } | undefined;
    if (auth?.protocolVersion !== PROTOCOL_VERSION) {
      next(new Error("PROTOCOL_MISMATCH"));
      return;
    }
    const ip = socket.data.ip ?? socket.handshake.address;
    socket.data.ip = ip;
    if (!ipLimiter.consume(ip, "connection")) {
      next(new Error("RATE_LIMITED"));
      return;
    }
    next();
  });

  io.on("connection", (socket: VibeSocket) => {
    logger.debug({ socket: socket.id }, "socket connected");

    function on<S extends z.ZodType, R>(
      event: keyof ClientToServerEvents,
      schema: S,
      category: SocketRateCategory,
      options: { requireRoom: boolean },
      handler: Handler<S, R>,
    ): void {
      // Typed `socket.on` cannot be called with a generic event key; payloads are validated below.
      (socket as unknown as { on(event: string, listener: (...args: unknown[]) => void): void }).on(
        event,
        (rawPayload: unknown, rawAck: unknown) => {
          const ack =
            typeof rawAck === "function"
              ? (rawAck as (result: AckResult<unknown>) => void)
              : () => undefined;
          const fail = (error: AppErrorShape) => ack({ ok: false, error });

          if (!limiter.consume(socket.id, category)) {
            fail(new AppError("RATE_LIMITED").toJSON());
            return;
          }
          const parsed = schema.safeParse(rawPayload ?? {});
          if (!parsed.success) {
            const issue = parsed.error.issues[0];
            fail({
              code: "VALIDATION_FAILED",
              message: issue
                ? `${issue.path.join(".") || "payload"}: ${issue.message}`
                : "Invalid payload",
            });
            return;
          }
          const ctx = service.contextFor(socket.id);
          if (options.requireRoom && !ctx) {
            fail(new AppError("NOT_IN_ROOM").toJSON());
            return;
          }
          try {
            const data = handler(ctx, parsed.data, socket);
            ack({ ok: true, data: data ?? null });
          } catch (error) {
            if (error instanceof AppError) {
              if (error.code !== "STALE_REVISION") {
                logger.debug(
                  { event, code: error.code, room: redactId(ctx?.roomId) },
                  "request rejected",
                );
              }
              fail(error.toJSON());
            } else {
              logger.error({ event, err: error, room: redactId(ctx?.roomId) }, "handler failed");
              fail(new AppError("INTERNAL_ERROR").toJSON());
            }
          }
        },
      );
    }

    const room = { requireRoom: true };
    const open = { requireRoom: false };
    const must = (ctx: ConnectionContext | null): ConnectionContext => {
      if (!ctx) throw new AppError("NOT_IN_ROOM");
      return ctx;
    };
    const ip = socket.data.ip;

    // --- Room lifecycle ---------------------------------------------------
    // Shares the join budget: a preview reveals no more than a join attempt would.
    on("room:preview", roomPreviewRequestSchema, "general", open, (_ctx, p) => {
      if (!ipLimiter.consume(ip, "join")) throw new AppError("RATE_LIMITED");
      return service.previewRoom(p.roomId);
    });
    on("room:create", createRoomRequestSchema, "general", open, (_ctx, p) => {
      if (!ipLimiter.consume(ip, "create"))
        throw new AppError("RATE_LIMITED", "Too many rooms created. Try again later.");
      return service.createRoom({ ...p, socketId: socket.id });
    });
    on("room:join", joinRoomRequestSchema, "general", open, (_ctx, p) => {
      if (!ipLimiter.consume(ip, "join")) throw new AppError("RATE_LIMITED");
      return service.joinRoom({ ...p, socketId: socket.id });
    });
    on("room:resume", resumeRoomRequestSchema, "general", open, (_ctx, p) => {
      if (!ipLimiter.consume(ip, "join")) throw new AppError("RATE_LIMITED");
      return service.resumeRoom({ ...p, socketId: socket.id });
    });
    on("room:leave", emptyRequestSchema, "general", room, (ctx) => service.leave(must(ctx)));
    on("room:mode:change", modeChangeRequestSchema, "general", room, (ctx, p) =>
      service.changeMode(must(ctx), p.mode),
    );
    on("room:settings:update", settingsUpdateRequestSchema, "general", room, (ctx, p) =>
      service.updateSettings(must(ctx), p.settings),
    );
    on("room:owner:transfer", ownerTransferRequestSchema, "general", room, (ctx, p) =>
      service.transferOwnership(must(ctx), p.participantId),
    );
    on("room:lock", lockRequestSchema, "general", room, (ctx, p) =>
      service.setLocked(must(ctx), p.locked),
    );
    on("session:refresh", emptyRequestSchema, "general", room, (ctx) =>
      service.refreshSession(must(ctx)),
    );
    on("pairing:create", emptyRequestSchema, "general", room, (ctx) =>
      service.createPairing(must(ctx)),
    );
    // Shares the join budget, which leaves no chance of guessing a code while it lasts.
    on("pairing:redeem", pairingRedeemRequestSchema, "general", open, (_ctx, p) => {
      if (!ipLimiter.consume(ip, "join")) throw new AppError("RATE_LIMITED");
      if (!socket.data.mayRedeemPairing) throw new AppError("FORBIDDEN");
      return service.redeemPairing({ code: p.code, socketId: socket.id });
    });
    on("pairing:end", emptyRequestSchema, "general", room, (ctx) => service.endPairing(must(ctx)));
    on("clock:ping", clockPingRequestSchema, "clock", open, (_ctx, p) => ({
      t0: p.t0,
      serverTime: clock.now(),
    }));

    // --- Participants -----------------------------------------------------
    on("participant:update", participantUpdateRequestSchema, "general", room, (ctx, p) =>
      service.updateParticipant(must(ctx), p.displayName),
    );
    on("participant:remove", participantRemoveRequestSchema, "general", room, (ctx, p) =>
      service.kickParticipant(must(ctx), p.participantId),
    );

    // --- Netflix playback -------------------------------------------------
    on("netflix:play", playRequestSchema, "general", room, (ctx, p) =>
      service.playbackCommand(must(ctx), { type: "play", ...p }),
    );
    on("netflix:pause", pauseRequestSchema, "general", room, (ctx, p) =>
      service.playbackCommand(must(ctx), { type: "pause", ...p }),
    );
    on("netflix:seek", seekRequestSchema, "general", room, (ctx, p) =>
      service.playbackCommand(must(ctx), { type: "seek", ...p }),
    );
    on("netflix:rate:change", rateChangeRequestSchema, "general", room, (ctx, p) =>
      service.playbackCommand(must(ctx), { type: "rate", ...p }),
    );
    on("netflix:media:change", mediaChangeRequestSchema, "general", room, (ctx, p) =>
      service.playbackCommand(must(ctx), { type: "media", ...p }),
    );
    on("netflix:buffering:start", bufferingRequestSchema, "status", room, (ctx, p) =>
      service.bufferingChanged(must(ctx), true, p.mediaId),
    );
    on("netflix:buffering:end", bufferingRequestSchema, "status", room, (ctx, p) =>
      service.bufferingChanged(must(ctx), false, p.mediaId),
    );
    on("netflix:ready", playbackReadyRequestSchema, "status", room, (ctx, p) =>
      service.reportPlaybackStatus(must(ctx), p),
    );
    on("netflix:sync:request", syncRequestSchema, "general", room, (ctx, p) =>
      service.syncRequest(must(ctx), p.scope),
    );

    // --- Screen sharing ---------------------------------------------------
    on("screen:start", screenStartRequestSchema, "general", room, (ctx, p) =>
      service.startScreen(must(ctx), p),
    );
    on("screen:stop", screenStopRequestSchema, "general", room, (ctx, p) =>
      service.stopScreen(must(ctx), p.sessionId),
    );
    on("screen:presenter:change", presenterChangeRequestSchema, "general", room, (ctx, p) =>
      service.changePresenter(must(ctx), p.participantId),
    );
    on("screen:quality:update", screenQualityUpdateRequestSchema, "general", room, (ctx, p) =>
      service.updateScreenQuality(must(ctx), p),
    );

    // --- Calls ------------------------------------------------------------
    on("call:join", callMediaRequestSchema, "general", room, (ctx, p) =>
      service.joinCall(must(ctx), p),
    );
    on("call:leave", emptyRequestSchema, "general", room, (ctx) => service.leaveCall(must(ctx)));
    on("call:media:update", callMediaRequestSchema, "general", room, (ctx, p) =>
      service.updateCallMedia(must(ctx), p),
    );
    on("call:livekit:token", emptyRequestSchema, "general", room, (ctx) =>
      service.liveKitAccess(must(ctx)),
    );

    // --- Chat ---------------------------------------------------------------
    on("chat:send", chatSendRequestSchema, "chat", room, (ctx, p) =>
      service.sendChat(must(ctx), p.text),
    );
    on("chat:history", emptyRequestSchema, "general", room, (ctx) =>
      service.chatHistory(must(ctx)),
    );

    // --- WebRTC signaling (presenter ↔ viewer, or call member ↔ call member) --
    on("webrtc:ice-servers", emptyRequestSchema, "general", room, (ctx) =>
      service.iceServers(must(ctx)),
    );

    const relay = <
      E extends
        | "call:quality"
        | "webrtc:offer"
        | "webrtc:answer"
        | "webrtc:ice-candidate"
        | "webrtc:restart"
        | "webrtc:disconnect",
    >(
      event: E,
      schema: z.ZodType<{
        sessionId: string;
        to: { participantId: string; client: "web" | "extension" };
      }>,
    ) =>
      on(event, schema, "signaling", room, (ctx, payload) => {
        const { socketId, from } = service.routeSignal(
          must(ctx),
          payload.sessionId,
          payload.to,
          event === "call:quality",
        );
        const { to: _to, ...rest } = payload;
        (io.to(socketId) as unknown as LooseEmitter).emit(event, { ...rest, from });
      });
    relay("call:quality", callQualitySchema);
    relay("webrtc:offer", offerRequestSchema);
    relay("webrtc:answer", answerRequestSchema);
    relay("webrtc:ice-candidate", iceCandidateRequestSchema);
    relay("webrtc:restart", restartRequestSchema);
    relay("webrtc:disconnect", disconnectRequestSchema);

    socket.on("disconnect", (reason) => {
      logger.debug({ socket: socket.id, reason }, "socket disconnected");
      service.detachSocket(socket.id);
      limiter.release(socket.id);
    });
  });

  return limiter;
}
