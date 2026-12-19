import { DEFAULT_QUALITY_SETTINGS } from "@vibe/shared";
import { describe, expect, it, vi } from "vitest";
import {
  cameraLimit,
  enableOpusVoice,
  LinkQuality,
  MIN_AUDIO_LOSS_PACKETS,
  PAUSED,
  shareBudget,
  StatsParser,
  tileLimit,
  type StreamStats,
} from "../src";
import { CallNetwork, MediaPath, tuneVoiceBuffer } from "../src/call-network";

function sample(timestamp: number, loss = 0, k: number | null = null): StreamStats {
  return {
    ...new StatsParser().parse(
      [
        { id: "out", type: "outbound-rtp", kind: "video", timestamp },
        { id: "voice", type: "outbound-rtp", kind: "audio", timestamp },
        {
          id: "report",
          type: "remote-inbound-rtp",
          kind: "audio",
          timestamp,
          fractionLost: loss / 100,
        },
      ],
      "outbound",
      "connected",
    ),
    availableOutgoingKbps: k,
  };
}

describe("call bandwidth policy", () => {
  it("preserves HD on fast links even with a long RTT, a quiet camera and brief loss", () => {
    const link = new LinkQuality();
    for (let t = 1; t <= 80; t++) {
      const s = sample(t, t % 5 === 0 ? 10 : 0, t % 2 ? 80 : null);
      s.rttMs = 430;
      s.video!.qualityLimitationReason = "cpu";
      s.video!.fps = 2;
      expect(link.observe(s)).toBe(0);
    }
    expect(cameraLimit(link.level, 720)).toEqual({
      active: true,
      maxBitrate: 1500000,
      maxFramerate: 30,
      scaleResolutionDownBy: 1,
    });
    expect(shareBudget(DEFAULT_QUALITY_SETTINGS, 0)).toEqual({
      video: DEFAULT_QUALITY_SETTINGS,
      audio: 192000,
    });
  });

  it("lets WebRTC probe from a low start without imposing an application cap", () => {
    const link = new LinkQuality();
    [80, 90, 100, 120, 140, 180, 240, 320, 430, 590, 800, 1100, 1500].forEach((k, index) => {
      const s = sample(index + 1, 0, k);
      s.video!.qualityLimitationReason = "bandwidth";
      expect(link.observe(s)).toBe(0);
    });
  });

  it.each([
    [1200, 0, 1500],
    [600, 0, 1500],
    [450, 3, 200],
    [200, 4, 100],
    [110, 5, 60],
    [80, 6, 35],
  ])("sizes a congestion cut from a narrow link's %i kbps estimate", (kbps, level, target) => {
    const link = new LinkQuality();
    // Chromium also reports a bandwidth limitation when our own ceiling limits the encoder.
    for (let t = 1; t <= 8; t++) {
      const report = sample(t, 0, kbps);
      report.video!.qualityLimitationReason = "bandwidth";
      expect(link.observe(report)).toBe(0);
    }
    for (let t = 9; t <= 16; t++) link.observe(sample(t, 2, kbps));
    expect(link.level).toBe(level);
    expect(cameraLimit(link.level, 120)).toMatchObject({
      active: level !== PAUSED,
      maxBitrate: target * 1000,
      scaleResolutionDownBy: 1,
    });
  });

  it("ignores random loss on a fast link and reacts to the same loss once queues build", () => {
    const link = new LinkQuality();
    const lossy = (t: number, rtt: number) => {
      const s = sample(t, 4, 2500);
      s.video!.packetLossPercent = 6;
      s.rttMs = rtt;
      return s;
    };
    // A weak radio signal: steady loss, round trips flat at the path's own delay.
    for (let t = 1; t <= 60; t++) expect(link.observe(lossy(t, 26 + (t % 3)))).toBe(0);
    for (let t = 61; t <= 63; t++) link.observe(lossy(t, 90));
    expect(link.level).toBe(3);
  });

  it("lifts the ceiling only after clean samples", () => {
    const link = new LinkQuality();
    for (let t = 1; t <= 2; t++) link.observe(sample(t, 9));
    expect(link.level).toBe(4);
    // Loss that remains at the smaller picture would previously have lifted it to 360p.
    for (let t = 3; t <= 40; t++) {
      const s = sample(t);
      s.video!.packetLossPercent = 4;
      expect(link.observe(s)).toBe(4);
    }
    for (let t = 41; t <= 44; t++) link.observe(sample(t));
    expect(link.level).toBe(3);
  });

  it("backs off from a picture the link cannot carry and climbs normally once it can", () => {
    const link = new LinkQuality();
    const lifts: number[] = [];
    let t = 0;
    // The link carries 240p, but 360p overflows its queue.
    const step = (narrow: boolean) => {
      const congested = narrow && link.level <= 2;
      const s = sample(++t);
      s.video!.packetLossPercent = congested ? 8 : 0;
      s.rttMs = congested ? 90 : 30;
      const before = link.level;
      link.observe(s);
      if (link.level < before) lifts.push(t);
    };
    for (let i = 0; i < 5; i++) step(false);
    for (let i = 0; i < 200; i++) step(true);
    // Waits of 4, 8, 16, 32 and at most 64 clean samples between attempts at 360p, where
    // a fixed wait would have tried every sixth second.
    expect(lifts).toEqual([11, 21, 39, 73, 139, 205]);
    for (let i = 0; i < 8; i++) step(false);
    expect(link.level).toBe(0);
    // Once a larger picture holds, a later failure starts over from the shortest wait.
    for (let i = 0; i < 15; i++) step(false);
    lifts.length = 0;
    for (let i = 0; i < 8; i++) step(true);
    expect(lifts).toEqual([234]);
  });

  it("backs off when the other end lifted the ceiling the link could not carry", () => {
    const link = new LinkQuality();
    const observe = (t: number, ceiling: number, loss = 0) => {
      const s = sample(t);
      s.video!.packetLossPercent = loss;
      s.rttMs = loss ? 90 : 30;
      return link.observe(s, ceiling);
    };
    // The receiver's limit holds this sender at 240p, then lifts it to 360p. Only this
    // sender sees the congestion that follows.
    for (let t = 1; t <= 5; t++) observe(t, 3);
    for (let t = 6; t <= 7; t++) observe(t, 2, 8);
    expect(link.level).toBe(3);
    // Its own lift to 360p now waits eight clean samples instead of four.
    let t = 8;
    while (link.level === 3) observe(t++, link.level);
    expect(t - 8).toBe(8);
  });

  it("does not back off after bursts that a lift could not have caused", () => {
    const link = new LinkQuality();
    // Heavy loss in two-second bursts, as when a train enters a tunnel. Speech may be silent.
    for (let t = 1; t <= 27; t++) {
      const burst = t > 5 && (t - 6) % 10 < 2;
      const s = sample(t);
      s.video!.packetLossPercent = burst ? 30 : 0;
      s.rttMs = burst ? 90 : 30;
      link.observe(s);
    }
    expect(link.level).toBe(4);
    for (let t = 28; t <= 43; t++) {
      const s = sample(t);
      s.rttMs = 30;
      link.observe(s);
    }
    expect(link.level).toBe(0);
  });

  it("waits longer to resume after each pause in a series and starts over after a minute", () => {
    const link = new LinkQuality();
    let t = 0;
    const waits: number[] = [];
    const pauseThenResume = () => {
      while (link.level !== PAUSED) link.observe(sample(++t, 25));
      let wait = 0;
      while (link.level === PAUSED) {
        link.observe(sample(++t));
        wait++;
      }
      waits.push(wait);
    };
    for (let i = 0; i < 7; i++) pauseThenResume();
    expect(waits).toEqual([2, 4, 8, 16, 32, 64, 64]);
    for (let i = 0; i < 61; i++) link.observe(sample(++t));
    expect(link.level).toBe(0);
    pauseThenResume();
    expect(waits.at(-1)).toBe(2);
  });

  it("steps down only on sustained congestion, holds and recovers one step every four better samples", () => {
    const link = new LinkQuality();
    expect(link.observe(sample(1, 9))).toBe(0);
    expect(link.observe(sample(1, 9))).toBe(0);
    expect(link.observe(sample(2, 9))).toBe(4);
    for (let t = 3; t < 6; t++) expect(link.observe(sample(t))).toBe(4);
    expect(link.observe(sample(6))).toBe(3);
    for (let t = 7; t <= 18; t++) link.observe(sample(t));
    expect(link.level).toBe(0);
  });

  it("protects late voice immediately, releases the jitter hint and probes after pausing", () => {
    const link = new LinkQuality();
    const report = sample(1);
    report.direction = "inbound";
    report.audio!.concealedPercent = 21;
    report.audio!.jitterMs = 40;
    const receiver = { jitterBufferTarget: null } as RTCRtpReceiver;
    expect(link.observe(report)).toBe(PAUSED - 1);
    tuneVoiceBuffer(receiver, link);
    expect(receiver.jitterBufferTarget).toBe(100);
    for (let t = 2; t <= 4; t++) expect(link.observe({ ...report, timestamp: t })).toBe(PAUSED - 1);
    expect(link.observe({ ...report, timestamp: 5 })).toBe(PAUSED);
    expect(link.observe(sample(6))).toBe(PAUSED);
    expect(link.observe(sample(7))).toBe(PAUSED - 1);
    for (let t = 8; t <= 31; t++) link.observe(sample(t));
    tuneVoiceBuffer(receiver, link);
    expect(receiver.jitterBufferTarget).toBeNull();
    expect(link.level).toBe(0);
    expect(() => tuneVoiceBuffer({} as RTCRtpReceiver, link)).not.toThrow();
  });

  it("isolates directions, viewers, group publishing, preferences and layout", () => {
    const network = new CallNetwork();
    network.sync(new Set(["a", "b"]));
    const a = network.members.get("a")!;
    const time = vi.spyOn(Date, "now").mockReturnValue(1000);
    a.layout = PAUSED;
    expect(network.diagnostics("a", "mesh").receiveLevel).toBe(0);
    time.mockReturnValue(2600);
    a.remote = { send: 0, receive: 4, congestion: 0 };
    expect(network.diagnostics("a", "mesh")).toMatchObject({
      receiveLevel: PAUSED,
      sendLevel: 4,
      congestion: 0,
    });
    expect(network.sharePressure("mesh").viewers[0]?.level).toBe(0);
    expect(network.diagnostics("b", "mesh")).toMatchObject({ receiveLevel: 0, sendLevel: 0 });
    a.mesh.up.level = 3;
    expect(network.sharePressure("mesh").viewers.map((v) => v.level)).toEqual([3, 0]);
    expect(network.sharePressure("livekit").viewers.map((v) => v.level)).toEqual([0, 0]);
    network.publisher.up.level = 3;
    expect(network.diagnostics("b", "livekit")).toMatchObject({ sendLevel: 3, receiveLevel: 0 });
    network.mode = "saver";
    expect(network.diagnostics("b", "mesh")).toMatchObject({ sendLevel: 2, receiveLevel: 2 });
    network.mode = "audio";
    expect(network.diagnostics("b", "mesh")).toMatchObject({
      sendLevel: PAUSED,
      receiveLevel: PAUSED,
    });
    network.sync(new Set(["b"]));
    expect(network.members.has("a")).toBe(false);
    time.mockRestore();
  });

  it("keeps video enabled through repeated short bursts and probes upward between them", () => {
    const link = new LinkQuality();
    for (let t = 1; t <= 60; t++) {
      const severe = (t - 1) % 10 < 2;
      const s = sample(t, severe ? 26 : 0, severe ? 100 : 3000);
      if (severe) s.audio!.concealedPercent = 25;
      const limit = cameraLimit(link.observe(s), 720);
      expect(limit.active).toBe(true);
      if (severe)
        expect(limit).toMatchObject({
          maxBitrate: 35000,
          maxFramerate: 3,
          scaleResolutionDownBy: 6,
        });
      if (t % 10 === 0) expect(link.level).toBe(4);
    }
    for (let t = 61; t <= 76; t++) link.observe(sample(t));
    expect(link.level).toBe(0);
  });

  it("recovers past a low, frozen estimate after a speech emergency", () => {
    const link = new LinkQuality();
    for (let t = 1; t <= 8; t++) link.observe(sample(t));
    for (let t = 9; t <= 10; t++) link.observe(sample(t, 25, 85));
    expect(link.level).toBe(6);
    for (let t = 11; t <= 32; t++) {
      const s = sample(t, 0, 80 + (t - 11) * 13);
      s.video!.qualityLimitationReason = "bandwidth";
      link.observe(s);
    }
    expect(link.level).toBe(0);
    for (let t = 33; t <= 34; t++) link.observe(sample(t, 25, 85));
    expect(link.level).toBe(6);
  });

  it("never adds a cap of its own from the low estimate a receiver's limit causes", () => {
    const link = new LinkQuality();
    for (let t = 1; t <= 10; t++) link.observe(sample(t, 0, 3000));
    for (let t = 11; t <= 37; t++) {
      const s = sample(t, 0, 100 + (t - 11) * 10);
      s.video!.qualityLimitationReason = "bandwidth";
      expect(link.observe(s)).toBe(0);
    }
    for (let t = 38; t <= 39; t++) link.observe(sample(t, 25, 80));
    expect(link.level).toBe(6);
  });

  it("handles brief tile changes, emergency hints and older senders without losing user choices", () => {
    const network = new CallNetwork();
    network.sync(new Set(["a", "b"]));
    const a = network.members.get("a")!,
      b = network.members.get("b")!;
    const time = vi.spyOn(Date, "now").mockReturnValue(2000);
    try {
      a.layout = PAUSED;
      time.mockReturnValue(3000);
      expect(a.layout).toBe(0);
      a.layout = 2;
      a.mesh.down.level = 5;
      a.mesh.up.level = 6;
      b.remote = a.limits("auto", "mesh", network.publisher).hint;
      expect(b.remote).toEqual({ send: 6, receive: 5, congestion: 5 });
      a.mesh.down.level = PAUSED;
      a.mesh.up.level = PAUSED;
      const emergency = a.limits("auto", "mesh", network.publisher).hint;
      expect(emergency).toMatchObject({ send: 5, receive: 5, sendNetwork: 7, receiveNetwork: 7 });
      b.remote = emergency;
      expect(b.remote.receive).toBe(PAUSED);
      expect(network.sharePressure("mesh").viewers.map((v) => v.level)).toEqual([5, 5]);
      time.mockReturnValue(12000);
      expect(b.remote).toEqual({ send: 4, receive: 4, congestion: 4 });
      b.remote = a.limits("audio", "mesh", network.publisher).hint;
      time.mockReturnValue(25000);
      expect(b.remote.receive).toBe(PAUSED);
      expect(b.remote.send).toBe(PAUSED);
      expect(a.layout).toBe(2);
    } finally {
      time.mockRestore();
    }
  });

  it("preserves main quality, scales thumbnails and pauses hidden tiles", () => {
    expect(tileLimit(384, 216, true, 1)).toBe(0);
    expect(tileLimit(320, 180, false, 1)).toBe(4);
    expect(tileLimit(320, 180, false, 2)).toBe(2);
    expect(tileLimit(0, 0, false, 1)).toBe(PAUSED);
  });
  it("leaves manual share caps intact under pressure and does not change the saved preset", () => {
    const settings = { ...DEFAULT_QUALITY_SETTINGS, maxBitrateKbps: 700 };
    expect(shareBudget(settings, 3)).toMatchObject({
      video: { maxBitrateKbps: 700 },
      audio: 96000,
    });
    expect(shareBudget(settings, 5).video.maxBitrateKbps).toBe(250);
    expect(shareBudget(settings, 0).video).toEqual(settings);
    expect(settings.maxBitrateKbps).toBe(700);
  });
});

describe("call reports and speech", () => {
  it("computes concealment, jitter buffer and freeze deltas and tolerates counter resets", () => {
    const parser = new StatsParser();
    const receive = (t: number, n: number) =>
      parser.parse(
        [
          {
            id: "a",
            type: "inbound-rtp",
            kind: "audio",
            timestamp: t,
            totalSamplesReceived: n * 48000,
            concealedSamples: n * 480,
            jitterBufferEmittedCount: n * 48000,
            jitterBufferDelay: n * 2400,
          },
          {
            id: "v",
            type: "inbound-rtp",
            kind: "video",
            timestamp: t,
            totalFreezesDuration: n * 0.5,
          },
        ],
        "inbound",
        "connected",
      );
    expect(receive(1, 5).audio?.concealedPercent).toBeNull();
    const result = receive(2, 6);
    expect(result.audio).toMatchObject({ concealedPercent: 1, bufferMs: 50 });
    expect(result.video?.frozenMs).toBe(500);
    expect(receive(3, 1).audio?.concealedPercent).toBeNull();
  });

  // One lost DTX packet during silence, as measured in Chromium: about 300 ms of comfort
  // noise, nearly all of it reported as silent. Totals are cumulative samples at 48 kHz.
  const afterLostDtxPacket = (silent: boolean) => {
    const parser = new StatsParser();
    const receive = (t: number, concealed: number, silentConcealed: number) =>
      parser.parse(
        [
          {
            id: "a",
            type: "inbound-rtp",
            kind: "audio",
            timestamp: t * 1000,
            totalSamplesReceived: t * 48000,
            concealedSamples: concealed,
            ...(silent && { silentConcealedSamples: silentConcealed }),
          },
        ],
        "inbound",
        "connected",
      );
    receive(1, 0, 0);
    return receive(2, 15360, 14880);
  };

  it("does not count comfort noise during silence as lost speech", () => {
    const quiet = afterLostDtxPacket(true);
    expect(quiet.audio?.concealedPercent).toBeCloseTo(1);
    // Counting all 32% would immediately cap the other person's camera at the smallest picture.
    expect(new LinkQuality().observe(quiet)).toBe(0);
  });

  it("counts all concealment when the browser does not report silent samples", () => {
    const quiet = afterLostDtxPacket(false);
    expect(quiet.audio?.concealedPercent).toBeCloseTo(32);
    expect(new LinkQuality().observe(quiet)).toBe(PAUSED - 1);
  });

  it("reports inbound audio loss only once enough packets arrive to measure it", () => {
    const parser = new StatsParser();
    const loss = (t: number, packets: number, lost: number) =>
      parser.parse(
        [
          {
            id: "a",
            type: "inbound-rtp",
            kind: "audio",
            timestamp: t * 1000,
            packetsReceived: packets,
            packetsLost: lost,
          },
        ],
        "inbound",
        "connected",
      ).audio?.packetLossPercent;
    expect(MIN_AUDIO_LOSS_PACKETS).toBe(25);
    expect(loss(1, 100, 0)).toBeNull();
    // Silence at about five packets a second. Per second, this one loss would read as 17%.
    expect(loss(2, 105, 1)).toBeNull();
    expect(loss(3, 110, 1)).toBeNull();
    expect(loss(4, 115, 1)).toBeNull();
    expect(loss(5, 120, 1)).toBeNull();
    expect(loss(6, 124, 1)).toBeCloseTo(4);
    // Speech fills a window every second, so its loss is reported as promptly as before.
    expect(loss(7, 169, 6)).toBeCloseTo(10);
    expect(loss(8, 214, 6)).toBe(0);
    // A restarted stream starts a new window.
    expect(loss(9, 10, 0)).toBeNull();
    expect(loss(10, 60, 0)).toBe(0);
  });

  it("shares one getStats call and ignores stale remote feedback and failed polls", async () => {
    const path = new MediaPath();
    let t = 0;
    const read = vi.fn(async () => [
      new Map([
        ["a", { id: "a", type: "outbound-rtp", kind: "audio", timestamp: ++t }],
        [
          "remote",
          {
            id: "remote",
            type: "remote-inbound-rtp",
            kind: "audio",
            timestamp: 1,
            fractionLost: 0.25,
          },
        ],
        ["in", { id: "in", type: "inbound-rtp", kind: "audio", timestamp: t, jitter: 0.02 }],
      ]) as unknown as RTCStatsReport,
    ]);
    await Promise.all([path.sample(read), path.sample(read)]);
    expect(read).toHaveBeenCalledTimes(1);
    expect(path.up.latest?.audio?.packetLossPercent).toBe(25);
    expect(path.down.latest?.audio?.jitterMs).toBe(20);
    await path.sample(read);
    expect(path.up.latest?.audio?.packetLossPercent).toBeNull();
    await path.sample(async () => {
      throw new Error("closed");
    });
    expect(path.up.level).toBe(0);
  });

  it("requests mono, FEC and DTX only for Opus and preserves other options", () => {
    const original =
      "a=rtpmap:111 opus/48000/2\r\na=fmtp:111 minptime=10;useinbandfec=0\r\na=rtpmap:63 red/48000/2\r\n";
    const voice = enableOpusVoice(original);
    expect(voice).toContain("minptime=10;useinbandfec=1;stereo=0;usedtx=1");
    expect(enableOpusVoice(voice)).toBe(voice);
    expect(enableOpusVoice("a=rtpmap:0 PCMU/8000")).toBe("a=rtpmap:0 PCMU/8000");
  });
});
