import {
  AppError,
  DEFAULT_QUALITY_SETTINGS,
  LIMITS,
  PAIRING_CODE_TTL_MS,
  createCommandId,
  type ErrorCode,
} from "@vibe/shared";
import { describe, expect, it } from "vitest";
import { CALL_SFU_RELEASE_DELAY_MS } from "../src/rooms/room-service";
import { FakeLiveKit, createTestService } from "./helpers";

function expectCode(fn: () => unknown, code: ErrorCode) {
  try {
    fn();
  } catch (error) {
    expect(error).toBeInstanceOf(AppError);
    expect((error as AppError).code).toBe(code);
    return;
  }
  throw new Error(`Expected ${code} to be thrown`);
}

describe("room creation and joining", () => {
  it("creates a room with the creator as owner and a non-guessable id", () => {
    const t = createTestService();
    const { grant } = t.create();
    expect(grant.roomId).toMatch(/^[A-Za-z0-9_-]{22}$/);
    expect(grant.state.ownerId).toBe(grant.participantId);
    expect(grant.state.participants).toHaveLength(1);
    expect(grant.state.settings.maxParticipants).toBe(2);
    expect(grant.sessionToken.startsWith("v1.")).toBe(true);
  });

  it("lets a second participant join and broadcasts it", () => {
    const t = createTestService();
    const { grant } = t.create();
    const bob = t.join(grant.roomId);
    expect(bob.grant.state.participants.map((p) => p.displayName)).toEqual(["Alice", "Bob"]);
    expect(t.sink.named("participant:joined")).toHaveLength(1);
  });

  it("enforces the participant limit", () => {
    const t = createTestService();
    const { grant } = t.create();
    t.join(grant.roomId);
    expectCode(() => t.join(grant.roomId, "Carol"), "ROOM_FULL");
  });

  it("honours a configurable participant limit", () => {
    const t = createTestService({ ROOM_MAX_PARTICIPANTS: "3" });
    const { grant } = t.create();
    t.join(grant.roomId);
    expect(() => t.join(grant.roomId, "Carol")).not.toThrow();
  });

  it("rejects unknown rooms", () => {
    const t = createTestService();
    expectCode(() => t.join("AAAAAAAAAAAAAAAAAAAAAA"), "ROOM_NOT_FOUND");
  });

  it("blocks new participants when locked, but not resumes", () => {
    const t = createTestService({ ROOM_MAX_PARTICIPANTS: "3" });
    const { grant, ctx } = t.create();
    const bob = t.join(grant.roomId);
    t.service.setLocked(ctx, true);
    expectCode(() => t.join(grant.roomId, "Carol"), "ROOM_LOCKED");
    t.service.detachSocket(bob.ctx.socketId);
    expect(() => t.resume(grant.roomId, bob.grant.sessionToken)).not.toThrow();
  });

  it("previews a room for its invitation page without changing it", () => {
    const t = createTestService({ ROOM_MAX_PARTICIPANTS: "3" });
    const { grant, ctx } = t.create("Alice");
    t.service.updateSettings(ctx, { maxParticipants: 2 });
    const revision = t.repository.get(grant.roomId)!.revision;
    const events = t.sink.events.length;
    expect(t.service.previewRoom(grant.roomId)).toEqual({
      hostName: "Alice",
      participantCount: 1,
      maxParticipants: 2,
      mode: "screen",
      locked: false,
      full: false,
      sharing: false,
      inCall: 0,
    });
    expect(t.repository.get(grant.roomId)!.revision).toBe(revision);
    expect(t.sink.events).toHaveLength(events);
    const bob = t.join(grant.roomId);
    expect(t.service.previewRoom(grant.roomId)).toMatchObject({ participantCount: 2, full: true });
    t.service.setLocked(ctx, true);
    expect(t.service.previewRoom(grant.roomId).locked).toBe(true);
    // A place held past the reconnect grace counts as free, as it does when joining.
    t.service.setLocked(ctx, false);
    t.service.detachSocket(bob.ctx.socketId);
    expect(t.service.previewRoom(grant.roomId).full).toBe(true);
    t.clock.advance(t.config.rooms.participantGraceMs);
    expect(t.service.previewRoom(grant.roomId)).toMatchObject({ participantCount: 1, full: false });
    expectCode(() => t.service.previewRoom("AAAAAAAAAAAAAAAAAAAAAA"), "ROOM_NOT_FOUND");
  });

  it("prevents one socket from joining twice", () => {
    const t = createTestService();
    const { grant, ctx } = t.create();
    expectCode(
      () =>
        t.service.joinRoom({
          roomId: grant.roomId,
          displayName: "x",
          client: "web",
          socketId: ctx.socketId,
        }),
      "ALREADY_IN_ROOM",
    );
  });
});

describe("authorization", () => {
  it("restricts owner-only operations", () => {
    const t = createTestService();
    const { grant } = t.create();
    const bob = t.join(grant.roomId);
    expectCode(() => t.service.setLocked(bob.ctx, true), "FORBIDDEN");
    expectCode(() => t.service.kickParticipant(bob.ctx, grant.participantId), "FORBIDDEN");
    expectCode(() => t.service.updateSettings(bob.ctx, { autoSync: false }), "FORBIDDEN");
    expectCode(() => t.service.transferOwnership(bob.ctx, bob.ctx.participantId), "FORBIDDEN");
  });

  it("rejects contexts whose connection was replaced or removed", () => {
    const t = createTestService();
    const { grant } = t.create();
    const bob = t.join(grant.roomId);
    t.resume(grant.roomId, bob.grant.sessionToken); // replaces bob's web connection
    expectCode(() => t.service.changeMode(bob.ctx, "netflix"), "UNAUTHORIZED");
  });

  it("enforces host-only controls for playback and mode", () => {
    const t = createTestService();
    const { grant, ctx } = t.create();
    const bob = t.join(grant.roomId);
    t.service.updateSettings(ctx, { hostOnlyControls: true });
    expectCode(() => t.service.changeMode(bob.ctx, "netflix"), "FORBIDDEN");
    t.service.changeMode(ctx, "netflix");
    expectCode(
      () =>
        t.service.playbackCommand(bob.ctx, {
          type: "play",
          commandId: createCommandId(),
          baseRevision: 0,
          positionSeconds: 0,
        }),
      "FORBIDDEN",
    );
  });

  it("rejects tampered and foreign session tokens", () => {
    const t = createTestService();
    const a = t.create();
    const b = t.create("Zed");
    expectCode(() => t.resume(a.grant.roomId, `${a.grant.sessionToken}x`), "SESSION_INVALID");
    expectCode(() => t.resume(a.grant.roomId, b.grant.sessionToken), "SESSION_INVALID");
  });

  it("rejects expired session tokens", () => {
    const t = createTestService({ SESSION_TTL_MINUTES: "5" });
    const { grant } = t.create();
    t.clock.advance(6 * 60_000);
    expectCode(() => t.resume(grant.roomId, grant.sessionToken), "SESSION_EXPIRED");
  });
});

describe("leaving, ownership and session restoration", () => {
  it("transfers ownership explicitly", () => {
    const t = createTestService();
    const { grant, ctx } = t.create();
    const bob = t.join(grant.roomId);
    t.service.transferOwnership(ctx, bob.ctx.participantId);
    expect(t.service.getPublicState(grant.roomId)?.ownerId).toBe(bob.ctx.participantId);
  });

  it("transfers ownership automatically when the owner leaves", () => {
    const t = createTestService();
    const { grant, ctx } = t.create();
    const bob = t.join(grant.roomId);
    t.service.leave(ctx);
    const state = t.service.getPublicState(grant.roomId)!;
    expect(state.ownerId).toBe(bob.ctx.participantId);
    expect(state.participants).toHaveLength(1);
    expect(t.sink.named("participant:left").at(-1)?.payload).toMatchObject({ reason: "left" });
  });

  it("treats a disconnect as temporary and restores identity on resume", () => {
    const t = createTestService();
    const { grant } = t.create();
    const bob = t.join(grant.roomId);
    t.service.detachSocket(bob.ctx.socketId);
    let state = t.service.getPublicState(grant.roomId)!;
    expect(state.participants.find((p) => p.id === bob.ctx.participantId)?.status).toBe(
      "disconnected",
    );

    t.clock.advance(60_000);
    t.service.sweep();
    const resumed = t.resume(grant.roomId, bob.grant.sessionToken);
    expect(resumed.grant.participantId).toBe(bob.ctx.participantId);
    state = t.service.getPublicState(grant.roomId)!;
    expect(state.participants.find((p) => p.id === bob.ctx.participantId)?.status).toBe(
      "connected",
    );
    expect(t.sink.named("participant:reconnected")).toHaveLength(1);
  });

  it("removes a participant after the reconnect grace period and reassigns ownership", () => {
    const t = createTestService({ PARTICIPANT_RECONNECT_GRACE_SECONDS: "60" });
    const { grant, ctx } = t.create();
    const bob = t.join(grant.roomId);
    t.service.detachSocket(ctx.socketId); // owner drops
    t.clock.advance(61_000);
    t.service.sweep();
    const state = t.service.getPublicState(grant.roomId)!;
    expect(state.participants.map((p) => p.id)).toEqual([bob.ctx.participantId]);
    expect(state.ownerId).toBe(bob.ctx.participantId);
    expectCode(() => t.resume(grant.roomId, grant.sessionToken), "SESSION_INVALID");
  });

  it("does not hand ownership away on a temporary disconnect", () => {
    const t = createTestService();
    const { grant, ctx } = t.create();
    t.join(grant.roomId);
    t.service.detachSocket(ctx.socketId);
    t.clock.advance(10_000);
    t.service.sweep();
    expect(t.service.getPublicState(grant.roomId)?.ownerId).toBe(grant.participantId);
  });

  it("replaces an existing connection on non-exclusive resume and refuses exclusive resume", () => {
    const t = createTestService();
    const { grant, ctx } = t.create();
    expectCode(() => t.resume(grant.roomId, grant.sessionToken, "web", true), "SESSION_ACTIVE");
    t.resume(grant.roomId, grant.sessionToken, "web", false);
    expect(t.sink.evictions.map((e) => e.socketId)).toEqual([ctx.socketId]);
    expect(t.sink.evictions[0]?.error.code).toBe("SESSION_ACTIVE");
  });

  it("supports a web and an extension client for the same participant", () => {
    const t = createTestService();
    const { grant } = t.create();
    t.resume(grant.roomId, grant.sessionToken, "extension");
    const state = t.service.getPublicState(grant.roomId)!;
    expect(state.participants[0]?.clients).toEqual(["web", "extension"]);
  });

  it("kicks a participant, closes their connections and revokes their token", () => {
    const t = createTestService();
    const { grant, ctx } = t.create();
    const bob = t.join(grant.roomId);
    t.service.kickParticipant(ctx, bob.ctx.participantId);
    expect(t.sink.evictions[0]).toMatchObject({
      socketId: bob.ctx.socketId,
      error: { code: "REMOVED_FROM_ROOM" },
    });
    expectCode(() => t.resume(grant.roomId, bob.grant.sessionToken), "SESSION_INVALID");
  });

  it("refreshes session tokens", () => {
    const t = createTestService();
    const { grant, ctx } = t.create();
    t.clock.advance(1_000);
    const refreshed = t.service.refreshSession(ctx);
    expect(refreshed.sessionExpiresAt).toBeGreaterThan(grant.sessionExpiresAt);
    expect(t.tokens.verify(refreshed.sessionToken).participantId).toBe(ctx.participantId);
  });
});

describe("pairing an extension with the Vibe app", () => {
  /** Two people, so that a room for two is full, and Alice's extension. */
  function paired() {
    const t = createTestService();
    const alice = t.create();
    const bob = t.join(alice.grant.roomId);
    const extension = t.redeem(t.service.createPairing(alice.ctx).code);
    return { t, alice, bob, extension, room: () => t.repository.get(alice.grant.roomId)! };
  }

  it("connects the extension as the same person, in a room that is full", () => {
    const { t, alice, extension, room } = paired();
    expect(extension.grant.participantId).toBe(alice.grant.participantId);
    expect(room().participants.size).toBe(2);
    expect(extension.grant.state.participants[0]!.clients).toEqual(["web", "extension"]);
    expect(t.sink.named("participant:joined")).toHaveLength(1); // Bob
    t.service.changeMode(extension.ctx, "netflix");
    expect(room().mode).toBe("netflix");
  });

  it("makes codes that are easy to type, and work once", () => {
    const t = createTestService();
    const { ctx } = t.create();
    const { code, expiresAt } = t.service.createPairing(ctx);
    expect(code).toMatch(/^[0-9A-HJKMNP-TV-Z]{8}$/);
    expect(expiresAt).toBe(t.clock.now() + PAIRING_CODE_TTL_MS);
    t.redeem(code);
    expectCode(() => t.redeem(code), "PAIRING_INVALID");
  });

  it("refuses codes that ran out, were replaced, withdrawn or never existed", () => {
    const t = createTestService();
    const { ctx } = t.create();
    expectCode(() => t.redeem("00000000"), "PAIRING_INVALID");

    const old = t.service.createPairing(ctx);
    t.clock.advance(PAIRING_CODE_TTL_MS);
    expectCode(() => t.redeem(old.code), "PAIRING_INVALID");

    const first = t.service.createPairing(ctx);
    const second = t.service.createPairing(ctx);
    expectCode(() => t.redeem(first.code), "PAIRING_INVALID");
    t.service.endPairing(ctx);
    expectCode(() => t.redeem(second.code), "PAIRING_INVALID");
  });

  it("does not let a code outlive its owner or its room", () => {
    const { t, alice, bob, room } = paired();
    const forBob = t.service.createPairing(bob.ctx);
    t.service.leave(bob.ctx);
    expectCode(() => t.redeem(forBob.code), "PAIRING_INVALID");
    const forAlice = t.service.createPairing(alice.ctx);
    t.service.shutdown();
    expect(room()).toBeUndefined();
    expectCode(() => t.redeem(forAlice.code), "PAIRING_INVALID");
  });

  it("keeps the extension's token to extensions, also after a refresh", () => {
    const { t, alice, extension } = paired();
    const { roomId } = alice.grant;
    const refreshed = t.service.refreshSession(extension.ctx).sessionToken;
    for (const token of [extension.grant.sessionToken, refreshed]) {
      expectCode(() => t.resume(roomId, token, "web"), "SESSION_INVALID");
    }
    expect(t.sink.evictions).toEqual([]); // Nobody lost their connection to the attempt.
    // It comes back after a break, still for extensions only.
    t.service.detachSocket(extension.ctx.socketId);
    const back = t.resume(roomId, refreshed, "extension");
    expect(back.grant.participantId).toBe(alice.grant.participantId);
    expectCode(() => t.resume(roomId, back.grant.sessionToken, "web"), "SESSION_INVALID");
  });

  it("only gives codes to somebody's own client", () => {
    const { t, extension } = paired();
    expectCode(() => t.service.createPairing(extension.ctx), "FORBIDDEN");
  });

  it("disconnects the extension from the app, and its token with it", () => {
    const { t, alice, extension, room } = paired();
    t.service.startScreen(extension.ctx, {
      source: "tab",
      audio: true,
      quality: DEFAULT_QUALITY_SETTINGS,
    });
    t.service.endPairing(alice.ctx);
    expect(t.sink.evictions.map((e) => e.socketId)).toEqual([extension.ctx.socketId]);
    expect(room().screen.status).toBe("idle");
    expect(t.service.getPublicState(alice.grant.roomId)!.participants).toMatchObject([
      { displayName: "Alice", status: "connected", clients: ["web"] },
      { displayName: "Bob" },
    ]);
    expectCode(
      () => t.resume(alice.grant.roomId, extension.grant.sessionToken, "extension"),
      "SESSION_INVALID",
    );
    t.service.endPairing(alice.ctx); // Twice is harmless.
    // A new code connects it again.
    const again = t.redeem(t.service.createPairing(alice.ctx).code);
    expect(again.grant.participantId).toBe(alice.grant.participantId);
  });

  it("lets the extension take itself out, never its person", () => {
    for (const how of ["endPairing", "leave"] as const) {
      const { t, alice, extension, room } = paired();
      t.service[how](extension.ctx);
      expect(room().participants.size).toBe(2);
      expect(t.service.contextFor(extension.ctx.socketId)).toBeNull();
      expect(t.sink.evictions).toEqual([]);
      expectCode(
        () => t.resume(alice.grant.roomId, extension.grant.sessionToken, "extension"),
        "SESSION_INVALID",
      );
    }
  });

  it("replaces the extension that was paired before", () => {
    const { t, alice, extension } = paired();
    const other = t.redeem(t.service.createPairing(alice.ctx).code);
    expect(t.sink.evictions).toMatchObject([
      { socketId: extension.ctx.socketId, error: { code: "SESSION_ACTIVE" } },
    ]);
    expectCode(
      () => t.resume(alice.grant.roomId, extension.grant.sessionToken, "extension"),
      "SESSION_INVALID",
    );
    expect(t.service.contextFor(other.ctx.socketId)).not.toBeNull();
  });

  it("leaves with its person, and does not keep the place of an app that is gone", () => {
    const left = paired();
    left.t.service.leave(left.alice.ctx);
    expect(left.t.sink.evictions).toMatchObject([
      { socketId: left.extension.ctx.socketId, error: { code: "SESSION_INVALID" } },
    ]);

    const { t, alice, extension, room } = paired();
    t.service.detachSocket(alice.ctx.socketId);
    t.clock.advance(t.config.rooms.participantGraceMs - 1);
    t.service.sweep();
    expect(room().participants.size).toBe(2);
    // Back in time: the clock starts again the next time.
    const back = t.resume(alice.grant.roomId, alice.grant.sessionToken);
    t.clock.advance(t.config.rooms.participantGraceMs);
    t.service.sweep();
    expect(room().participants.size).toBe(2);
    t.service.detachSocket(back.ctx.socketId);
    t.clock.advance(t.config.rooms.participantGraceMs);
    t.service.sweep();
    expect(room().participants.size).toBe(1);
    expect(t.sink.evictions.at(-1)).toMatchObject({ socketId: extension.ctx.socketId });
  });

  it("still lets a website's extension keep the place while its page is closed", () => {
    const t = createTestService();
    const { grant, ctx } = t.create();
    t.join(grant.roomId);
    t.resume(grant.roomId, grant.sessionToken, "extension");
    t.service.detachSocket(ctx.socketId);
    t.clock.advance(t.config.rooms.participantGraceMs * 2);
    t.service.sweep();
    expect(t.repository.get(grant.roomId)!.participants.size).toBe(2);
    expectCode(
      () => t.service.endPairing(t.resume(grant.roomId, grant.sessionToken, "extension").ctx),
      "FORBIDDEN",
    );
  });
});

describe("room expiration", () => {
  it("keeps an empty room (and identities) until it expires", () => {
    const t = createTestService({
      ROOM_EXPIRATION_MINUTES: "30",
      PARTICIPANT_RECONNECT_GRACE_SECONDS: "60",
    });
    const { grant, ctx } = t.create();
    const bob = t.join(grant.roomId);
    t.service.detachSocket(ctx.socketId);
    t.service.detachSocket(bob.ctx.socketId);
    const state = t.service.getPublicState(grant.roomId)!;
    expect(state.expiresAt).toBe(t.clock.now() + 30 * 60_000);

    t.clock.advance(20 * 60_000);
    t.service.sweep();
    expect(() => t.resume(grant.roomId, bob.grant.sessionToken)).not.toThrow();
    expect(t.service.getPublicState(grant.roomId)?.expiresAt).toBeNull();
  });

  it("deletes the room after the empty-room expiration", () => {
    const t = createTestService({ ROOM_EXPIRATION_MINUTES: "30" });
    const { grant, ctx } = t.create();
    t.service.detachSocket(ctx.socketId);
    t.clock.advance(30 * 60_000);
    t.service.sweep();
    expect(t.service.getPublicState(grant.roomId)).toBeNull();
    expect(t.repository.count()).toBe(0);
  });
});

describe("viewing modes and screen sharing", () => {
  it("switches modes and stops screen sharing when leaving screen mode", () => {
    const t = createTestService();
    const { grant, ctx } = t.create();
    t.join(grant.roomId);
    t.service.startScreen(ctx, {
      source: "screen",
      audio: true,
      quality: DEFAULT_QUALITY_SETTINGS,
    });
    t.service.changeMode(ctx, "netflix");
    const state = t.service.getPublicState(grant.roomId)!;
    expect(state.mode).toBe("netflix");
    expect(state.screen.status).toBe("idle");
  });

  it("allows a single presenter at a time", () => {
    const t = createTestService();
    const { grant, ctx } = t.create();
    const bob = t.join(grant.roomId);
    const screen = t.service.startScreen(ctx, {
      source: "tab",
      audio: true,
      quality: DEFAULT_QUALITY_SETTINGS,
    });
    expect(screen.presenterId).toBe(ctx.participantId);
    expectCode(
      () =>
        t.service.startScreen(bob.ctx, {
          source: "tab",
          audio: false,
          quality: DEFAULT_QUALITY_SETTINGS,
        }),
      "PRESENTER_ACTIVE",
    );
    expectCode(() => t.service.stopScreen(bob.ctx, screen.sessionId!), "FORBIDDEN");
    expectCode(
      () =>
        t.service.startScreen(ctx, {
          source: "tab",
          audio: true,
          quality: DEFAULT_QUALITY_SETTINGS,
        }) && t.service.stopScreen(ctx, "AAAAAAAAAAAAAAAA"),
      "NO_ACTIVE_SESSION",
    );
  });

  it("tells what is shared after the source changed, and lets older clients leave it out", () => {
    const t = createTestService();
    const { grant, ctx } = t.create();
    const bob = t.join(grant.roomId);
    const { sessionId } = t.service.startScreen(ctx, {
      source: "window",
      audio: true,
      quality: DEFAULT_QUALITY_SETTINGS,
    });
    const update = { sessionId: sessionId!, quality: DEFAULT_QUALITY_SETTINGS };
    const changed = t.service.updateScreenQuality(ctx, { ...update, source: "screen" });
    expect(changed).toMatchObject({ source: "screen", audio: true, sessionId });
    const later = t.service.updateScreenQuality(ctx, { ...update, audio: false });
    expect(later).toMatchObject({ source: "screen", audio: false, sessionId });
    expect(t.service.getPublicState(grant.roomId)!.screen).toEqual(later);
    expectCode(
      () => t.service.updateScreenQuality(bob.ctx, { ...update, source: "tab" }),
      "FORBIDDEN",
    );
  });

  it("transfers presenting privileges", () => {
    const t = createTestService();
    const { grant, ctx } = t.create();
    const bob = t.join(grant.roomId);
    t.service.startScreen(ctx, { source: "tab", audio: true, quality: DEFAULT_QUALITY_SETTINGS });
    t.service.changePresenter(ctx, bob.ctx.participantId);
    const state = t.service.getPublicState(grant.roomId)!;
    expect(state.screen.status).toBe("idle");
    expect(state.screen.invitedPresenterId).toBe(bob.ctx.participantId);
    expect(t.sink.named("screen:presenter:change")).toHaveLength(1);
    expect(() =>
      t.service.startScreen(bob.ctx, {
        source: "screen",
        audio: false,
        quality: DEFAULT_QUALITY_SETTINGS,
      }),
    ).not.toThrow();
  });

  it("keeps the session during the presenter grace period and ends it afterwards", () => {
    const t = createTestService({ PRESENTER_RECONNECT_GRACE_SECONDS: "20" });
    const { grant, ctx } = t.create();
    t.join(grant.roomId);
    t.service.startScreen(ctx, { source: "tab", audio: true, quality: DEFAULT_QUALITY_SETTINGS });
    t.service.detachSocket(ctx.socketId);
    t.clock.advance(10_000);
    t.service.sweep();
    expect(t.service.getPublicState(grant.roomId)?.screen.status).toBe("live");
    t.clock.advance(11_000);
    t.service.sweep();
    expect(t.service.getPublicState(grant.roomId)?.screen.status).toBe("idle");
  });

  it("stops sharing when the presenter leaves", () => {
    const t = createTestService();
    const { grant, ctx } = t.create();
    t.join(grant.roomId);
    t.service.startScreen(ctx, { source: "tab", audio: true, quality: DEFAULT_QUALITY_SETTINGS });
    t.service.leave(ctx);
    expect(t.service.getPublicState(grant.roomId)?.screen.status).toBe("idle");
  });

  it("routes signaling only between the presenter and other participants", () => {
    const t = createTestService({ ROOM_MAX_PARTICIPANTS: "3" });
    const { grant, ctx } = t.create();
    const bob = t.join(grant.roomId);
    const carol = t.join(grant.roomId, "Carol");
    expectCode(
      () =>
        t.service.routeSignal(ctx, "AAAAAAAAAAAAAAAA", {
          participantId: bob.ctx.participantId,
          client: "web",
        }),
      "NO_ACTIVE_SESSION",
    );

    const screen = t.service.startScreen(ctx, {
      source: "tab",
      audio: true,
      quality: DEFAULT_QUALITY_SETTINGS,
    });
    const sessionId = screen.sessionId!;
    const route = t.service.routeSignal(ctx, sessionId, {
      participantId: bob.ctx.participantId,
      client: "web",
    });
    expect(route.socketId).toBe(bob.ctx.socketId);
    expect(route.from).toEqual({ participantId: ctx.participantId, client: "web" });
    // Viewer → presenter allowed.
    expect(
      t.service.routeSignal(bob.ctx, sessionId, { participantId: ctx.participantId, client: "web" })
        .socketId,
    ).toBe(ctx.socketId);
    // Viewer → viewer is not.
    expectCode(
      () =>
        t.service.routeSignal(bob.ctx, sessionId, {
          participantId: carol.ctx.participantId,
          client: "web",
        }),
      "FORBIDDEN",
    );
    // Missing client.
    expectCode(
      () =>
        t.service.routeSignal(ctx, sessionId, {
          participantId: bob.ctx.participantId,
          client: "extension",
        }),
      "INVALID_TARGET",
    );
    // Self.
    expectCode(
      () =>
        t.service.routeSignal(ctx, sessionId, {
          participantId: ctx.participantId,
          client: "extension",
        }),
      "INVALID_TARGET",
    );
  });
});

describe("playback state", () => {
  function netflixRoom() {
    const t = createTestService();
    const owner = t.create();
    const bob = t.join(owner.grant.roomId);
    t.service.changeMode(owner.ctx, "netflix");
    return { t, owner, bob };
  }

  it("rejects playback commands outside Netflix mode", () => {
    const t = createTestService();
    const { ctx } = t.create();
    expectCode(
      () =>
        t.service.playbackCommand(ctx, {
          type: "play",
          commandId: createCommandId(),
          baseRevision: 0,
          positionSeconds: 0,
        }),
      "WRONG_MODE",
    );
  });

  it("applies commands with increasing revisions and broadcasts origin", () => {
    const { t, owner } = netflixRoom();
    const commandId = createCommandId();
    const { state } = t.service.playbackCommand(owner.ctx, {
      type: "media",
      commandId,
      baseRevision: 0,
      mediaId: "netflix:80100172",
      title: "Example",
      positionSeconds: 12,
      playing: true,
    });
    expect(state).toMatchObject({
      revision: 1,
      playing: true,
      mediaUrl: "https://www.netflix.com/watch/80100172",
      commandId,
    });
    const broadcast = t.sink.named("netflix:state").at(-1)!.payload as {
      origin: { commandId: string; action: string };
    };
    expect(broadcast.origin).toMatchObject({ commandId, action: "media" });
  });

  it("rejects stale revisions", () => {
    const { t, owner, bob } = netflixRoom();
    t.service.playbackCommand(owner.ctx, {
      type: "seek",
      commandId: createCommandId(),
      baseRevision: 0,
      positionSeconds: 30,
    });
    expectCode(
      () =>
        t.service.playbackCommand(bob.ctx, {
          type: "seek",
          commandId: createCommandId(),
          baseRevision: 0,
          positionSeconds: 90,
        }),
      "STALE_REVISION",
    );
    expect(t.service.getPublicState(owner.ctx.roomId)?.playback.positionSeconds).toBe(30);
  });

  it("processes duplicate command ids idempotently", () => {
    const { t, owner } = netflixRoom();
    const commandId = createCommandId();
    t.service.playbackCommand(owner.ctx, {
      type: "play",
      commandId,
      baseRevision: 0,
      positionSeconds: 5,
    });
    const before = t.sink.named("netflix:state").length;
    const again = t.service.playbackCommand(owner.ctx, {
      type: "play",
      commandId,
      baseRevision: 0,
      positionSeconds: 5,
    });
    expect(again.state.revision).toBe(1);
    expect(t.sink.named("netflix:state").length).toBe(before);
  });

  it("extrapolates the position while playing when applying the next command", () => {
    const { t, owner } = netflixRoom();
    t.service.playbackCommand(owner.ctx, {
      type: "play",
      commandId: createCommandId(),
      baseRevision: 0,
      positionSeconds: 10,
    });
    t.clock.advance(5_000);
    const { state } = t.service.playbackCommand(owner.ctx, {
      type: "rate",
      commandId: createCommandId(),
      baseRevision: 1,
      playbackRate: 1.5,
    });
    expect(state.positionSeconds).toBeCloseTo(15);
    expect(state.playbackRate).toBe(1.5);
  });

  it("pauses everyone during sustained buffering and resumes when ready", () => {
    const { t, owner, bob } = netflixRoom();
    t.service.playbackCommand(owner.ctx, {
      type: "media",
      commandId: createCommandId(),
      baseRevision: 0,
      mediaId: "netflix:1",
      title: null,
      positionSeconds: 0,
      playing: true,
    });
    t.clock.advance(4_000);
    t.service.bufferingChanged(bob.ctx, true, "netflix:1");
    let playback = t.service.getPublicState(owner.ctx.roomId)!.playback;
    expect(playback.playing).toBe(false);
    expect(playback.hold?.participantIds).toEqual([bob.ctx.participantId]);
    expect(playback.positionSeconds).toBeCloseTo(4);

    t.clock.advance(3_000);
    t.service.bufferingChanged(bob.ctx, false, "netflix:1");
    playback = t.service.getPublicState(owner.ctx.roomId)!.playback;
    expect(playback.playing).toBe(true);
    expect(playback.hold).toBeNull();
    expect(playback.positionSeconds).toBeCloseTo(4);
    expect(t.sink.named("netflix:buffering:start")).toHaveLength(1);
  });

  it("waits for every buffering participant before resuming", () => {
    const t = createTestService({ ROOM_MAX_PARTICIPANTS: "3" });
    const owner = t.create();
    const bob = t.join(owner.grant.roomId);
    const carol = t.join(owner.grant.roomId, "Carol");
    t.service.changeMode(owner.ctx, "netflix");
    t.service.playbackCommand(owner.ctx, {
      type: "media",
      commandId: createCommandId(),
      baseRevision: 0,
      mediaId: "netflix:1",
      title: null,
      positionSeconds: 0,
      playing: true,
    });
    t.service.bufferingChanged(bob.ctx, true, "netflix:1");
    t.service.bufferingChanged(carol.ctx, true, "netflix:1");
    t.service.bufferingChanged(bob.ctx, false, "netflix:1");
    expect(t.service.getPublicState(owner.ctx.roomId)!.playback.playing).toBe(false);
    t.service.bufferingChanged(carol.ctx, false, "netflix:1");
    expect(t.service.getPublicState(owner.ctx.roomId)!.playback.playing).toBe(true);
  });

  it("does not hold playback when group buffering is disabled, and times out holds", () => {
    const { t, owner, bob } = netflixRoom();
    t.service.playbackCommand(owner.ctx, {
      type: "media",
      commandId: createCommandId(),
      baseRevision: 0,
      mediaId: "netflix:1",
      title: null,
      positionSeconds: 0,
      playing: true,
    });
    t.service.updateSettings(owner.ctx, { syncBuffering: false });
    t.service.bufferingChanged(bob.ctx, true, "netflix:1");
    expect(t.service.getPublicState(owner.ctx.roomId)!.playback.playing).toBe(true);

    t.service.bufferingChanged(bob.ctx, false, "netflix:1");
    t.service.updateSettings(owner.ctx, { syncBuffering: true });
    t.service.bufferingChanged(bob.ctx, true, "netflix:1");
    expect(t.service.getPublicState(owner.ctx.roomId)!.playback.playing).toBe(false);
    t.clock.advance(31_000);
    t.service.sweep();
    expect(t.service.getPublicState(owner.ctx.roomId)!.playback.playing).toBe(true);
  });

  it("releases a hold when the buffering participant's extension disconnects", () => {
    const { t, owner } = netflixRoom();
    const ext = t.resume(owner.grant.roomId, owner.grant.sessionToken, "extension");
    t.service.playbackCommand(owner.ctx, {
      type: "media",
      commandId: createCommandId(),
      baseRevision: 0,
      mediaId: "netflix:1",
      title: null,
      positionSeconds: 0,
      playing: true,
    });
    t.service.bufferingChanged(ext.ctx, true, "netflix:1");
    expect(t.service.getPublicState(owner.ctx.roomId)!.playback.playing).toBe(false);
    t.service.detachSocket(ext.ctx.socketId);
    const state = t.service.getPublicState(owner.ctx.roomId)!;
    expect(state.playback.playing).toBe(true);
    expect(state.participants[0]?.playback.available).toBe(false);
  });

  it("pauses playback when switching away from Netflix mode", () => {
    const { t, owner } = netflixRoom();
    t.service.playbackCommand(owner.ctx, {
      type: "play",
      commandId: createCommandId(),
      baseRevision: 0,
      positionSeconds: 0,
    });
    t.service.changeMode(owner.ctx, "screen");
    expect(t.service.getPublicState(owner.ctx.roomId)!.playback.playing).toBe(false);
  });

  it("throttles readiness broadcasts", () => {
    const { t, bob } = netflixRoom();
    const report = { available: true, ready: true, mediaId: "netflix:1", title: null, driftMs: 10 };
    t.service.reportPlaybackStatus(bob.ctx, report);
    t.service.reportPlaybackStatus(bob.ctx, { ...report, driftMs: 20 });
    t.service.reportPlaybackStatus(bob.ctx, { ...report, driftMs: 30 });
    expect(t.sink.named("participant:ready")).toHaveLength(1);
    t.service.reportPlaybackStatus(bob.ctx, { ...report, ready: false });
    expect(t.sink.named("participant:ready")).toHaveLength(2);
  });
});

describe("calls", () => {
  const both = { audio: true, video: true };

  function callRoom(max = "4") {
    const t = createTestService({ ROOM_MAX_PARTICIPANTS: max, CALL_RECONNECT_GRACE_SECONDS: "20" });
    const owner = t.create();
    const bob = t.join(owner.grant.roomId);
    return { t, owner, bob, roomId: owner.grant.roomId };
  }

  it("starts a call with the first member and ends it with the last", () => {
    const { t, owner, bob, roomId } = callRoom();
    const started = t.service.joinCall(owner.ctx, { audio: true, video: false });
    expect(started.sessionId).toMatch(/^[A-Za-z0-9_-]{16}$/);
    expect(started.members).toEqual([
      expect.objectContaining({
        participantId: owner.ctx.participantId,
        audio: true,
        video: false,
      }),
    ]);
    const joined = t.service.joinCall(bob.ctx, both);
    expect(joined.sessionId).toBe(started.sessionId);
    expect(joined.members.map((m) => m.participantId)).toEqual([
      owner.ctx.participantId,
      bob.ctx.participantId,
    ]);
    expect(t.sink.named("call:state")).toHaveLength(2);

    t.service.leaveCall(owner.ctx);
    expect(t.service.getPublicState(roomId)!.call.sessionId).toBe(started.sessionId);
    t.service.leaveCall(bob.ctx);
    expect(t.service.getPublicState(roomId)!.call).toEqual({
      sessionId: null,
      members: [],
      startedAt: null,
      transport: "mesh",
    });
    // Leaving again is harmless; a new call gets a new session id.
    t.service.leaveCall(bob.ctx);
    expect(t.service.joinCall(bob.ctx, both).sessionId).not.toBe(started.sessionId);
  });

  it("is independent of the viewing mode", () => {
    const { t, owner, roomId } = callRoom();
    t.service.joinCall(owner.ctx, both);
    t.service.changeMode(owner.ctx, "netflix");
    t.service.changeMode(owner.ctx, "screen");
    expect(t.service.getPublicState(roomId)!.call.members).toHaveLength(1);
  });

  it("updates media flags and treats a repeated join as an update", () => {
    const { t, owner, bob, roomId } = callRoom();
    t.service.joinCall(owner.ctx, both);
    expectCode(() => t.service.updateCallMedia(bob.ctx, both), "NOT_IN_CALL");
    t.sink.clear();
    t.service.updateCallMedia(owner.ctx, { audio: false, video: true });
    expect(t.service.getPublicState(roomId)!.call.members[0]).toMatchObject({
      audio: false,
      video: true,
    });
    // No change, no broadcast.
    t.service.updateCallMedia(owner.ctx, { audio: false, video: true });
    t.service.joinCall(owner.ctx, { audio: false, video: true });
    expect(t.sink.named("call:state")).toHaveLength(1);
    t.service.joinCall(owner.ctx, { audio: true, video: true });
    expect(t.service.getPublicState(roomId)!.call.members).toHaveLength(1);
    expect(t.sink.named("call:state")).toHaveLength(2);
  });

  it("only lets web clients join and caps the call size", () => {
    const t = createTestService({ ROOM_PARTICIPANT_LIMIT: "16", ROOM_MAX_PARTICIPANTS: "16" });
    const owner = t.create();
    const ext = t.resume(owner.grant.roomId, owner.grant.sessionToken, "extension");
    expectCode(() => t.service.joinCall(ext.ctx, both), "FORBIDDEN");
    t.service.joinCall(owner.ctx, both);
    for (let i = 1; i < LIMITS.callMembersMax; i++) {
      t.service.joinCall(t.join(owner.grant.roomId, `P${i}`).ctx, both);
    }
    expectCode(() => t.service.joinCall(t.join(owner.grant.roomId, "Late").ctx, both), "CALL_FULL");
  });

  it("keeps a disconnected member's seat during the grace period", () => {
    const { t, owner, bob, roomId } = callRoom();
    t.service.joinCall(owner.ctx, both);
    t.service.joinCall(bob.ctx, both);
    t.service.detachSocket(bob.ctx.socketId);
    t.clock.advance(15_000);
    t.service.sweep();
    expect(t.service.getPublicState(roomId)!.call.members).toHaveLength(2);

    // Reconnected in time: reclaiming the seat cancels the grace period.
    const back = t.resume(roomId, bob.grant.sessionToken);
    t.service.joinCall(back.ctx, both);
    t.clock.advance(15_000);
    t.service.sweep();
    expect(t.service.getPublicState(roomId)!.call.members).toHaveLength(2);

    t.service.detachSocket(back.ctx.socketId);
    t.clock.advance(21_000);
    t.service.sweep();
    expect(t.service.getPublicState(roomId)!.call.members.map((m) => m.participantId)).toEqual([
      owner.ctx.participantId,
    ]);
  });

  it("ignores the extension disconnecting", () => {
    const { t, owner, roomId } = callRoom();
    const ext = t.resume(roomId, owner.grant.sessionToken, "extension");
    t.service.joinCall(owner.ctx, both);
    t.service.detachSocket(ext.ctx.socketId);
    t.clock.advance(60_000);
    t.service.sweep();
    expect(t.service.getPublicState(roomId)!.call.members).toHaveLength(1);
  });

  it("removes members who leave the room or are removed", () => {
    const { t, owner, bob, roomId } = callRoom();
    t.service.joinCall(owner.ctx, both);
    t.service.joinCall(bob.ctx, both);
    t.service.kickParticipant(owner.ctx, bob.ctx.participantId);
    expect(t.service.getPublicState(roomId)!.call.members).toHaveLength(1);
    t.service.leave(owner.ctx);
    expect(t.service.getPublicState(roomId)).toMatchObject({
      call: { sessionId: null, members: [] },
    });
  });

  it("routes call signaling only between web clients of call members", () => {
    const { t, owner, bob, roomId } = callRoom();
    const carol = t.join(roomId, "Carol");
    const call = t.service.joinCall(owner.ctx, both);
    t.service.joinCall(bob.ctx, both);
    const sessionId = call.sessionId!;
    const web = (ctx: { participantId: string }) => ({
      participantId: ctx.participantId,
      client: "web" as const,
    });

    expect(t.service.routeSignal(owner.ctx, sessionId, web(bob.ctx))).toEqual({
      socketId: bob.ctx.socketId,
      from: web(owner.ctx),
    });
    expect(t.service.routeSignal(bob.ctx, sessionId, web(owner.ctx)).socketId).toBe(
      owner.ctx.socketId,
    );
    // Not in the call, either way.
    expectCode(() => t.service.routeSignal(owner.ctx, sessionId, web(carol.ctx)), "FORBIDDEN");
    expectCode(() => t.service.routeSignal(carol.ctx, sessionId, web(owner.ctx)), "FORBIDDEN");
    // The extension takes no part in calls.
    const ext = t.resume(roomId, owner.grant.sessionToken, "extension");
    expectCode(() => t.service.routeSignal(ext.ctx, sessionId, web(bob.ctx)), "FORBIDDEN");
    expectCode(
      () => t.service.routeSignal(bob.ctx, sessionId, { ...web(owner.ctx), client: "extension" }),
      "FORBIDDEN",
    );
    expectCode(() => t.service.routeSignal(owner.ctx, sessionId, web(owner.ctx)), "INVALID_TARGET");

    // A screen share runs alongside with its own rules; an ended call's id is dead.
    const screen = t.service.startScreen(owner.ctx, {
      source: "tab",
      audio: true,
      quality: DEFAULT_QUALITY_SETTINGS,
    });
    expect(t.service.routeSignal(owner.ctx, screen.sessionId!, web(carol.ctx)).socketId).toBe(
      carol.ctx.socketId,
    );
    t.service.leaveCall(owner.ctx);
    t.service.leaveCall(bob.ctx);
    expectCode(
      () => t.service.routeSignal(bob.ctx, sessionId, web(owner.ctx)),
      "NO_ACTIVE_SESSION",
    );
  });
});

describe("calls on LiveKit", () => {
  const both = { audio: true, video: true };

  /** `null`: the server has no LiveKit. */
  function liveKitRoom(livekit: FakeLiveKit | null = new FakeLiveKit()) {
    const t = createTestService({ ROOM_MAX_PARTICIPANTS: "6" }, { livekit: livekit ?? undefined });
    const alice = t.create("Alice");
    const roomId = alice.grant.roomId;
    const bob = t.join(roomId, "Bob");
    const carol = t.join(roomId, "Carol");
    const call = () => t.service.getPublicState(roomId)!.call;
    return { t, livekit, alice, bob, carol, roomId, call };
  }

  it("stays peer to peer at every size without LiveKit", () => {
    const { t, alice, bob, carol, call } = liveKitRoom(null);
    for (const p of [alice, bob, carol]) t.service.joinCall(p.ctx, both);
    expect(call().transport).toBe("mesh");
    expectCode(() => t.service.liveKitAccess(alice.ctx), "LIVEKIT_UNAVAILABLE");
  });

  it("moves to LiveKit with the third member and back after the call shrinks for a while", () => {
    const { t, alice, bob, carol, call } = liveKitRoom();
    t.service.joinCall(alice.ctx, both);
    t.service.joinCall(bob.ctx, both);
    expect(call().transport).toBe("mesh");
    t.sink.clear();
    t.service.joinCall(carol.ctx, both);
    expect(call().transport).toBe("livekit");
    // Everyone learns it from the same broadcast that adds the third member.
    expect(t.sink.named("call:state").at(-1)!.payload).toMatchObject({
      call: { transport: "livekit" },
    });

    t.service.leaveCall(carol.ctx);
    expect(call().transport).toBe("livekit");
    t.clock.advance(CALL_SFU_RELEASE_DELAY_MS - 1);
    t.service.sweep();
    expect(call().transport).toBe("livekit");
    t.clock.advance(1);
    t.sink.clear();
    t.service.sweep();
    expect(call().transport).toBe("mesh");
    expect(t.sink.named("call:state")).toHaveLength(1);
    expect(t.sink.named("room:state")).toHaveLength(1);
  });

  it("stays on LiveKit when someone leaves and joins again within the delay", () => {
    const { t, alice, bob, carol, call } = liveKitRoom();
    for (const p of [alice, bob, carol]) t.service.joinCall(p.ctx, both);
    t.service.leaveCall(carol.ctx);
    t.clock.advance(CALL_SFU_RELEASE_DELAY_MS / 2);
    t.service.joinCall(carol.ctx, both);
    t.clock.advance(CALL_SFU_RELEASE_DELAY_MS);
    t.service.sweep();
    expect(call().transport).toBe("livekit");
  });

  it("starts each new call peer to peer", () => {
    const { t, alice, bob, carol, call } = liveKitRoom();
    for (const p of [alice, bob, carol]) t.service.joinCall(p.ctx, both);
    for (const p of [alice, bob, carol]) t.service.leaveCall(p.ctx);
    expect(call()).toMatchObject({ sessionId: null, transport: "mesh" });
    t.service.joinCall(alice.ctx, both);
    t.service.joinCall(bob.ctx, both);
    expect(call().transport).toBe("mesh");
  });

  it("gives LiveKit access only to members' web clients while the call is on LiveKit", () => {
    const { t, alice, bob, carol, roomId, call } = liveKitRoom();
    const dave = t.join(roomId, "Dave");
    t.service.joinCall(alice.ctx, both);
    t.service.joinCall(bob.ctx, both);
    expectCode(() => t.service.liveKitAccess(alice.ctx), "LIVEKIT_UNAVAILABLE");
    t.service.joinCall(carol.ctx, both);

    const access = t.service.liveKitAccess(alice.ctx);
    expect(access).toEqual({
      url: "wss://livekit.test",
      token: `token:${call().sessionId}:${alice.ctx.participantId}`,
      e2eeKey: null,
    });
    // Someone in the room but not in the call, and the extension, get nothing.
    expectCode(() => t.service.liveKitAccess(dave.ctx), "NOT_IN_CALL");
    const ext = t.resume(roomId, alice.grant.sessionToken, "extension");
    expectCode(() => t.service.liveKitAccess(ext.ctx), "NOT_IN_CALL");
  });

  it("shares one end-to-end encryption key per call, never in the public state", () => {
    const { t, alice, bob, carol, roomId } = liveKitRoom(new FakeLiveKit(true));
    for (const p of [alice, bob, carol]) t.service.joinCall(p.ctx, both);
    const key = t.service.liveKitAccess(alice.ctx).e2eeKey;
    expect(key).toMatch(/^[A-Za-z0-9_-]{43}$/);
    expect(t.service.liveKitAccess(bob.ctx).e2eeKey).toBe(key);
    expect(JSON.stringify(t.service.getPublicState(roomId))).not.toContain(key);
    expect(JSON.stringify(t.sink.events)).not.toContain(key);

    for (const p of [alice, bob, carol]) t.service.leaveCall(p.ctx);
    for (const p of [alice, bob, carol]) t.service.joinCall(p.ctx, both);
    expect(t.service.liveKitAccess(alice.ctx).e2eeKey).not.toBe(key);
  });

  it("removes people from LiveKit when they leave the call, the room, or lose their seat", () => {
    const { t, livekit, alice, bob, carol, roomId, call } = liveKitRoom();
    const dave = t.join(roomId, "Dave");
    for (const p of [alice, bob, carol, dave]) t.service.joinCall(p.ctx, both);
    const sessionId = call().sessionId!;
    for (const p of [alice, bob, carol, dave]) t.service.liveKitAccess(p.ctx);

    t.service.leaveCall(bob.ctx);
    t.service.kickParticipant(alice.ctx, carol.ctx.participantId);
    t.service.detachSocket(dave.ctx.socketId);
    t.clock.advance(60_000);
    t.service.sweep();
    expect(livekit!.removed).toEqual([
      { callSessionId: sessionId, participantId: bob.ctx.participantId },
      { callSessionId: sessionId, participantId: carol.ctx.participantId },
      { callSessionId: sessionId, participantId: dave.ctx.participantId },
    ]);
    // Never connected to LiveKit: nothing to remove.
    const erin = t.join(roomId, "Erin");
    t.service.joinCall(erin.ctx, both);
    t.service.leaveCall(erin.ctx);
    expect(livekit!.removed).toHaveLength(3);
  });
});

describe("chat", () => {
  function chatRoom() {
    const t = createTestService({ ROOM_MAX_PARTICIPANTS: "3" });
    const alice = t.create("Alice");
    const bob = t.join(alice.grant.roomId, "Bob");
    return { t, alice, bob, roomId: alice.grant.roomId };
  }

  it("broadcasts a message to the room and remembers it", () => {
    const { t, alice, bob } = chatRoom();
    t.clock.advance(1_000);
    t.sink.clear();
    const message = t.service.sendChat(alice.ctx, "Hello!");
    expect(message).toEqual({
      id: expect.stringMatching(/^[A-Za-z0-9_-]{12}$/),
      participantId: alice.ctx.participantId,
      displayName: "Alice",
      text: "Hello!",
      sentAt: t.clock.now(),
    });
    expect(t.sink.events).toEqual([
      { target: `room:${alice.ctx.roomId}`, event: "chat:message", payload: { message } },
    ]);
    // Chat does not touch the room state.
    expect(t.sink.named("room:state")).toHaveLength(0);
    expect(t.service.chatHistory(bob.ctx).messages).toEqual([message]);
  });

  it("keeps the most recent messages only", () => {
    const { t, alice, bob } = chatRoom();
    for (let i = 0; i < LIMITS.chatHistoryMax + 5; i++) t.service.sendChat(alice.ctx, `#${i}`);
    const { messages } = t.service.chatHistory(bob.ctx);
    expect(messages).toHaveLength(LIMITS.chatHistoryMax);
    expect(messages[0]!.text).toBe("#5");
    expect(messages.at(-1)!.text).toBe(`#${LIMITS.chatHistoryMax + 4}`);
  });

  it("keeps a sender's name as it was, after they rename or leave", () => {
    const { t, alice, bob } = chatRoom();
    t.service.sendChat(bob.ctx, "brb");
    t.service.updateParticipant(bob.ctx, "Robert");
    t.service.leave(bob.ctx);
    expect(t.service.chatHistory(alice.ctx).messages[0]).toMatchObject({
      displayName: "Bob",
      text: "brb",
    });
  });

  it("is only for people in the room, and ends with it", () => {
    const { t, alice, bob, roomId } = chatRoom();
    t.service.sendChat(alice.ctx, "hi");
    t.service.leave(bob.ctx);
    expectCode(() => t.service.sendChat(bob.ctx, "still here?"), "UNAUTHORIZED");
    expectCode(() => t.service.chatHistory(bob.ctx), "UNAUTHORIZED");
    t.service.leave(alice.ctx);
    t.clock.advance(t.config.rooms.expirationMs);
    t.service.sweep();
    expect(t.repository.get(roomId)).toBeUndefined();
  });
});
