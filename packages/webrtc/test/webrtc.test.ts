import { DEFAULT_QUALITY_SETTINGS } from "@vibe/shared";
import { describe, expect, it } from "vitest";
import {
  applyVideoSenderQuality,
  callUploadKbps,
  callVideoEncoding,
  classifyConnection,
  enableOpusStereo,
  initialVideoEncoding,
  isCallOfferer,
  orderCodecs,
  pickCallRoute,
  planVideoEncoding,
  presenterUploadKbps,
  StatsParser,
  supportedVideoCodecs,
} from "../src";

const SDP = [
  "v=0",
  "m=audio 9 UDP/TLS/RTP/SAVPF 111 63",
  "a=rtpmap:111 opus/48000/2",
  "a=fmtp:111 minptime=10;useinbandfec=1",
  "a=rtpmap:63 red/48000/2",
  "",
].join("\r\n");

describe("enableOpusStereo", () => {
  it("adds stereo parameters to the existing opus fmtp line", () => {
    const out = enableOpusStereo(SDP);
    expect(out).toContain(
      "a=fmtp:111 minptime=10;useinbandfec=1;stereo=1;sprop-stereo=1;maxaveragebitrate=256000",
    );
  });

  it("is idempotent", () => {
    expect(enableOpusStereo(enableOpusStereo(SDP))).toBe(enableOpusStereo(SDP));
  });

  it("adds an fmtp line when missing and leaves SDP without opus untouched", () => {
    const noFmtp = SDP.replace("a=fmtp:111 minptime=10;useinbandfec=1\r\n", "");
    expect(enableOpusStereo(noFmtp)).toMatch(
      /a=rtpmap:111 opus\/48000\/2\r\na=fmtp:111 stereo=1;sprop-stereo=1/,
    );
    const video = "v=0\r\nm=video 9 UDP/TLS/RTP/SAVPF 96\r\na=rtpmap:96 VP8/90000\r\n";
    expect(enableOpusStereo(video)).toBe(video);
  });
});

describe("codecs", () => {
  const caps = [
    { mimeType: "video/VP8" },
    { mimeType: "video/rtx" },
    { mimeType: "video/VP9", sdpFmtpLine: "profile-id=0" },
    { mimeType: "video/H264", sdpFmtpLine: "profile-level-id=42e01f" },
    { mimeType: "video/red" },
    { mimeType: "video/AV1" },
  ];

  it("lists supported codec families", () => {
    expect(supportedVideoCodecs(caps)).toEqual(["h264", "vp8", "vp9", "av1"]);
    expect(supportedVideoCodecs([{ mimeType: "video/VP8" }])).toEqual(["vp8"]);
  });

  it("orders preferred codecs first but keeps every codec for fallback", () => {
    const ordered = orderCodecs(caps, ["h264"]).map((c) => c.mimeType);
    expect(ordered[0]).toBe("video/H264");
    expect(ordered).toHaveLength(caps.length);
    expect(ordered.slice(-2)).toEqual(["video/rtx", "video/red"]);
  });
});

describe("encoding plan", () => {
  it("uses preset bitrate and frame rate and downscales larger captures", () => {
    const plan = planVideoEncoding(
      { ...DEFAULT_QUALITY_SETTINGS, presetId: "1080p60" },
      { width: 3840, height: 2160 },
    );
    expect(plan).toEqual({
      maxBitrate: 8_000_000,
      maxFramerate: 60,
      scaleResolutionDownBy: 2,
      degradationPreference: "balanced",
    });
  });

  it("never upscales and maps priorities to degradation preferences", () => {
    expect(
      planVideoEncoding(
        { ...DEFAULT_QUALITY_SETTINGS, presetId: "1440p30", priority: "clarity" },
        { width: 1280, height: 720 },
      ),
    ).toMatchObject({
      scaleResolutionDownBy: 1,
      degradationPreference: "maintain-resolution",
    });
    expect(
      planVideoEncoding({ ...DEFAULT_QUALITY_SETTINGS, priority: "motion" }, {})
        .degradationPreference,
    ).toBe("maintain-framerate");
  });

  it("applies the user's bitrate cap", () => {
    expect(
      planVideoEncoding({ ...DEFAULT_QUALITY_SETTINGS, maxBitrateKbps: 2_000 }, {}).maxBitrate,
    ).toBe(2_000_000);
  });

  it("builds initial send encodings from the captured size", () => {
    const track = { getSettings: () => ({ width: 2560, height: 1440 }) } as MediaStreamTrack;
    expect(
      initialVideoEncoding({ ...DEFAULT_QUALITY_SETTINGS, presetId: "720p30" }, track),
    ).toEqual({ maxBitrate: 2_500_000, maxFramerate: 30, scaleResolutionDownBy: 2 });
    expect(initialVideoEncoding(DEFAULT_QUALITY_SETTINGS, null).scaleResolutionDownBy).toBe(1);
  });

  it("retries setParameters with fresh parameters when degradationPreference is rejected", async () => {
    // Mimics the browser: parameters from getParameters() are valid for one setParameters().
    let issued = 0;
    let valid: number | null = null;
    const applied: RTCRtpSendParameters[] = [];
    const sender = {
      track: { getSettings: () => ({ width: 1920, height: 1080 }) },
      getParameters: () => {
        valid = ++issued;
        return { transactionId: String(issued), encodings: [{}] };
      },
      setParameters: async (params: RTCRtpSendParameters) => {
        const ok = params.transactionId === String(valid);
        valid = null;
        if (!ok) throw new DOMException("stale", "InvalidStateError");
        if ("degradationPreference" in params) throw new DOMException("no", "NotSupportedError");
        applied.push(params);
      },
    } as unknown as RTCRtpSender;

    await applyVideoSenderQuality(sender, DEFAULT_QUALITY_SETTINGS);
    expect(applied).toHaveLength(1);
    expect(applied[0]!.encodings[0]).toMatchObject({ maxBitrate: 8_000_000, maxFramerate: 60 });
  });

  it("estimates presenter upload for multiple viewers", () => {
    expect(presenterUploadKbps(DEFAULT_QUALITY_SETTINGS, 3)).toBe((8_000 + 192) * 3);
  });
});

describe("connection classification", () => {
  const base = {
    connectionState: "connected" as RTCPeerConnectionState,
    rttMs: 30,
    packetLossPercent: 0,
    fps: 60,
    targetFps: 60,
  };
  it("maps network conditions to the simplified indicator", () => {
    expect(classifyConnection(base)).toBe("excellent");
    expect(classifyConnection({ ...base, rttMs: 150 })).toBe("good");
    expect(classifyConnection({ ...base, packetLossPercent: 5 })).toBe("fair");
    expect(classifyConnection({ ...base, packetLossPercent: 12 })).toBe("poor");
    expect(classifyConnection({ ...base, fps: 20 })).toBe("good");
    expect(classifyConnection({ ...base, connectionState: "disconnected" })).toBe("reconnecting");
    expect(classifyConnection({ ...base, connectionState: "failed" })).toBe("disconnected");
  });
});

describe("StatsParser", () => {
  const report = (t: number, bytes: number, packets: number, lost: number) => [
    { id: "codec1", type: "codec", timestamp: t, mimeType: "video/VP9" },
    {
      id: "in1",
      type: "inbound-rtp",
      kind: "video",
      timestamp: t,
      bytesReceived: bytes,
      packetsReceived: packets,
      packetsLost: lost,
      frameWidth: 1920,
      frameHeight: 1080,
      framesPerSecond: 59,
      framesDropped: 2,
      jitter: 0.004,
      codecId: "codec1",
    },
    {
      id: "lc",
      type: "local-candidate",
      timestamp: t,
      candidateType: "host",
      protocol: "udp",
      address: "192.0.2.1",
    },
    {
      id: "rc",
      type: "remote-candidate",
      timestamp: t,
      candidateType: "relay",
      address: "198.51.100.7",
    },
    {
      id: "cp",
      type: "candidate-pair",
      timestamp: t,
      nominated: true,
      state: "succeeded",
      currentRoundTripTime: 0.04,
      localCandidateId: "lc",
      remoteCandidateId: "rc",
    },
  ];

  it("computes rates from consecutive samples and never exposes addresses", () => {
    const parser = new StatsParser();
    parser.parse(report(1_000, 0, 0, 0), "inbound", "connected", 60);
    const stats = parser.parse(report(2_000, 1_000_000, 990, 10), "inbound", "connected", 60);
    expect(stats.video).toMatchObject({
      width: 1920,
      height: 1080,
      fps: 59,
      codec: "VP9",
      framesDropped: 2,
    });
    expect(stats.video?.bitrateKbps).toBeCloseTo(8_000);
    expect(stats.video?.packetLossPercent).toBeCloseTo(1);
    expect(stats.video?.jitterMs).toBeCloseTo(4);
    expect(stats.rttMs).toBeCloseTo(40);
    expect(stats.connectionType).toBe("relay");
    expect(JSON.stringify(stats)).not.toContain("192.0.2.1");
    expect(JSON.stringify(stats)).not.toContain("198.51.100.7");
  });
});

describe("calls", () => {
  it("gives each peer connection less camera bitrate as the call grows", () => {
    expect(callVideoEncoding(1, 720)).toEqual({
      maxBitrate: 1_500_000,
      maxFramerate: 30,
      scaleResolutionDownBy: 1,
    });
    expect(callVideoEncoding(2, 720).maxBitrate).toBe(1_000_000);
    expect(callVideoEncoding(4, 720)).toMatchObject({
      maxBitrate: 600_000,
      scaleResolutionDownBy: 1.5,
    });
    expect(callVideoEncoding(7, 720)).toMatchObject({
      maxBitrate: 350_000,
      maxFramerate: 24,
      scaleResolutionDownBy: 2,
    });
  });

  it("never upscales the camera", () => {
    expect(callVideoEncoding(4, 360).scaleResolutionDownBy).toBe(1);
    expect(callVideoEncoding(1, 1080).scaleResolutionDownBy).toBe(1.5);
    expect(callVideoEncoding(1, null).scaleResolutionDownBy).toBe(1);
  });

  it("estimates a member's camera upload", () => {
    expect(callUploadKbps(0)).toBe(0);
    expect(callUploadKbps(1)).toBe(1_500);
    expect(callUploadKbps(3)).toBe(1_800);
  });

  it("hears each member through the call's transport, or the old one while moving", () => {
    const none = { mesh: false, livekit: false };
    // Settled.
    expect(pickCallRoute("mesh", { ...none, mesh: true })).toBe("mesh");
    expect(pickCallRoute("livekit", { ...none, livekit: true })).toBe("livekit");
    // Moving to LiveKit: the mesh keeps playing until LiveKit carries them.
    expect(pickCallRoute("livekit", { ...none, mesh: true })).toBe("mesh");
    expect(pickCallRoute("livekit", { mesh: true, livekit: true })).toBe("livekit");
    // Moving back: LiveKit keeps playing until the mesh is up.
    expect(pickCallRoute("mesh", { ...none, livekit: true })).toBe("livekit");
    expect(pickCallRoute("mesh", { mesh: true, livekit: true })).toBe("mesh");
    // Nothing up yet: shown as connecting on the call's transport.
    expect(pickCallRoute("livekit", none)).toBe("livekit");
    expect(pickCallRoute("mesh", none)).toBe("mesh");
  });

  it("picks exactly one offerer in every pair", () => {
    const a = "AAAAAAAAAAAAAAAA";
    const b = "BBBBBBBBBBBBBBBB";
    expect(isCallOfferer(a, b)).toBe(true);
    expect(isCallOfferer(b, a)).toBe(false);
    expect(isCallOfferer(a, a)).toBe(false);
  });
});
