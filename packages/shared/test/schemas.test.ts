import { describe, expect, it } from "vitest";
import {
  IDLE_CALL_STATE,
  LIMITS,
  QUALITY_PRESETS,
  callMediaRequestSchema,
  callStateSchema,
  chatMessageSchema,
  chatSendRequestSchema,
  createCommandId,
  createRoomRequestSchema,
  displayNameSchema,
  effectiveMaxBitrateKbps,
  iceCandidateRequestSchema,
  mediaIdSchema,
  mediaUrlFor,
  offerRequestSchema,
  randomBase64Url,
  resumeRoomRequestSchema,
  roomIdSchema,
  roomSettingsPatchSchema,
  seekRequestSchema,
  pairingRedeemRequestSchema,
} from "../src";
import { pageEnvelopeSchema } from "../src/extension-protocol";

describe("identifiers", () => {
  it("generates room-id-compatible random ids", () => {
    const id = randomBase64Url(16);
    expect(id).toHaveLength(22);
    expect(roomIdSchema.safeParse(id).success).toBe(true);
    expect(new Set(Array.from({ length: 100 }, () => randomBase64Url(16))).size).toBe(100);
  });

  it("generates valid command ids", () => {
    expect(
      seekRequestSchema.safeParse({
        commandId: createCommandId(),
        baseRevision: 0,
        positionSeconds: 1,
      }).success,
    ).toBe(true);
  });
});

describe("validation", () => {
  it("trims and bounds display names", () => {
    expect(displayNameSchema.parse("  Alice  ")).toBe("Alice");
    expect(displayNameSchema.safeParse("").success).toBe(false);
    expect(displayNameSchema.safeParse("x".repeat(33)).success).toBe(false);
    expect(displayNameSchema.safeParse("evil‮name").success).toBe(false);
    expect(displayNameSchema.safeParse("bell\u0007").success).toBe(false);
  });

  it("rejects unknown client kinds and bad room ids", () => {
    expect(createRoomRequestSchema.safeParse({ displayName: "A", client: "bot" }).success).toBe(
      false,
    );
    expect(roomIdSchema.safeParse("short").success).toBe(false);
    expect(roomIdSchema.safeParse("../../../../etc/passwd!!").success).toBe(false);
  });

  it("defaults resume exclusivity to false", () => {
    const parsed = resumeRoomRequestSchema.parse({
      roomId: randomBase64Url(16),
      sessionToken: "x".repeat(40),
      client: "web",
    });
    expect(parsed.exclusive).toBe(false);
  });

  it("validates media ids and builds canonical Netflix URLs", () => {
    expect(mediaIdSchema.safeParse("netflix:81234567").success).toBe(true);
    expect(mediaIdSchema.safeParse("html5:demo-1").success).toBe(true);
    expect(mediaIdSchema.safeParse("netflix:abc").success).toBe(false);
    expect(mediaIdSchema.safeParse("javascript:alert(1)").success).toBe(false);
    expect(mediaUrlFor("netflix:81234567")).toBe("https://www.netflix.com/watch/81234567");
    expect(mediaUrlFor("html5:demo")).toBeNull();
  });

  it("rejects unknown settings keys (owner cannot set lock via settings)", () => {
    expect(roomSettingsPatchSchema.safeParse({ autoSync: false }).success).toBe(true);
    expect(roomSettingsPatchSchema.safeParse({ locked: true }).success).toBe(false);
    expect(roomSettingsPatchSchema.safeParse({ maxParticipants: 1 }).success).toBe(false);
  });

  it("bounds signaling payload sizes", () => {
    const to = { participantId: randomBase64Url(12), client: "web" };
    const sessionId = randomBase64Url(12);
    const connectionId = "conn-0001";
    expect(
      offerRequestSchema.safeParse({
        sessionId,
        connectionId,
        to,
        description: { type: "offer", sdp: "v=0" },
      }).success,
    ).toBe(true);
    expect(
      offerRequestSchema.safeParse({
        sessionId,
        connectionId,
        to,
        description: { type: "answer", sdp: "v=0" },
      }).success,
    ).toBe(false);
    expect(
      offerRequestSchema.safeParse({
        sessionId,
        connectionId,
        to,
        description: { type: "offer", sdp: "x".repeat(60_000) },
      }).success,
    ).toBe(false);
    expect(
      iceCandidateRequestSchema.safeParse({ sessionId, connectionId, to, candidate: null }).success,
    ).toBe(true);
  });

  it("validates extension bridge envelopes", () => {
    expect(
      pageEnvelopeSchema.safeParse({
        source: "vibe:page",
        requestId: "1",
        request: { type: "ping" },
      }).success,
    ).toBe(true);
    expect(
      pageEnvelopeSchema.safeParse({
        source: "vibe:page",
        requestId: "1",
        request: { type: "eval", code: "" },
      }).success,
    ).toBe(false);
  });
});

describe("pairing codes", () => {
  it("are read however they were typed", () => {
    for (const typed of [
      "7Q4M01KX",
      "7q4m-01kx",
      " 7Q4M 01KX ",
      "7Q4M–O1KX",
      "7q4m-oikx",
      "7Q4MOLKX",
    ])
      expect(pairingRedeemRequestSchema.parse({ code: typed }).code).toBe("7Q4M01KX");
  });

  it("have to be complete, and made of what codes are made of", () => {
    for (const typed of ["", "7Q4M", "7Q4M-01KX-9", "7Q4M01K!", "7Q4M01KU", "7".repeat(1000)])
      expect(pairingRedeemRequestSchema.safeParse({ code: typed }).success).toBe(false);
  });
});

describe("quality presets", () => {
  it("contains the nine specified presets with increasing bitrate", () => {
    expect(QUALITY_PRESETS).toHaveLength(9);
    const bitrates = QUALITY_PRESETS.map((p) => p.maxBitrateKbps);
    expect([...bitrates].sort((a, b) => a - b)).toEqual(bitrates);
  });

  it("applies the user bitrate cap", () => {
    expect(
      effectiveMaxBitrateKbps({
        presetId: "1080p60",
        priority: "balanced",
        maxBitrateKbps: null,
        codec: "auto",
      }),
    ).toBe(8_000);
    expect(
      effectiveMaxBitrateKbps({
        presetId: "1080p60",
        priority: "balanced",
        maxBitrateKbps: 3_000,
        codec: "auto",
      }),
    ).toBe(3_000);
  });
});

describe("calls", () => {
  it("validates media flags and the call state", () => {
    expect(callMediaRequestSchema.safeParse({ audio: true, video: false }).success).toBe(true);
    expect(callMediaRequestSchema.safeParse({ audio: "yes", video: false }).success).toBe(false);
    expect(callStateSchema.parse(IDLE_CALL_STATE)).toEqual(IDLE_CALL_STATE);
    const member = (i: number) => ({
      participantId: `participant${String(i).padStart(5, "0")}`,
      audio: true,
      video: true,
      joinedAt: 1,
    });
    const full = {
      sessionId: "AAAAAAAAAAAAAAAA",
      startedAt: 1,
      members: Array.from({ length: LIMITS.callMembersMax }, (_, i) => member(i)),
      transport: "livekit",
    };
    expect(callStateSchema.safeParse(full).success).toBe(true);
    expect(
      callStateSchema.safeParse({ ...full, members: [...full.members, member(99)] }).success,
    ).toBe(false);
    expect(IDLE_CALL_STATE.transport).toBe("mesh");
    expect(callStateSchema.safeParse({ ...full, transport: "sfu" }).success).toBe(false);
    const { transport: _transport, ...withoutTransport } = full;
    expect(callStateSchema.safeParse(withoutTransport).success).toBe(false);
  });
});

describe("chat", () => {
  const send = (text: unknown) => chatSendRequestSchema.safeParse({ text });

  it("accepts one line of text, trimmed, up to the limit", () => {
    expect(send("  Popcorn’s ready 🍿  ")).toEqual({
      success: true,
      data: { text: "Popcorn’s ready 🍿" },
    });
    expect(send("x".repeat(LIMITS.chatMessageMaxLength)).success).toBe(true);
    expect(send("x".repeat(LIMITS.chatMessageMaxLength + 1)).success).toBe(false);
  });

  it("refuses empty messages, line breaks, control and bidirectional-override characters", () => {
    for (const text of [
      "",
      "   ",
      "two\nlines",
      "tab\there",
      "bell\u0007",
      "\u202Egnp.exe",
      "a\u2066b",
      42,
    ]) {
      expect(send(text).success).toBe(false);
    }
  });

  it("describes a stored message", () => {
    const message = {
      id: "AAAAAAAAAAAA",
      participantId: "participant00001",
      displayName: "Alice",
      text: "Hi",
      sentAt: 1,
    };
    expect(chatMessageSchema.safeParse(message).success).toBe(true);
    expect(chatMessageSchema.safeParse({ ...message, id: "short" }).success).toBe(false);
  });
});
