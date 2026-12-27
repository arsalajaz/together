import {
  DEFAULT_QUALITY_SETTINGS,
  PROTOCOL_VERSION,
  createCommandId,
  type AppErrorShape,
  type RoomState,
  type ServerToClientEvents,
} from "@vibe/shared";
import { VibeClient } from "@vibe/socket-client";
import { io as ioClient } from "socket.io-client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { buildApp, type VibeApp } from "../src/app";
import type { LiveKitGateway } from "../src/calls/livekit";
import { FakeLiveKit, testConfig } from "./helpers";

let app: VibeApp;
let url: string;
const clients: VibeClient[] = [];

async function startServer(
  overrides: Record<string, string> = {},
  livekit: LiveKitGateway | null = null,
) {
  const config = { ...testConfig(overrides), host: "127.0.0.1", port: 0 };
  app = await buildApp({ config, sweepIntervalMs: 100, livekit });
  url = await app.listen();
}

function client(kind: "web" | "extension" = "web"): VibeClient {
  const c = new VibeClient({
    url,
    client: kind,
    transports: ["websocket"],
    clockPingIntervalMs: 60_000,
  });
  clients.push(c);
  return c;
}

function nextEvent<K extends keyof ServerToClientEvents>(
  c: VibeClient,
  event: K,
  predicate: (payload: Parameters<ServerToClientEvents[K]>[0]) => boolean = () => true,
  timeoutMs = 3_000,
): Promise<Parameters<ServerToClientEvents[K]>[0]> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      off();
      reject(new Error(`Timed out waiting for ${event}`));
    }, timeoutMs);
    const off = c.onServer(event, ((payload: Parameters<ServerToClientEvents[K]>[0]) => {
      if (!predicate(payload)) return;
      clearTimeout(timer);
      off();
      resolve(payload);
    }) as ServerToClientEvents[K]);
  });
}

function waitForRoom(
  c: VibeClient,
  predicate: (room: RoomState) => boolean,
  timeoutMs = 3_000,
): Promise<RoomState> {
  return new Promise((resolve, reject) => {
    if (c.room && predicate(c.room)) return resolve(c.room);
    const timer = setTimeout(() => {
      off();
      reject(new Error("Timed out waiting for room state"));
    }, timeoutMs);
    const off = c.on("room", (room) => {
      if (room && predicate(room)) {
        clearTimeout(timer);
        off();
        resolve(room);
      }
    });
  });
}

async function expectError(promise: Promise<unknown>, code: string) {
  await expect(promise).rejects.toMatchObject({ code });
}

async function twoParticipants() {
  const alice = client();
  const bob = client();
  const created = await alice.createRoom("Alice");
  const joined = await bob.joinRoom(created.roomId, "Bob");
  await waitForRoom(alice, (r) => r.participants.length === 2);
  return {
    alice,
    bob,
    roomId: created.roomId,
    aliceId: created.participantId,
    bobId: joined.participantId,
  };
}

beforeEach(async () => {
  await startServer();
});

afterEach(async () => {
  for (const c of clients.splice(0)) c.disconnect();
  await app.close();
});

describe("socket integration", () => {
  it("two participants join and see each other's connection status", async () => {
    const { alice, bob, aliceId, bobId } = await twoParticipants();
    const fromAlice = alice.room!;
    expect(fromAlice.participants.map((p) => [p.id, p.status])).toEqual([
      [aliceId, "connected"],
      [bobId, "connected"],
    ]);
    expect(bob.room!.ownerId).toBe(aliceId);
  });

  it("propagates viewing-mode switches", async () => {
    const { alice, bob } = await twoParticipants();
    await bob.request("room:mode:change", { mode: "netflix" });
    await waitForRoom(alice, (r) => r.mode === "netflix");
    await alice.request("room:mode:change", { mode: "screen" });
    await waitForRoom(bob, (r) => r.mode === "screen");
  });

  it("propagates playback commands with origin tracking", async () => {
    const { alice, bob, aliceId } = await twoParticipants();
    await alice.request("room:mode:change", { mode: "netflix" });
    const commandId = createCommandId();
    const received = nextEvent(bob, "netflix:state");
    const ack = await alice.request("netflix:media:change", {
      commandId,
      baseRevision: 0,
      mediaId: "netflix:80057281",
      title: "Example",
      positionSeconds: 42,
      playing: true,
    });
    const event = await received;
    expect(ack.state.revision).toBe(1);
    expect(event.origin).toEqual({ participantId: aliceId, commandId, action: "media" });
    expect(event.state.mediaUrl).toBe("https://www.netflix.com/watch/80057281");
    await waitForRoom(bob, (r) => r.playback.revision === 1);

    await expectError(
      bob.request("netflix:pause", {
        commandId: createCommandId(),
        baseRevision: 0,
        positionSeconds: 1,
      }),
      "STALE_REVISION",
    );
  });

  it("measures clock offset via clock:ping", async () => {
    const alice = client();
    await alice.waitForConnection();
    const t0 = Date.now();
    const res = await alice.request("clock:ping", { t0 });
    expect(res.t0).toBe(t0);
    expect(Math.abs(res.serverTime - Date.now())).toBeLessThan(1_000);
  });

  it("resumes the same identity after a network interruption", async () => {
    const { alice, bob, bobId } = await twoParticipants();
    const disconnected = nextEvent(alice, "participant:disconnected");
    const reconnected = nextEvent(alice, "participant:reconnected", undefined, 6_000);
    // Simulate a dropped connection (not a client-initiated disconnect).
    bob.socket.io.engine.close();
    expect((await disconnected).participantId).toBe(bobId);
    expect((await reconnected).participantId).toBe(bobId);
    const room = await waitForRoom(bob, (r) =>
      r.participants.every((p) => p.status === "connected"),
    );
    expect(room.participants).toHaveLength(2);
    expect(bob.participantId).toBe(bobId);
  });

  it("restores a session from a new connection (page reload)", async () => {
    const { roomId, bob, bobId } = await twoParticipants();
    const token = bob.session!.sessionToken;
    bob.disconnect();
    const reloaded = client();
    const grant = await reloaded.resumeRoom(roomId, token);
    expect(grant.participantId).toBe(bobId);
  });

  it("locks rooms against new participants", async () => {
    await app.close();
    await startServer({ ROOM_MAX_PARTICIPANTS: "4" });
    const { alice, roomId } = await twoParticipants();
    await alice.request("room:lock", { locked: true });
    await expectError(client().joinRoom(roomId, "Carol"), "ROOM_LOCKED");
    await alice.request("room:lock", { locked: false });
    await expect(client().joinRoom(roomId, "Carol")).resolves.toMatchObject({ roomId });
  });

  it("rejects unauthorized and invalid operations", async () => {
    const { bob, roomId } = await twoParticipants();
    const outsider = client();
    await outsider.waitForConnection();
    await expectError(outsider.request("room:mode:change", { mode: "netflix" }), "NOT_IN_ROOM");
    await expectError(
      outsider.request("room:resume", {
        roomId,
        sessionToken: "v1.forged.token-value",
        client: "web",
        exclusive: false,
      }),
      "SESSION_INVALID",
    );
    await expectError(bob.request("room:lock", { locked: true }), "FORBIDDEN");
    await expectError(
      bob.request("room:mode:change", { mode: "karaoke" } as unknown as { mode: "screen" }),
      "VALIDATION_FAILED",
    );
    await expectError(
      bob.request("room:settings:update", {
        settings: { locked: true } as unknown as { autoSync: boolean },
      }),
      "VALIDATION_FAILED",
    );
  });

  it("serves the socket path with and without a trailing slash", async () => {
    // Clients behind the web app's rewrite omit the slash; older builds still send it.
    for (const addTrailingSlash of [false, true]) {
      const socket = ioClient(url, {
        transports: ["websocket"],
        addTrailingSlash,
        auth: { protocolVersion: PROTOCOL_VERSION + 1 },
        reconnection: false,
      });
      const error = await new Promise<Error>((resolve) => socket.on("connect_error", resolve));
      // Reaching the protocol check proves the handshake got to the server's middleware.
      expect(error.message).toBe("PROTOCOL_MISMATCH");
      socket.close();
    }
  });

  it("rejects handshakes with the wrong protocol version", async () => {
    const socket = ioClient(url, {
      transports: ["websocket"],
      auth: { protocolVersion: PROTOCOL_VERSION + 1 },
      reconnection: false,
    });
    const error = await new Promise<Error>((resolve) => socket.on("connect_error", resolve));
    expect(error.message).toBe("PROTOCOL_MISMATCH");
    socket.close();
  });

  it("scopes WebRTC signaling to the intended participant", async () => {
    await app.close();
    await startServer({ ROOM_MAX_PARTICIPANTS: "3" });
    const { alice, bob, roomId, bobId } = await twoParticipants();
    const carol = client();
    await carol.joinRoom(roomId, "Carol");

    const screen = await alice.request("screen:start", {
      source: "screen",
      audio: true,
      quality: DEFAULT_QUALITY_SETTINGS,
    });
    const sessionId = screen.sessionId!;
    let carolGotOffer = false;
    carol.onServer("webrtc:offer", () => {
      carolGotOffer = true;
    });
    const bobOffer = nextEvent(bob, "webrtc:offer");
    await alice.request("webrtc:offer", {
      sessionId,
      connectionId: "conn-0001",
      to: { participantId: bobId, client: "web" },
      description: { type: "offer", sdp: "v=0\r\n" },
    });
    const offer = await bobOffer;
    expect(offer.from).toEqual({ participantId: alice.participantId, client: "web" });
    expect(offer).not.toHaveProperty("to");

    const aliceAnswer = nextEvent(alice, "webrtc:answer");
    await bob.request("webrtc:answer", {
      sessionId,
      connectionId: "conn-0001",
      to: { participantId: alice.participantId!, client: "web" },
      description: { type: "answer", sdp: "v=0\r\n" },
    });
    await aliceAnswer;
    const candidate = nextEvent(alice, "webrtc:ice-candidate");
    await bob.request("webrtc:ice-candidate", {
      sessionId,
      connectionId: "conn-0001",
      to: { participantId: alice.participantId!, client: "web" },
      candidate: {
        candidate: "candidate:1 1 udp 1 192.0.2.1 5000 typ host",
        sdpMid: "0",
        sdpMLineIndex: 0,
      },
    });
    await candidate;

    await expectError(
      bob.request("webrtc:offer", {
        sessionId,
        connectionId: "conn-0001",
        to: { participantId: carol.participantId!, client: "web" },
        description: { type: "offer", sdp: "v=0" },
      }),
      "FORBIDDEN",
    );
    await expectError(
      alice.request("webrtc:offer", {
        sessionId: "AAAAAAAAAAAAAAAA",
        connectionId: "conn-0001",
        to: { participantId: bobId, client: "web" },
        description: { type: "offer", sdp: "v=0" },
      }),
      "NO_ACTIVE_SESSION",
    );
    await new Promise((r) => setTimeout(r, 100));
    expect(carolGotOffer).toBe(false);
  });

  it("runs a call and relays its signaling between members only", async () => {
    await app.close();
    await startServer({ ROOM_MAX_PARTICIPANTS: "3" });
    const { alice, bob, roomId, aliceId, bobId } = await twoParticipants();
    const carol = client();
    await carol.joinRoom(roomId, "Carol");

    const call = await alice.request("call:join", { audio: true, video: true });
    // Others learn about it from `call:state`, which the socket client folds into the room.
    await waitForRoom(carol, (r) => r.call.sessionId === call.sessionId);
    await bob.request("call:join", { audio: false, video: true });
    await waitForRoom(alice, (r) => r.call.members.length === 2);
    const sessionId = call.sessionId!;

    const quality = {
      sessionId,
      to: { participantId: bobId, client: "web" as const },
      send: 0,
      receive: 5,
      congestion: 0,
    };
    const requested = nextEvent(bob, "call:quality");
    await alice.request("call:quality", quality);
    expect(await requested).toEqual({
      sessionId,
      from: { participantId: aliceId, client: "web" },
      send: 0,
      receive: 5,
      congestion: 0,
    });
    const emergency = nextEvent(bob, "call:quality");
    await alice.request("call:quality", { ...quality, send: 4, sendNetwork: 6, receiveNetwork: 7 });
    expect(await emergency).toMatchObject({
      send: 4,
      sendNetwork: 6,
      receive: 5,
      receiveNetwork: 7,
    });
    await expectError(
      alice.request("call:quality", { ...quality, receiveNetwork: 8 }),
      "VALIDATION_FAILED",
    );
    await expectError(carol.request("call:quality", quality), "FORBIDDEN");
    await expectError(
      alice.request("call:quality", { ...quality, receive: 6 }),
      "VALIDATION_FAILED",
    );
    const share = await alice.request("screen:start", {
      source: "tab",
      audio: true,
      quality: DEFAULT_QUALITY_SETTINGS,
    });
    await expectError(
      alice.request("call:quality", { ...quality, sessionId: share.sessionId! }),
      "NO_ACTIVE_SESSION",
    );

    let carolGotSignal = false;
    carol.onServer("webrtc:offer", () => {
      carolGotSignal = true;
    });
    const bobOffer = nextEvent(bob, "webrtc:offer", (m) => m.sessionId === sessionId);
    await alice.request("webrtc:offer", {
      sessionId,
      connectionId: "call-0001",
      to: { participantId: bobId, client: "web" },
      description: { type: "offer", sdp: "v=0\r\n" },
    });
    expect((await bobOffer).from).toEqual({ participantId: aliceId, client: "web" });
    const aliceRestart = nextEvent(alice, "webrtc:restart");
    await bob.request("webrtc:restart", {
      sessionId,
      connectionId: "00000000",
      to: { participantId: aliceId, client: "web" },
    });
    await aliceRestart;

    await expectError(
      carol.request("webrtc:offer", {
        sessionId,
        connectionId: "call-0002",
        to: { participantId: aliceId, client: "web" },
        description: { type: "offer", sdp: "v=0" },
      }),
      "FORBIDDEN",
    );
    await expectError(
      alice.request("webrtc:offer", {
        sessionId,
        connectionId: "call-0002",
        to: { participantId: carol.participantId!, client: "web" },
        description: { type: "offer", sdp: "v=0" },
      }),
      "FORBIDDEN",
    );

    const muted = nextEvent(alice, "call:state", (p) => p.call.members[1]?.audio === true);
    await bob.request("call:media:update", { audio: true, video: false });
    expect((await muted).call.members[1]).toMatchObject({ participantId: bobId, video: false });

    const ended = nextEvent(carol, "call:state", (p) => p.call.sessionId === null);
    await alice.request("call:leave", {});
    await bob.request("call:leave", {});
    await ended;
    await new Promise((r) => setTimeout(r, 100));
    expect(carolGotSignal).toBe(false);
  });

  it("moves a call of three to LiveKit and gives its members access", async () => {
    await app.close();
    const livekit = new FakeLiveKit();
    await startServer({ ROOM_MAX_PARTICIPANTS: "4" }, livekit);
    const { alice, bob, roomId, aliceId } = await twoParticipants();
    const carol = client();
    await carol.joinRoom(roomId, "Carol");
    const dave = client();
    await dave.joinRoom(roomId, "Dave");

    await alice.request("call:join", { audio: true, video: true });
    const call = await bob.request("call:join", { audio: true, video: true });
    expect(call.transport).toBe("mesh");
    await expectError(alice.request("call:livekit:token", {}), "LIVEKIT_UNAVAILABLE");

    const moved = waitForRoom(alice, (r) => r.call.transport === "livekit");
    expect((await carol.request("call:join", { audio: true, video: false })).transport).toBe(
      "livekit",
    );
    await moved;
    expect(await alice.request("call:livekit:token", {})).toEqual({
      url: "wss://livekit.test",
      token: `token:${call.sessionId}:${aliceId}`,
      e2eeKey: null,
    });
    await expectError(dave.request("call:livekit:token", {}), "NOT_IN_CALL");

    await alice.request("call:leave", {});
    expect(livekit.removed).toEqual([{ callSessionId: call.sessionId, participantId: aliceId }]);
  });

  it("does not let the extension join a call", async () => {
    const { alice, roomId } = await twoParticipants();
    const ext = client("extension");
    await ext.resumeRoom(roomId, alice.session!.sessionToken);
    await expectError(ext.request("call:join", { audio: true, video: false }), "FORBIDDEN");
  });

  it("relays chat messages to the room and keeps a history for newcomers", async () => {
    await app.close();
    await startServer({ ROOM_MAX_PARTICIPANTS: "3" });
    const { alice, bob, roomId, aliceId } = await twoParticipants();

    const received = nextEvent(bob, "chat:message");
    const sent = await alice.request("chat:send", { text: "  Popcorn's ready  " });
    expect(sent).toMatchObject({
      participantId: aliceId,
      displayName: "Alice",
      text: "Popcorn's ready",
    });
    expect((await received).message).toEqual(sent);

    const carol = client();
    await carol.joinRoom(roomId, "Carol");
    expect(await carol.request("chat:history", {})).toEqual({ messages: [sent] });

    await expectError(alice.request("chat:send", { text: "   " }), "VALIDATION_FAILED");
    await expectError(alice.request("chat:send", { text: "two\nlines" }), "VALIDATION_FAILED");
    await expectError(alice.request("chat:send", { text: "x".repeat(501) }), "VALIDATION_FAILED");
    const outsider = client();
    await outsider.waitForConnection();
    await expectError(outsider.request("chat:send", { text: "hi" }), "NOT_IN_ROOM");
  });

  it("rate-limits chat floods", async () => {
    const { alice } = await twoParticipants();
    const results = await Promise.allSettled(
      Array.from({ length: 15 }, (_, i) => alice.request("chat:send", { text: `spam ${i}` })),
    );
    const limited = results.filter(
      (r) => r.status === "rejected" && (r.reason as { code?: string }).code === "RATE_LIMITED",
    );
    expect(limited.length).toBeGreaterThan(0);
  });

  it("enforces a single presenter and notifies everyone when sharing ends", async () => {
    const { alice, bob } = await twoParticipants();
    const screen = await alice.request("screen:start", {
      source: "tab",
      audio: true,
      quality: DEFAULT_QUALITY_SETTINGS,
    });
    await waitForRoom(
      bob,
      (r) => r.screen.status === "live" && r.screen.presenterId === alice.participantId,
    );
    await expectError(
      bob.request("screen:start", {
        source: "tab",
        audio: true,
        quality: DEFAULT_QUALITY_SETTINGS,
      }),
      "PRESENTER_ACTIVE",
    );
    const ended = nextEvent(bob, "screen:state", (p) => p.screen.status === "idle");
    await alice.request("screen:stop", { sessionId: screen.sessionId! });
    await ended;
    await expect(
      bob.request("screen:start", {
        source: "window",
        audio: false,
        quality: DEFAULT_QUALITY_SETTINGS,
      }),
    ).resolves.toMatchObject({
      presenterId: bob.participantId,
    });
  });

  it("cleans up participants who leave or time out", async () => {
    await app.close();
    await startServer({ PARTICIPANT_RECONNECT_GRACE_SECONDS: "5" });
    const { alice, bob, bobId } = await twoParticipants();
    const left = nextEvent(alice, "participant:left");
    await bob.leaveRoom();
    expect(await left).toMatchObject({ participantId: bobId, reason: "left" });
    await waitForRoom(alice, (r) => r.participants.length === 1);
  });

  it("removes kicked participants and ends their session", async () => {
    const { alice, bob, bobId } = await twoParticipants();
    const lost = new Promise<AppErrorShape>((resolve) => bob.on("session-lost", resolve));
    await alice.request("participant:remove", { participantId: bobId });
    expect((await lost).code).toBe("REMOVED_FROM_ROOM");
    await waitForRoom(alice, (r) => r.participants.length === 1);
  });

  it("coordinates group buffering between participants", async () => {
    const { alice, bob, bobId } = await twoParticipants();
    await alice.request("room:mode:change", { mode: "netflix" });
    await alice.request("netflix:media:change", {
      commandId: createCommandId(),
      baseRevision: 0,
      mediaId: "netflix:1",
      title: null,
      positionSeconds: 0,
      playing: true,
    });
    const held = nextEvent(alice, "netflix:state", (p) => p.state.hold !== null);
    await bob.request("netflix:buffering:start", { mediaId: "netflix:1" });
    const hold = await held;
    expect(hold.state.playing).toBe(false);
    expect(hold.state.hold?.participantIds).toEqual([bobId]);
    const resumed = nextEvent(
      alice,
      "netflix:state",
      (p) => p.state.hold === null && p.state.playing,
    );
    await bob.request("netflix:buffering:end", { mediaId: "netflix:1" });
    expect((await resumed).origin?.action).toBe("resume");
  });

  it("issues ICE server configuration to participants only", async () => {
    const { alice } = await twoParticipants();
    await expect(alice.request("webrtc:ice-servers", {})).resolves.toEqual({
      iceServers: [],
      expiresAt: null,
    });
    const outsider = client();
    await outsider.waitForConnection();
    await expectError(outsider.request("webrtc:ice-servers", {}), "NOT_IN_ROOM");
  });

  it("supports the extension joining as the same participant", async () => {
    const { alice, roomId } = await twoParticipants();
    const ext = client("extension");
    const grant = await ext.resumeRoom(roomId, alice.session!.sessionToken);
    expect(grant.participantId).toBe(alice.participantId);
    await waitForRoom(alice, (r) => r.participants[0]!.clients.includes("extension"));
  });

  it("pairs an extension with a code, and lets it come back by itself", async () => {
    const { alice, bob } = await twoParticipants();
    const { code } = await alice.request("pairing:create", {});
    const extension = client("extension");
    const grant = await extension.pair(`${code.slice(0, 4)}-${code.slice(4)}`.toLowerCase());
    expect(grant.participantId).toBe(alice.participantId);
    const room = await waitForRoom(bob, (r) => r.participants[0]!.clients.includes("extension"));
    expect(room.participants).toHaveLength(2);

    // The connection drops: it resumes with the token it was given.
    const resumed = new Promise((resolve) => extension.on("resumed", resolve));
    extension.socket.io.engine.close();
    await resumed;
    expect(extension.participantId).toBe(alice.participantId);

    // The app ends it. The extension is told, and Alice stays.
    const lost = new Promise((resolve) => extension.on("session-lost", resolve));
    await alice.request("pairing:end", {});
    await expect(lost).resolves.toMatchObject({ code: "SESSION_INVALID" });
    await waitForRoom(bob, (r) => !r.participants[0]!.clients.includes("extension"));
    expect(bob.room!.participants).toHaveLength(2);
  });

  it("lets an extension go without taking its person along", async () => {
    const { alice, bob } = await twoParticipants();
    const extension = client("extension");
    await extension.pair((await alice.request("pairing:create", {})).code);
    await waitForRoom(bob, (r) => r.participants[0]!.clients.includes("extension"));
    await extension.unpair();
    expect(extension.session).toBeNull();
    const room = await waitForRoom(bob, (r) => !r.participants[0]!.clients.includes("extension"));
    expect(room.participants).toHaveLength(2);
    expect(alice.session).not.toBeNull();
    // The same connection can be used for another code.
    await extension.pair((await alice.request("pairing:create", {})).code);
    expect(extension.participantId).toBe(alice.participantId);
  });

  it("does not take pairing codes from a web page, nor endless guesses", async () => {
    const { alice } = await twoParticipants();
    const { code } = await alice.request("pairing:create", {});
    const page = ioClient(url, {
      path: "/socket.io",
      addTrailingSlash: false,
      transports: ["websocket"],
      auth: { protocolVersion: PROTOCOL_VERSION },
      extraHeaders: { origin: "http://localhost:3000" },
    });
    try {
      const answer = await page.timeout(3_000).emitWithAck("pairing:redeem", { code });
      expect(answer).toMatchObject({ ok: false, error: { code: "FORBIDDEN" } });
    } finally {
      page.disconnect();
    }
    const guesser = client("extension");
    const codes = await Promise.all(
      Array.from({ length: 25 }, (_, i) =>
        guesser.pair(`0000${String(i).padStart(4, "0")}`).then(
          () => "ok",
          (error: { code: string }) => error.code,
        ),
      ),
    );
    expect(new Set(codes)).toEqual(new Set(["PAIRING_INVALID", "RATE_LIMITED"]));
  });
});
