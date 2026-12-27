import { createHmac } from "node:crypto";
import { AppError } from "@vibe/shared";
import pino from "pino";
import { describe, expect, it } from "vitest";
import {
  LIVEKIT_TOKEN_TTL_SECONDS,
  LiveKitClient,
  createLiveKitToken,
  httpOrigin,
  liveKitRoomName,
} from "../src/calls/livekit";
import { loadConfig } from "../src/config/env";
import { ManualClock } from "../src/lib/clock";
import { loggerOptions, redactId } from "../src/lib/logger";
import { checkOrigin, clientIp, mayRedeemPairing } from "../src/middleware/origin";
import { RateLimiter } from "../src/middleware/rate-limiter";
import { SessionTokenService } from "../src/participants/session-tokens";
import { buildIceServers, createTurnCredentials } from "../src/signaling/turn-credentials";
import { testConfig } from "./helpers";

describe("SessionTokenService", () => {
  const clock = new ManualClock();
  const service = new SessionTokenService("s".repeat(40), 60_000, clock);
  const claims = { roomId: "room", participantId: "participant", nonce: "nonce" };

  it("round-trips claims", () => {
    const { token, expiresAt } = service.issue(claims);
    expect(service.verify(token)).toEqual({ ...claims, expiresAt });
  });

  it("keeps whom a token is for, which cannot be changed", () => {
    const { token, expiresAt } = service.issue({ ...claims, client: "extension" });
    expect(service.verify(token)).toEqual({ ...claims, client: "extension", expiresAt });
    const [v, , sig] = token.split(".");
    const wider = service.issue(claims).token.split(".")[1];
    expect(() => service.verify(`${v}.${wider}.${sig}`)).toThrow(AppError);
  });

  it("rejects modified payloads and signatures", () => {
    const { token } = service.issue(claims);
    const [v, body, sig] = token.split(".");
    const forged = Buffer.from(
      JSON.stringify({ r: "room", p: "admin", n: "nonce", e: Date.now() + 1e9 }),
    ).toString("base64url");
    expect(() => service.verify(`${v}.${forged}.${sig}`)).toThrow(AppError);
    expect(() => service.verify(`${v}.${body}.${sig}A`)).toThrow(AppError);
    expect(() => service.verify("garbage")).toThrow(AppError);
  });

  it("rejects tokens signed with another secret", () => {
    const other = new SessionTokenService("o".repeat(40), 60_000, clock);
    expect(() => service.verify(other.issue(claims).token)).toThrow(AppError);
  });

  it("expires tokens", () => {
    const { token } = service.issue(claims);
    clock.advance(60_001);
    try {
      service.verify(token);
      throw new Error("should have thrown");
    } catch (error) {
      expect((error as AppError).code).toBe("SESSION_EXPIRED");
    }
  });
});

describe("TURN credentials", () => {
  it("follows the TURN REST API scheme used by coturn", () => {
    const now = 1_700_000_000_000;
    const creds = createTurnCredentials("turn-secret", "participant1", 3_600, now);
    const expiry = Math.floor(now / 1000) + 3_600;
    expect(creds.username).toBe(`${expiry}:participant1`);
    expect(creds.credential).toBe(
      createHmac("sha1", "turn-secret").update(creds.username).digest("base64"),
    );
    expect(creds.expiresAt).toBe(expiry * 1000);
  });

  it("builds ICE servers with STUN and temporary TURN credentials only when configured", () => {
    const config = testConfig({
      STUN_URLS: "stun:turn.example.com:3478",
      TURN_URLS: "turn:turn.example.com:3478?transport=udp,turns:turn.example.com:5349",
      TURN_SHARED_SECRET: "turn-secret",
    });
    const result = buildIceServers(config.ice, "p", Date.now());
    expect(result.iceServers).toHaveLength(2);
    expect(result.iceServers[1]?.username).toMatch(/^\d+:p$/);
    expect(result.expiresAt).not.toBeNull();
    expect(buildIceServers(testConfig().ice, "p", Date.now())).toEqual({
      iceServers: [],
      expiresAt: null,
    });
  });
});

describe("configuration", () => {
  it("requires a session secret in production", () => {
    expect(() => loadConfig({ NODE_ENV: "production" })).toThrow(/SESSION_SECRET/);
  });

  it("requires a TURN secret when TURN URLs are set", () => {
    expect(() => testConfig({ TURN_URLS: "turn:example.com:3478" })).toThrow(/TURN_SHARED_SECRET/);
  });

  it("rejects malformed ICE URLs", () => {
    expect(() => testConfig({ STUN_URLS: "http://example.com" })).toThrow(/Invalid STUN/);
  });

  it("defaults allowed origins to the public web URL", () => {
    const config = testConfig({ PUBLIC_WEB_URL: "https://vibe.example.com/" });
    expect(config.allowedOrigins).toEqual(["https://vibe.example.com"]);
  });

  it("configures LiveKit only when its URL, key and secret are all set", () => {
    const livekit = {
      LIVEKIT_URL: "wss://example.livekit.cloud/",
      LIVEKIT_API_KEY: "key",
      LIVEKIT_API_SECRET: "secret",
    };
    expect(testConfig().livekit).toBeNull();
    expect(testConfig(livekit).livekit).toEqual({
      url: "wss://example.livekit.cloud",
      apiKey: "key",
      apiSecret: "secret",
      e2ee: false,
    });
    expect(testConfig({ ...livekit, LIVEKIT_E2EE: "true" }).livekit?.e2ee).toBe(true);
    expect(() => testConfig({ ...livekit, LIVEKIT_API_SECRET: "" })).toThrow(/set together/);
    expect(() => testConfig({ ...livekit, LIVEKIT_URL: "https://example.com" })).toThrow(/wss/);
    // A local LiveKit server (ws://) in development, never in production.
    expect(testConfig({ ...livekit, LIVEKIT_URL: "ws://localhost:7880" }).livekit?.url).toBe(
      "ws://localhost:7880",
    );
    expect(() =>
      testConfig({ ...livekit, LIVEKIT_URL: "ws://localhost:7880", NODE_ENV: "production" }),
    ).toThrow(/wss/);
  });
});

describe("LiveKit tokens", () => {
  const decode = (part: string) => JSON.parse(Buffer.from(part, "base64url").toString("utf8"));

  it("are HS256 JWTs signed with the API secret, as LiveKit expects", () => {
    const token = createLiveKitToken({
      apiKey: "APIkey",
      apiSecret: "s3cret",
      identity: "participant-1",
      grant: { room: "vibe-call-x", roomJoin: true },
      ttlSeconds: 120,
      nowMs: 1_700_000_000_000,
    });
    const [header, claims, signature] = token.split(".");
    expect(decode(header!)).toEqual({ alg: "HS256", typ: "JWT" });
    expect(decode(claims!)).toEqual({
      iss: "APIkey",
      sub: "participant-1",
      jti: "participant-1",
      nbf: 0,
      exp: 1_700_000_120,
      video: { room: "vibe-call-x", roomJoin: true },
    });
    const expected = createHmac("sha256", "s3cret")
      .update(`${header}.${claims}`)
      .digest("base64url");
    expect(signature).toBe(expected);
  });

  it("grant a call member their call's room, their camera and microphone, and nothing else", () => {
    const client = new LiveKitClient({
      url: "wss://example.livekit.cloud",
      apiKey: "key",
      apiSecret: "secret",
      e2ee: false,
    });
    const access = client.access({
      callSessionId: "AAAAAAAAAAAAAAAA",
      participantId: "BBBBBBBBBBBBBBBB",
      e2eeKey: null,
      nowMs: 1_000_000,
    });
    expect(access.url).toBe("wss://example.livekit.cloud");
    const claims = decode(access.token.split(".")[1]!);
    expect(claims.sub).toBe("BBBBBBBBBBBBBBBB");
    expect(claims.exp).toBe(1_000 + LIVEKIT_TOKEN_TTL_SECONDS);
    expect(claims.video).toEqual({
      room: liveKitRoomName("AAAAAAAAAAAAAAAA"),
      roomJoin: true,
      canPublish: true,
      canSubscribe: true,
      canPublishData: false,
      canPublishSources: ["camera", "microphone"],
      canUpdateOwnMetadata: false,
    });
    // The LiveKit room is named after the call, never the Vibe room (whose id is the invitation).
    expect(claims.video.room).toBe("vibe-call-AAAAAAAAAAAAAAAA");
  });

  it("remove a participant through LiveKit's RoomService API with an admin token", async () => {
    const requests: Array<{ url: string; init: RequestInit }> = [];
    const fakeFetch = (async (url: URL, init: RequestInit) => {
      requests.push({ url: url.toString(), init });
      return new Response(null, { status: 200 });
    }) as unknown as typeof fetch;
    const client = new LiveKitClient(
      { url: "wss://example.livekit.cloud", apiKey: "key", apiSecret: "secret", e2ee: false },
      undefined,
      fakeFetch,
    );
    client.removeParticipant("AAAAAAAAAAAAAAAA", "BBBBBBBBBBBBBBBB");
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(requests).toHaveLength(1);
    const [{ url, init }] = requests as [{ url: string; init: RequestInit }];
    expect(url).toBe("https://example.livekit.cloud/twirp/livekit.RoomService/RemoveParticipant");
    expect(JSON.parse(String(init.body))).toEqual({
      room: "vibe-call-AAAAAAAAAAAAAAAA",
      identity: "BBBBBBBBBBBBBBBB",
    });
    const auth = (init.headers as Record<string, string>).Authorization!;
    const claims = decode(auth.replace("Bearer ", "").split(".")[1]!);
    expect(claims.video).toEqual({ room: "vibe-call-AAAAAAAAAAAAAAAA", roomAdmin: true });
    expect(claims.sub).toBeUndefined();
  });

  it("derive the API origin from the WebSocket URL", () => {
    expect(httpOrigin("wss://example.livekit.cloud")).toBe("https://example.livekit.cloud");
    expect(httpOrigin("ws://localhost:7880")).toBe("http://localhost:7880");
  });
});

describe("origin validation", () => {
  it("allows configured origins and rejects others", () => {
    const config = testConfig({ ALLOWED_ORIGINS: "https://app.example.com" });
    expect(checkOrigin("https://app.example.com", config).allowed).toBe(true);
    expect(checkOrigin("https://evil.example.com", config).allowed).toBe(false);
  });

  it("only allows arbitrary extension origins in development without an allowlist", () => {
    const ext = "chrome-extension://abcdefghijklmnopabcdefghijklmnop";
    expect(checkOrigin(ext, testConfig()).allowed).toBe(true);
    const prod = loadConfig({ NODE_ENV: "production", SESSION_SECRET: "x".repeat(40) });
    expect(checkOrigin(ext, prod).allowed).toBe(false);
    expect(checkOrigin(undefined, prod).allowed).toBe(false);
    const prodWithExt = loadConfig({
      NODE_ENV: "production",
      SESSION_SECRET: "x".repeat(40),
      ALLOWED_EXTENSION_ORIGINS: ext,
    });
    expect(checkOrigin(ext, prodWithExt).allowed).toBe(true);
  });
});

describe("who may use a pairing code", () => {
  const extension = "chrome-extension://abcdefghijklmnopabcdefghijklmnop";

  it("is an extension, never a web page", () => {
    const config = testConfig({ ALLOWED_ORIGINS: "https://app.example.com" });
    expect(mayRedeemPairing(extension, config)).toBe(true);
    expect(mayRedeemPairing("https://app.example.com", config)).toBe(false);
    expect(mayRedeemPairing("https://evil.example.com", config)).toBe(false);
  });

  it("is only the configured extension in production", () => {
    const production = { NODE_ENV: "production", SESSION_SECRET: "x".repeat(40) };
    expect(mayRedeemPairing(extension, loadConfig(production))).toBe(false);
    expect(mayRedeemPairing(undefined, loadConfig(production))).toBe(false);
    const configured = loadConfig({ ...production, ALLOWED_EXTENSION_ORIGINS: extension });
    expect(mayRedeemPairing(extension, configured)).toBe(true);
    expect(mayRedeemPairing("chrome-extension://" + "b".repeat(32), configured)).toBe(false);
  });
});

describe("client IP resolution", () => {
  it("ignores X-Forwarded-For unless the proxy is trusted", () => {
    expect(clientIp("203.0.113.9", "10.0.0.2", false)).toBe("10.0.0.2");
    expect(clientIp(undefined, "10.0.0.2", true)).toBe("10.0.0.2");
  });

  it("uses the entry added by the trusted proxy, not client-supplied ones", () => {
    // A client sent a forged header; the proxy appended the real address.
    expect(clientIp("1.2.3.4, 203.0.113.9", "10.0.0.2", true)).toBe("203.0.113.9");
    expect(clientIp(["1.2.3.4", "203.0.113.9"], "10.0.0.2", true)).toBe("203.0.113.9");
    expect(clientIp(" , ", "10.0.0.2", true)).toBe("10.0.0.2");
  });
});

describe("ICE configuration", () => {
  it("derives STUN from a self-hosted TURN server when no STUN URLs are set", () => {
    const config = loadConfig({
      TURN_URLS:
        "turn:turn.example.com:3478?transport=udp,turn:turn.example.com:3478?transport=tcp,turns:turn.example.com:5349",
      TURN_SHARED_SECRET: "s".repeat(32),
    });
    expect(config.ice.stunUrls).toEqual(["stun:turn.example.com:3478"]);
    expect(buildIceServers(config.ice, "p", Date.now()).iceServers[1]?.urls).toEqual([
      "turn:turn.example.com:3478?transport=udp",
      "turn:turn.example.com:3478?transport=tcp",
      "turns:turn.example.com:5349",
    ]);
    expect(
      loadConfig({
        STUN_URLS: "stun:stun.example.org:3478",
        TURN_URLS: "turn:t:3478",
        TURN_SHARED_SECRET: "s",
      }).ice.stunUrls,
    ).toEqual(["stun:stun.example.org:3478"]);
    expect(loadConfig({}).ice.stunUrls).toEqual([]);
  });

  it("rejects malformed ICE URLs and TURN without a secret", () => {
    expect(() => loadConfig({ STUN_URLS: "http://stun.example.org" })).toThrow(
      /Invalid STUN\/TURN URL/,
    );
    expect(() => loadConfig({ TURN_URLS: "turn:t:3478" })).toThrow(/TURN_SHARED_SECRET/);
  });
});

describe("RateLimiter", () => {
  it("limits bursts and refills over time", () => {
    const clock = new ManualClock();
    const limiter = new RateLimiter({ test: { capacity: 3, refillPerSecond: 1 } }, clock);
    expect([1, 2, 3, 4].map(() => limiter.consume("k", "test"))).toEqual([true, true, true, false]);
    clock.advance(1_000);
    expect(limiter.consume("k", "test")).toBe(true);
    expect(limiter.consume("other", "test")).toBe(true);
    limiter.release("k");
    clock.advance(10_000);
    limiter.prune();
    expect(limiter.size).toBe(0);
  });
});

describe("log redaction", () => {
  it("never prints full room ids", () => {
    expect(redactId("abcdefghijklmnopqrstuv")).toBe("abcd…");
  });

  it("removes secrets, signaling payloads and client addresses from log lines", () => {
    const lines: string[] = [];
    const logger = pino(loggerOptions("info", false), {
      write: (line: string) => lines.push(line),
    });
    logger.info(
      {
        req: {
          method: "GET",
          url: "/x",
          remoteAddress: "203.0.113.9",
          remotePort: 51234,
          headers: { "x-forwarded-for": "203.0.113.9", cookie: "a=b" },
        },
        payload: {
          sessionToken: "v1.secret",
          sdp: "v=0 c=IN IP4 203.0.113.9",
          candidate: "candidate:1 1 udp 203.0.113.9",
        },
        turn: { credential: "hmac", secret: "s" },
      },
      "request",
    );
    const output = lines.join("");
    expect(output).toContain("/x");
    expect(output).not.toContain("203.0.113.9");
    expect(output).not.toContain("51234");
    expect(output).not.toContain("v1.secret");
    expect(output).not.toContain("hmac");
    expect(output).not.toContain("a=b");
  });
});
