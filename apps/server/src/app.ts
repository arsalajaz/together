import cors from "@fastify/cors";
import helmet from "@fastify/helmet";
import rateLimit from "@fastify/rate-limit";
import { LIMITS, SOCKET_PATH } from "@vibe/shared";
import Fastify, { LogController, type FastifyInstance } from "fastify";
import { Server } from "socket.io";
import { LiveKitClient, type LiveKitGateway } from "./calls/livekit";
import type { ServerConfig } from "./config/env";
import { systemClock, type Clock } from "./lib/clock";
import { loggerOptions } from "./lib/logger";
import { checkOrigin, clientIp, mayRedeemPairing } from "./middleware/origin";
import {
  IP_RATE_LIMITS,
  RateLimiter,
  scaleLimits,
  type IpRateCategory,
} from "./middleware/rate-limiter";
import { SessionTokenService } from "./participants/session-tokens";
import { InMemoryRoomRepository, type RoomRepository } from "./rooms/room-repository";
import { RoomService } from "./rooms/room-service";
import { attachGateway, createSink, type VibeServer } from "./socket/gateway";

export interface AppOptions {
  config: ServerConfig;
  clock?: Clock;
  repository?: RoomRepository;
  /** Replaces the LiveKit client built from `config.livekit` (tests). */
  livekit?: LiveKitGateway | null;
  /** Disable the periodic sweeper (tests drive `service.sweep()` manually). */
  sweepIntervalMs?: number | null;
  prettyLogs?: boolean;
}

export interface VibeApp {
  fastify: FastifyInstance;
  io: VibeServer;
  service: RoomService;
  listen(): Promise<string>;
  close(): Promise<void>;
}

export async function buildApp(options: AppOptions): Promise<VibeApp> {
  const { config } = options;
  const clock = options.clock ?? systemClock;

  const fastify = Fastify({
    logger: loggerOptions(config.logLevel, options.prettyLogs ?? false),
    trustProxy: config.trustProxy,
    bodyLimit: 16 * 1024,
    // Health probes and tests would otherwise flood the request log.
    logController: new LogController({
      disableRequestLogging: (request) =>
        config.env === "test" || request.url === "/health" || request.url === "/ready",
    }),
  });

  await fastify.register(helmet, {
    contentSecurityPolicy: { directives: { defaultSrc: ["'none'"], frameAncestors: ["'none'"] } },
  });
  await fastify.register(cors, { origin: config.allowedOrigins, credentials: false });
  await fastify.register(rateLimit, { max: 120, timeWindow: "1 minute" });

  const io: VibeServer = new Server(fastify.server, {
    path: SOCKET_PATH,
    // Match `/socket.io` with or without a trailing slash: current clients omit it so the request
    // can pass through the web app's rewrite (see packages/socket-client).
    addTrailingSlash: false,
    serveClient: false,
    maxHttpBufferSize: LIMITS.socketMaxPayloadBytes,
    pingInterval: 20_000,
    pingTimeout: 20_000,
    cors: {
      origin: [...config.allowedOrigins, ...config.allowedExtensionOrigins],
      credentials: false,
    },
    allowRequest: (req, callback) => {
      const decision = checkOrigin(req.headers.origin, config);
      if (!decision.allowed)
        fastify.log.warn({ reason: decision.reason }, "socket handshake rejected");
      callback(null, decision.allowed);
    },
  });

  // Resolve the client IP once per connection (honouring X-Forwarded-For only behind a trusted proxy).
  io.use((socket, next) => {
    socket.data.ip = clientIp(
      socket.handshake.headers["x-forwarded-for"],
      socket.handshake.address,
      config.trustProxy,
    );
    socket.data.mayRedeemPairing = mayRedeemPairing(socket.handshake.headers.origin, config);
    next();
  });

  const repository = options.repository ?? new InMemoryRoomRepository();
  const tokens = new SessionTokenService(config.session.secret, config.session.ttlMs, clock);
  const livekit =
    options.livekit !== undefined
      ? options.livekit
      : config.livekit
        ? new LiveKitClient(config.livekit, fastify.log)
        : null;
  const service = new RoomService({
    config,
    repository,
    tokens,
    clock,
    sink: createSink(io),
    livekit,
    logger: fastify.log,
  });
  const ipLimiter = new RateLimiter<IpRateCategory>(
    scaleLimits(IP_RATE_LIMITS, config.ipRateLimitScale),
    clock,
  );
  const socketLimiter = attachGateway({ io, service, clock, logger: fastify.log, ipLimiter });

  let ready = false;
  fastify.get("/health", async () => ({
    status: "ok",
    uptimeSeconds: Math.round(process.uptime()),
  }));
  fastify.get("/ready", async (_request, reply) => {
    if (!ready) return reply.code(503).send({ status: "starting" });
    return { status: "ready", ...service.stats() };
  });

  const sweepInterval = options.sweepIntervalMs === undefined ? 2_000 : options.sweepIntervalMs;
  const timers: NodeJS.Timeout[] = [];
  if (sweepInterval !== null) {
    timers.push(setInterval(() => service.sweep(), sweepInterval));
    timers.push(
      setInterval(() => {
        ipLimiter.prune();
        socketLimiter.prune();
      }, 60_000),
    );
  }

  return {
    fastify,
    io,
    service,
    async listen() {
      const address = await fastify.listen({ host: config.host, port: config.port });
      ready = true;
      return address;
    },
    async close() {
      ready = false;
      timers.forEach(clearInterval);
      service.shutdown();
      await new Promise<void>((resolve) => io.close(() => resolve()));
      await fastify.close().catch(() => undefined);
    },
  };
}
