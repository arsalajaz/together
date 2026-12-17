import { AppError } from "@vibe/shared";
import { TypedEmitter, type VibeClient } from "@vibe/socket-client";
import { afterEach, beforeEach, describe, it, expect, vi } from "vitest";
import { CallSession } from "../src";

describe("rejoining a call", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal(
      "MediaStream",
      class {
        getVideoTracks() {
          return [];
        }
        getAudioTracks() {
          return [];
        }
      },
    );
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  async function setup() {
    const call = {
      sessionId: "session",
      members: [{ participantId: "me", audio: false, video: false }],
      transport: "mesh",
    };
    const events = new TypedEmitter<{ resumed: void; status: string }>();
    const join = vi.fn(async () => call);
    const client = {
      socket: { connected: true },
      participantId: "me",
      room: { call },
      onServer: () => () => {},
      on: events.on.bind(events),
      request: async (event: string) => {
        if (event === "call:join") return join();
        if (event === "webrtc:ice-servers") return { iceServers: [], expiresAt: null };
        return null;
      },
    } as unknown as VibeClient;
    const session = new CallSession({ client, stream: new MediaStream() });
    const ended = vi.fn();
    session.events.on("ended", ended);
    await session.start();
    events.emit("status", "reconnecting");
    return { join, session, events, ended };
  }

  it("keeps a call alive if the join acknowledgement is lost and retries with backoff", async () => {
    const { join, events, session, ended } = await setup();
    join
      .mockRejectedValueOnce(new AppError("TIMEOUT"))
      .mockRejectedValueOnce(new AppError("RATE_LIMITED"));
    events.emit("resumed", undefined);
    await vi.advanceTimersByTimeAsync(499);
    expect(join).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(1000);
    expect(join).toHaveBeenCalledTimes(3);
    await vi.advanceTimersByTimeAsync(1);
    expect(join).toHaveBeenCalledTimes(4);
    expect(ended).not.toHaveBeenCalled();
    await session.stop();
    expect(vi.getTimerCount()).toBe(0);
  });
  it("honors rejection and never reclaims a seat after leaving", async () => {
    const { join, events, ended } = await setup();
    join.mockRejectedValueOnce(new AppError("CALL_FULL"));
    events.emit("resumed", undefined);
    await vi.advanceTimersByTimeAsync(10000);
    expect(ended).toHaveBeenCalledWith("server");
    expect(join).toHaveBeenCalledTimes(2);
    const next = await setup();
    next.join.mockRejectedValueOnce(new AppError("TIMEOUT"));
    next.events.emit("resumed", undefined);
    await vi.advanceTimersByTimeAsync(10);
    await next.session.stop();
    await vi.advanceTimersByTimeAsync(10000);
    expect(next.join).toHaveBeenCalledTimes(2);
  });
});
