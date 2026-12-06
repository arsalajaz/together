import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { initialPlaybackState, mediaUrlFor, type PlaybackState } from "../src";
import {
  SyncController,
  type CommandOutcome,
  type PlaybackCommand,
  type PlayerEvent,
  type PlayerEventListener,
  type SyncTransport,
  type VideoPlayerAdapter,
} from "../src/playback";

/** Simulated player whose clock follows (fake) Date.now(). Events are dispatched async like the DOM. */
class FakePlayer implements VideoPlayerAdapter {
  mediaId: string | null = "html5:a";
  available = true;
  paused = true;
  rate = 1;
  buffering = false;
  private baseTime = 0;
  private baseAt = Date.now();
  private listeners = new Set<PlayerEventListener>();
  ops: string[] = [];

  constructor(readonly midDriftStrategy: "rate" | "seek" | "ignore" = "rate") {}

  async initialize() {}
  destroy() {}
  isAvailable() {
    return this.available;
  }
  getMediaId() {
    return this.mediaId;
  }
  getTitle() {
    return null;
  }
  getCurrentTime() {
    return this.paused || this.buffering
      ? this.baseTime
      : this.baseTime + ((Date.now() - this.baseAt) / 1000) * this.rate;
  }
  getDuration() {
    return 3_600;
  }
  getPlaybackRate() {
    return this.rate;
  }
  isPaused() {
    return this.paused;
  }
  isBuffering() {
    return this.buffering;
  }
  private anchor(time = this.getCurrentTime()) {
    this.baseTime = time;
    this.baseAt = Date.now();
  }
  async play() {
    this.ops.push("play");
    this.doPlay();
  }
  async pause() {
    this.ops.push("pause");
    this.doPause();
  }
  async seek(time: number) {
    this.ops.push(`seek:${time.toFixed(2)}`);
    this.doSeek(time);
  }
  async setPlaybackRate(rate: number) {
    this.ops.push(`rate:${rate}`);
    this.anchor();
    this.rate = rate;
    this.dispatch({ type: "ratechange", rate });
  }
  subscribe(listener: PlayerEventListener) {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  // Simulated user / player actions.
  doPlay() {
    if (!this.paused) return;
    this.anchor();
    this.paused = false;
    this.dispatch({ type: "play" });
  }
  doPause() {
    if (this.paused) return;
    this.anchor();
    this.paused = true;
    this.dispatch({ type: "pause" });
  }
  doSeek(time: number) {
    this.anchor(time);
    this.dispatch({ type: "seeked", time });
  }
  /** Shift the local clock (simulates drift without any event). */
  skew(seconds: number) {
    this.anchor(this.getCurrentTime() + seconds);
  }
  setBuffering(buffering: boolean) {
    this.anchor();
    this.buffering = buffering;
    this.dispatch({ type: "buffering", buffering });
  }
  navigate(mediaId: string) {
    this.mediaId = mediaId;
    this.anchor(0);
    this.dispatch({ type: "media", mediaId, title: null });
  }
  private dispatch(event: PlayerEvent) {
    queueMicrotask(() => this.listeners.forEach((l) => l(event)));
  }
}

/** In-memory authoritative room implementing the server's revision rules. */
class FakeRoom {
  state: PlaybackState = { ...initialPlaybackState(Date.now()), mediaId: "html5:a" };
  commands: PlaybackCommand[] = [];
  buffering: Array<{ id: string; buffering: boolean }> = [];
  private subscribers = new Map<string, SyncController>();

  join(id: string, controller: SyncController) {
    this.subscribers.set(id, controller);
    controller.applyRemoteState(this.state);
  }

  transport(id: string): SyncTransport {
    return {
      sendCommand: async (command) => this.handle(id, command),
      reportStatus: () => undefined,
      reportBuffering: (buffering) => this.buffering.push({ id, buffering }),
      serverNow: () => Date.now(),
    };
  }

  private handle(id: string, command: PlaybackCommand): CommandOutcome {
    this.commands.push(command);
    if (command.baseRevision !== this.state.revision) {
      return { ok: false, code: "STALE_REVISION", state: this.state };
    }
    const now = Date.now();
    const position =
      "positionSeconds" in command ? command.positionSeconds : this.state.positionSeconds; // simplified for rate
    const next: PlaybackState = {
      ...this.state,
      updatedAt: now,
      revision: this.state.revision + 1,
      updatedBy: id,
      commandId: command.commandId,
      positionSeconds: position,
    };
    if (command.type === "play") next.playing = true;
    if (command.type === "pause") next.playing = false;
    if (command.type === "rate") next.playbackRate = command.playbackRate;
    if (command.type === "media") {
      next.mediaId = command.mediaId;
      next.mediaUrl = mediaUrlFor(command.mediaId);
      next.playing = command.playing;
    }
    this.state = next;
    // Broadcast asynchronously, like a socket.
    setTimeout(() => this.subscribers.forEach((c) => c.applyRemoteState(next)), 20);
    return { ok: true, state: next };
  }
}

async function setup(
  options: { strategy?: "rate" | "seek" | "ignore"; canControlB?: () => boolean } = {},
) {
  const room = new FakeRoom();
  const playerA = new FakePlayer(options.strategy);
  const playerB = new FakePlayer(options.strategy);
  const navigations: string[] = [];
  const a = new SyncController({
    adapter: playerA,
    transport: room.transport("A"),
    initSettleMs: 0,
  });
  const b = new SyncController({
    adapter: playerB,
    transport: room.transport("B"),
    initSettleMs: 0,
    canControl: options.canControlB,
    navigate: (mediaId) => {
      navigations.push(mediaId);
      playerB.navigate(mediaId);
    },
  });
  a.start();
  b.start();
  room.join("A", a);
  room.join("B", b);
  // Let the initial state be applied before simulating user actions.
  await vi.advanceTimersByTimeAsync(100);
  return { room, playerA, playerB, a, b, navigations };
}

describe("SyncController", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(1_000_000);
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("propagates play without echoing the remote change back", async () => {
    const { room, playerA, playerB } = await setup();
    await vi.advanceTimersByTimeAsync(100);

    playerA.doPlay();
    await vi.advanceTimersByTimeAsync(3_000);

    expect(playerB.paused).toBe(false);
    expect(room.commands.map((c) => c.type)).toEqual(["play"]);
    expect(Math.abs(playerA.getCurrentTime() - playerB.getCurrentTime())).toBeLessThan(0.25);
  });

  it("propagates pause and seek; applying them produces no further commands", async () => {
    const { room, playerA, playerB } = await setup();
    playerA.doPlay();
    await vi.advanceTimersByTimeAsync(2_000);
    playerA.doSeek(120);
    await vi.advanceTimersByTimeAsync(1_000);
    playerA.doPause();
    await vi.advanceTimersByTimeAsync(5_000);

    expect(room.commands.map((c) => c.type)).toEqual(["play", "seek", "pause"]);
    expect(playerB.paused).toBe(true);
    expect(Math.abs(playerB.getCurrentTime() - playerA.getCurrentTime())).toBeLessThan(0.25);
    expect(playerB.getCurrentTime()).toBeGreaterThan(120);
  });

  it("is idempotent for repeated states", async () => {
    const { room, b, playerB } = await setup();
    await vi.advanceTimersByTimeAsync(100);
    const opsBefore = playerB.ops.length;
    b.applyRemoteState(room.state);
    b.applyRemoteState(room.state);
    await vi.advanceTimersByTimeAsync(2_000);
    expect(playerB.ops.length).toBe(opsBefore);
  });

  it("rejects stale revisions and converges after concurrent commands", async () => {
    const { room, playerA, playerB } = await setup();
    await vi.advanceTimersByTimeAsync(100);
    // Both act on revision 0 at the same moment.
    playerA.doSeek(50);
    playerB.doSeek(300);
    await vi.advanceTimersByTimeAsync(3_000);

    expect(room.state.revision).toBe(1);
    expect(Math.abs(playerA.getCurrentTime() - playerB.getCurrentTime())).toBeLessThan(0.3);
    // The loser did not retry its command in a loop.
    expect(room.commands.length).toBe(2);
  });

  it("ignores states older than the one already applied", async () => {
    const { b, room, playerB } = await setup();
    const old = { ...room.state };
    playerB.doPlay();
    await vi.advanceTimersByTimeAsync(1_000);
    const ops = playerB.ops.length;
    b.applyRemoteState(old);
    await vi.advanceTimersByTimeAsync(1_000);
    expect(playerB.ops.length).toBe(ops);
    expect(b.getState()?.revision).toBe(room.state.revision);
  });

  it("corrects mid-range drift with playback rate and restores it", async () => {
    const { playerA, playerB, room } = await setup({ strategy: "rate" });
    playerA.doPlay();
    await vi.advanceTimersByTimeAsync(2_000);
    playerB.skew(0.6); // 600 ms ahead, no event
    await vi.advanceTimersByTimeAsync(2_500);
    expect(playerB.rate).toBeCloseTo(0.95);
    await vi.advanceTimersByTimeAsync(20_000);
    expect(playerB.rate).toBe(1);
    expect(Math.abs(playerB.getCurrentTime() - playerA.getCurrentTime())).toBeLessThan(0.25);
    expect(room.commands.map((c) => c.type)).toEqual(["play"]);
  });

  it("seeks when drift exceeds one second, without sending commands", async () => {
    const { playerA, playerB, room } = await setup();
    playerA.doPlay();
    await vi.advanceTimersByTimeAsync(2_000);
    playerB.skew(-3);
    await vi.advanceTimersByTimeAsync(2_500);
    expect(Math.abs(playerB.getCurrentTime() - playerA.getCurrentTime())).toBeLessThan(0.25);
    expect(playerB.ops.some((op) => op.startsWith("seek:"))).toBe(true);
    expect(room.commands.map((c) => c.type)).toEqual(["play"]);
  });

  it("uses controlled seeks for persistent mid drift on players without rate control", async () => {
    const { playerA, playerB } = await setup({ strategy: "seek" });
    playerA.doPlay();
    await vi.advanceTimersByTimeAsync(2_000);
    playerB.skew(0.5);
    await vi.advanceTimersByTimeAsync(1_500);
    expect(playerB.ops.filter((op) => op.startsWith("seek:"))).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(5_000);
    expect(playerB.ops.filter((op) => op.startsWith("seek:")).length).toBeGreaterThanOrEqual(1);
    expect(playerB.rate).toBe(1);
  });

  it("reverts local actions when only the host may control playback", async () => {
    const { room, playerB } = await setup({ canControlB: () => false });
    await vi.advanceTimersByTimeAsync(100);
    playerB.doPlay();
    await vi.advanceTimersByTimeAsync(2_000);
    expect(room.commands).toHaveLength(0);
    expect(playerB.paused).toBe(true);
  });

  it("reports only sustained buffering", async () => {
    const { room, playerB } = await setup();
    playerB.setBuffering(true);
    await vi.advanceTimersByTimeAsync(500);
    playerB.setBuffering(false);
    await vi.advanceTimersByTimeAsync(3_000);
    expect(room.buffering).toHaveLength(0);

    playerB.setBuffering(true);
    await vi.advanceTimersByTimeAsync(2_000);
    playerB.setBuffering(false);
    await vi.advanceTimersByTimeAsync(100);
    expect(room.buffering).toEqual([
      { id: "B", buffering: true },
      { id: "B", buffering: false },
    ]);
  });

  it("proposes locally opened media and navigates other participants to it", async () => {
    const { room, playerA, playerB, navigations } = await setup();
    await vi.advanceTimersByTimeAsync(100);
    playerA.navigate("html5:b");
    await vi.advanceTimersByTimeAsync(3_000);
    expect(room.state.mediaId).toBe("html5:b");
    expect(navigations).toEqual(["html5:b"]);
    expect(playerB.mediaId).toBe("html5:b");
    expect(room.commands.map((c) => c.type)).toEqual(["media"]);
  });

  it("offers already-loaded media to a room without media", async () => {
    const room = new FakeRoom();
    room.state = { ...room.state, mediaId: null, mediaUrl: null };
    // The player finished loading before the controller subscribed: no media/availability events follow.
    const player = new FakePlayer();
    const controller = new SyncController({
      adapter: player,
      transport: room.transport("A"),
      initSettleMs: 0,
    });
    controller.start();
    room.join("A", controller);
    await vi.advanceTimersByTimeAsync(200);
    expect(room.commands.map((c) => c.type)).toEqual(["media"]);
    expect(room.state.mediaId).toBe("html5:a");
    expect(controller.getStatus().phase).toBe("synced");
  });
});
