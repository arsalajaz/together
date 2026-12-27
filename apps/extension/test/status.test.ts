import {
  IDLE_CALL_STATE,
  IDLE_SCREEN_STATE,
  initialPlaybackState,
  type RoomState,
} from "@vibe/shared";
import { describe, expect, it } from "vitest";
import {
  EMPTY_OFFSCREEN_STATE,
  backgroundRequestSchema,
  readEnvelope,
  type OffscreenState,
} from "@/lib/messages";
import { netflixContextFor, toExtensionStatus } from "@/lib/status";

const room: RoomState = {
  id: "AAAAAAAAAAAAAAAAAAAAAA",
  ownerId: "owner00000000000",
  mode: "netflix",
  participants: [],
  screen: IDLE_SCREEN_STATE,
  call: IDLE_CALL_STATE,
  playback: initialPlaybackState(1),
  settings: {
    maxParticipants: 2,
    locked: false,
    hostOnlyControls: false,
    syncBuffering: true,
    autoSync: true,
  },
  participantLimit: 8,
  createdAt: 1,
  expiresAt: null,
  revision: 1,
  serverTime: 1,
};

const connected: OffscreenState = {
  ...EMPTY_OFFSCREEN_STATE,
  connection: "connected",
  roomId: room.id,
  participantId: "guest00000000000",
  room,
};

describe("netflix context", () => {
  it("activates sync only for the room's Netflix tab while connected in Netflix mode", () => {
    expect(netflixContextFor(connected, true).active).toBe(true);
    expect(netflixContextFor(connected, false).active).toBe(false);
    expect(netflixContextFor({ ...connected, connection: "connecting" }, true).active).toBe(false);
    expect(
      netflixContextFor({ ...connected, room: { ...room, mode: "screen" } }, true).active,
    ).toBe(false);
  });

  it("applies host-only controls", () => {
    const hostOnly = {
      ...connected,
      room: { ...room, settings: { ...room.settings, hostOnlyControls: true } },
    };
    expect(netflixContextFor(hostOnly, true).canControl).toBe(false);
    expect(netflixContextFor({ ...hostOnly, participantId: room.ownerId }, true).canControl).toBe(
      true,
    );
  });
});

describe("extension status", () => {
  it("summarizes the session without secrets", () => {
    const status = toExtensionStatus(
      "1.0.0",
      connected,
      { available: true, mediaId: "netflix:1", title: "T", sync: null },
      true,
    );
    expect(status).toMatchObject({
      connection: "connected",
      roomId: room.id,
      mode: "netflix",
      netflix: { tabOpen: true, available: true },
    });
    expect(JSON.stringify(status)).not.toMatch(/token/i);
  });

  it("does not tell a web page about somebody else's room", () => {
    const netflix = { available: true, mediaId: "netflix:1", title: "T", sync: null };
    const status = toExtensionStatus("1.0.0", { ...connected, paired: true }, netflix, true);
    expect(status).toMatchObject({ connection: "disconnected", roomId: null, mode: null });
    expect(status.netflix).toMatchObject({ available: false, mediaId: null, title: null });
    expect(status.sharing).toBe(false);
  });
});

describe("message validation", () => {
  it("reads a pairing code as it was typed", () => {
    const typed = { to: "background", message: { type: "popup:pair", code: "7q4m-o1kx" } };
    expect(readEnvelope(typed, "background", backgroundRequestSchema)).toEqual({
      type: "popup:pair",
      code: "7Q4M01KX",
    });
    const incomplete = { to: "background", message: { type: "popup:pair", code: "7q4m" } };
    expect(readEnvelope(incomplete, "background", backgroundRequestSchema)).toBeNull();
  });

  it("accepts only well-formed messages for the right receiver", () => {
    const ok = { to: "background", message: { type: "popup:resync" } };
    expect(readEnvelope(ok, "background", backgroundRequestSchema)).toEqual({
      type: "popup:resync",
    });
    expect(readEnvelope(ok, "offscreen", backgroundRequestSchema)).toBeNull();
    expect(
      readEnvelope(
        {
          to: "background",
          message: { type: "popup:join-room", roomId: "short", displayName: "x" },
        },
        "background",
        backgroundRequestSchema,
      ),
    ).toBeNull();
    expect(
      readEnvelope(
        { to: "background", message: { type: "unknown" } },
        "background",
        backgroundRequestSchema,
      ),
    ).toBeNull();
    expect(readEnvelope(null, "background", backgroundRequestSchema)).toBeNull();
  });
});
