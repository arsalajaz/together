import { describe, expect, it } from "vitest";
import {
  ClockSync,
  DEFAULT_DRIFT_THRESHOLDS,
  SeekLimiter,
  decideCorrection,
  driftMs,
  expectedPosition,
  initialPlaybackState,
  median,
  rebasePlaybackState,
} from "../src";

describe("ClockSync", () => {
  it("estimates offset from a symmetric round trip", () => {
    const clock = new ClockSync();
    // Local sends at 1000, server (offset +500) replies at 1550 (= local 1050), received at 1100.
    clock.addSample(1_000, 1_550, 1_100);
    expect(clock.offsetMs).toBe(500);
    expect(clock.rttMs).toBe(100);
  });

  it("prefers low-RTT samples, which have less asymmetry error", () => {
    const clock = new ClockSync({ windowSize: 10, bestFraction: 0.3 });
    const trueOffset = 2_000;
    // Low-latency samples: accurate.
    for (let i = 0; i < 3; i++) {
      const t0 = i * 1_000;
      clock.addSample(t0, t0 + 10 + trueOffset, t0 + 20);
    }
    // High-latency, asymmetric samples (slow uplink): biased.
    for (let i = 3; i < 10; i++) {
      const t0 = i * 1_000;
      clock.addSample(t0, t0 + 400 + trueOffset, t0 + 500);
    }
    expect(Math.abs(clock.offsetMs - trueOffset)).toBeLessThanOrEqual(1);
  });

  it("rejects invalid samples and keeps a sliding window", () => {
    const clock = new ClockSync({ windowSize: 3 });
    expect(clock.addSample(100, 200, 50)).toBeNull(); // negative RTT
    expect(clock.addSample(100, Number.NaN, 150)).toBeNull();
    for (let i = 0; i < 5; i++) clock.addSample(i, i + 100, i + 2);
    expect(clock.sampleCount).toBe(3);
  });

  it("computes serverNow with the estimated offset", () => {
    let now = 10_000;
    const clock = new ClockSync({ now: () => now });
    clock.addSample(10_000, 13_050, 10_100);
    now = 20_000;
    expect(clock.serverNow()).toBe(23_000);
  });

  it("median handles even and odd lengths", () => {
    expect(median([3, 1, 2])).toBe(2);
    expect(median([4, 1, 3, 2])).toBe(2.5);
    expect(median([])).toBe(0);
  });
});

describe("playback position", () => {
  const base = { ...initialPlaybackState(0), positionSeconds: 10, updatedAt: 1_000 };

  it("does not advance while paused", () => {
    expect(expectedPosition({ ...base, playing: false }, 61_000)).toBe(10);
  });

  it("advances with elapsed time and rate while playing", () => {
    expect(expectedPosition({ ...base, playing: true }, 6_000)).toBe(15);
    expect(expectedPosition({ ...base, playing: true, playbackRate: 2 }, 6_000)).toBe(20);
  });

  it("never extrapolates backwards for clock skew", () => {
    expect(expectedPosition({ ...base, playing: true }, 500)).toBe(10);
  });

  it("computes signed drift in ms", () => {
    expect(driftMs(10.5, 10)).toBe(500);
    expect(driftMs(9.75, 10)).toBe(-250);
  });

  it("rebases a playing state to a new anchor", () => {
    const rebased = rebasePlaybackState({ ...base, playing: true }, 3_000);
    expect(rebased.positionSeconds).toBe(12);
    expect(rebased.updatedAt).toBe(3_000);
  });
});

describe("decideCorrection", () => {
  const input = { baseRate: 1, correcting: false, midDriftTicks: 1, strategy: "rate" as const };

  it("ignores drift below 250 ms", () => {
    expect(decideCorrection({ ...input, driftMs: 200 })).toEqual({ kind: "none" });
    expect(decideCorrection({ ...input, driftMs: -249 })).toEqual({ kind: "none" });
  });

  it("uses rate correction between 250 ms and 1 s", () => {
    expect(decideCorrection({ ...input, driftMs: 500 })).toEqual({ kind: "rate", rate: 0.95 });
    expect(decideCorrection({ ...input, driftMs: -500 })).toEqual({ kind: "rate", rate: 1.05 });
  });

  it("seeks above 1 s", () => {
    expect(decideCorrection({ ...input, driftMs: 1_500 })).toEqual({
      kind: "seek",
      reason: "large",
    });
    expect(decideCorrection({ ...input, driftMs: -4_000, strategy: "ignore" })).toEqual({
      kind: "seek",
      reason: "large",
    });
  });

  it("keeps correcting until drift settles (hysteresis)", () => {
    expect(decideCorrection({ ...input, driftMs: 150, correcting: true })).toEqual({
      kind: "rate",
      rate: 0.95,
    });
    expect(decideCorrection({ ...input, driftMs: 50, correcting: true })).toEqual({
      kind: "restore-rate",
    });
  });

  it("flips direction on overshoot", () => {
    expect(decideCorrection({ ...input, driftMs: -150, correcting: true })).toEqual({
      kind: "rate",
      rate: 1.05,
    });
  });

  it("uses controlled seeks only after persistent mid-band drift for seek-strategy players", () => {
    const seekInput = { ...input, strategy: "seek" as const };
    expect(decideCorrection({ ...seekInput, driftMs: 600, midDriftTicks: 1 })).toEqual({
      kind: "none",
    });
    expect(
      decideCorrection({
        ...seekInput,
        driftMs: 600,
        midDriftTicks: DEFAULT_DRIFT_THRESHOLDS.midDriftPersistTicks,
      }),
    ).toEqual({ kind: "seek", reason: "persistent" });
  });

  it("respects configurable thresholds", () => {
    const thresholds = { ...DEFAULT_DRIFT_THRESHOLDS, ignoreBelowMs: 100, seekAboveMs: 400 };
    expect(decideCorrection({ ...input, driftMs: 150, thresholds }).kind).toBe("rate");
    expect(decideCorrection({ ...input, driftMs: 450, thresholds }).kind).toBe("seek");
  });
});

describe("SeekLimiter", () => {
  it("enforces a minimum interval between corrective seeks", () => {
    const limiter = new SeekLimiter();
    expect(limiter.canSeek(0)).toBe(true);
    limiter.record(0);
    expect(limiter.canSeek(1_000)).toBe(false);
    expect(limiter.canSeek(3_000)).toBe(true);
  });

  it("backs off after exhausting the budget to prevent oscillation", () => {
    const limiter = new SeekLimiter();
    let t = 0;
    for (let i = 0; i < DEFAULT_DRIFT_THRESHOLDS.seekBudget; i++) {
      expect(limiter.canSeek(t)).toBe(true);
      limiter.record(t);
      t += DEFAULT_DRIFT_THRESHOLDS.minSeekIntervalMs;
    }
    // Interval doubled: the regular interval is no longer enough.
    expect(limiter.canSeek(t)).toBe(false);
    expect(limiter.canSeek(t + DEFAULT_DRIFT_THRESHOLDS.minSeekIntervalMs)).toBe(true);
  });
});
