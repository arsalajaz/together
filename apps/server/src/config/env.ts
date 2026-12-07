import { randomBytes } from "node:crypto";
import { DEFAULTS, LIMITS } from "@together/shared";
import { z } from "zod";

const csv = z
  .string()
  .optional()
  .transform((value) =>
    (value ?? "")
      .split(",")
      .map((item) => item.trim())
      .filter(Boolean),
  );

const bool = (fallback: boolean) =>
  z
    .string()
    .optional()
    .transform((value) =>
      value === undefined || value === ""
        ? fallback
        : ["1", "true", "yes"].includes(value.toLowerCase()),
    );

const int = (fallback: number, min: number, max: number) =>
  z.coerce.number().int().min(min).max(max).default(fallback);

const envSchema = z.object({
  NODE_ENV: z.enum(["development", "test", "production"]).default("development"),
  SERVER_HOST: z.string().default("0.0.0.0"),
  SERVER_PORT: z.coerce.number().int().min(1).max(65_535).optional(),
  PORT: z.coerce.number().int().min(1).max(65_535).optional(),
  PUBLIC_WEB_URL: z.string().default("http://localhost:3000"),
  ALLOWED_ORIGINS: csv,
  ALLOWED_EXTENSION_ORIGINS: csv,
  ALLOW_MISSING_ORIGIN: z.string().optional(),
  TRUST_PROXY: bool(false),
  /** Multiplies the per-IP connection/join/create limits (e.g. for automated tests behind one IP). */
  IP_RATE_LIMIT_SCALE: z.coerce.number().min(1).max(1_000).default(1),

  ROOM_MAX_PARTICIPANTS: int(DEFAULTS.roomMaxParticipants, 2, LIMITS.participantsHardMax),
  ROOM_PARTICIPANT_LIMIT: int(8, 2, LIMITS.participantsHardMax),
  ROOM_EXPIRATION_MINUTES: int(DEFAULTS.roomExpirationMinutes, 1, 24 * 60),
  PARTICIPANT_RECONNECT_GRACE_SECONDS: int(DEFAULTS.participantReconnectGraceSeconds, 5, 24 * 3600),
  PRESENTER_RECONNECT_GRACE_SECONDS: int(DEFAULTS.presenterReconnectGraceSeconds, 1, 600),
  CALL_RECONNECT_GRACE_SECONDS: int(DEFAULTS.callReconnectGraceSeconds, 1, 600),
  BUFFERING_HOLD_TIMEOUT_SECONDS: int(DEFAULTS.bufferingHoldTimeoutSeconds, 5, 600),
  MAX_ROOMS: int(1_000, 1, 1_000_000),

  SESSION_SECRET: z.string().optional(),
  SESSION_TTL_MINUTES: int(DEFAULTS.sessionTtlMinutes, 5, 7 * 24 * 60),

  STUN_URLS: csv,
  TURN_URLS: csv,
  TURN_SHARED_SECRET: z.string().optional(),
  TURN_REALM: z.string().optional(),
  TURN_CREDENTIAL_TTL_SECONDS: int(3_600, 60, 86_400),

  LOG_LEVEL: z.enum(["fatal", "error", "warn", "info", "debug", "trace", "silent"]).default("info"),
});

export interface ServerConfig {
  env: "development" | "test" | "production";
  host: string;
  port: number;
  publicWebUrl: string;
  allowedOrigins: string[];
  allowedExtensionOrigins: string[];
  /** Allow any chrome-extension:// origin (development only, when none are configured). */
  allowAnyExtensionOrigin: boolean;
  allowMissingOrigin: boolean;
  trustProxy: boolean;
  rooms: {
    defaultMaxParticipants: number;
    participantLimit: number;
    expirationMs: number;
    participantGraceMs: number;
    presenterGraceMs: number;
    /** How long a call member whose web client disconnected keeps their place in the call. */
    callGraceMs: number;
    bufferingHoldTimeoutMs: number;
    maxRooms: number;
  };
  session: {
    secret: string;
    ttlMs: number;
    /** True when the secret was generated at startup (development convenience). */
    ephemeralSecret: boolean;
  };
  ice: {
    stunUrls: string[];
    turnUrls: string[];
    turnSharedSecret: string | null;
    turnRealm: string | null;
    turnCredentialTtlSeconds: number;
  };
  ipRateLimitScale: number;
  logLevel: z.infer<typeof envSchema>["LOG_LEVEL"];
}

const ICE_URL = /^(stun|stuns|turn|turns):[^\s]+$/;

/**
 * STUN endpoints derived from plain `turn:` URLs (coturn answers STUN on its TURN port), so a
 * self-hosted coturn also provides STUN without relying on a third-party server.
 */
export function stunFromTurn(turnUrls: readonly string[]): string[] {
  const hosts = turnUrls
    .filter((url) => url.startsWith("turn:"))
    .map((url) => url.slice("turn:".length).split("?")[0]!)
    .filter((hostPort) => hostPort.length > 0);
  return [...new Set(hosts)].map((hostPort) => `stun:${hostPort}`);
}

export function loadConfig(source: NodeJS.ProcessEnv = process.env): ServerConfig {
  const parsed = envSchema.safeParse(source);
  if (!parsed.success) {
    throw new Error(`Invalid server configuration:\n${z.prettifyError(parsed.error)}`);
  }
  const env = parsed.data;
  const production = env.NODE_ENV === "production";

  let secret = env.SESSION_SECRET?.trim() ?? "";
  let ephemeralSecret = false;
  if (secret.length < 32) {
    if (production) {
      throw new Error("SESSION_SECRET must be set to at least 32 characters in production.");
    }
    secret = randomBytes(32).toString("base64url");
    ephemeralSecret = true;
  }

  for (const url of [...env.STUN_URLS, ...env.TURN_URLS]) {
    if (!ICE_URL.test(url)) throw new Error(`Invalid STUN/TURN URL: ${url}`);
  }
  if (env.TURN_URLS.length > 0 && !env.TURN_SHARED_SECRET) {
    throw new Error("TURN_URLS is set but TURN_SHARED_SECRET is missing.");
  }

  const allowedOrigins =
    env.ALLOWED_ORIGINS.length > 0 ? env.ALLOWED_ORIGINS : [new URL(env.PUBLIC_WEB_URL).origin];
  const allowMissingOrigin =
    env.ALLOW_MISSING_ORIGIN === undefined
      ? !production
      : ["1", "true", "yes"].includes(env.ALLOW_MISSING_ORIGIN.toLowerCase());

  return {
    env: env.NODE_ENV,
    host: env.SERVER_HOST,
    port: env.SERVER_PORT ?? env.PORT ?? 4000,
    publicWebUrl: env.PUBLIC_WEB_URL,
    allowedOrigins: allowedOrigins.map(normalizeOrigin),
    allowedExtensionOrigins: env.ALLOWED_EXTENSION_ORIGINS.map(normalizeOrigin),
    allowAnyExtensionOrigin: !production && env.ALLOWED_EXTENSION_ORIGINS.length === 0,
    allowMissingOrigin,
    trustProxy: env.TRUST_PROXY,
    rooms: {
      defaultMaxParticipants: Math.min(env.ROOM_MAX_PARTICIPANTS, env.ROOM_PARTICIPANT_LIMIT),
      participantLimit: env.ROOM_PARTICIPANT_LIMIT,
      expirationMs: env.ROOM_EXPIRATION_MINUTES * 60_000,
      participantGraceMs: env.PARTICIPANT_RECONNECT_GRACE_SECONDS * 1_000,
      presenterGraceMs: env.PRESENTER_RECONNECT_GRACE_SECONDS * 1_000,
      callGraceMs: env.CALL_RECONNECT_GRACE_SECONDS * 1_000,
      bufferingHoldTimeoutMs: env.BUFFERING_HOLD_TIMEOUT_SECONDS * 1_000,
      maxRooms: env.MAX_ROOMS,
    },
    session: { secret, ttlMs: env.SESSION_TTL_MINUTES * 60_000, ephemeralSecret },
    ice: {
      stunUrls: env.STUN_URLS.length > 0 ? env.STUN_URLS : stunFromTurn(env.TURN_URLS),
      turnUrls: env.TURN_URLS,
      turnSharedSecret: env.TURN_SHARED_SECRET ?? null,
      turnRealm: env.TURN_REALM ?? null,
      turnCredentialTtlSeconds: env.TURN_CREDENTIAL_TTL_SECONDS,
    },
    ipRateLimitScale: env.IP_RATE_LIMIT_SCALE,
    logLevel: env.LOG_LEVEL,
  };
}

function normalizeOrigin(origin: string): string {
  return origin.replace(/\/+$/, "");
}
