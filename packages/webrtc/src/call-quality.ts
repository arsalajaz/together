import type { StreamStats } from "./stats";

export const CALL_MODES = ["auto", "saver", "audio"] as const;
export type CallMode = (typeof CALL_MODES)[number];

// Higher indices impose stricter ceilings. Zero leaves the existing group-size limits intact.
export const CAMERA_LEVELS = [
  { height: 720, fps: 30, kbps: 1500 },
  { height: 540, fps: 24, kbps: 800 },
  { height: 360, fps: 20, kbps: 400 },
  { height: 240, fps: 15, kbps: 200 },
  { height: 180, fps: 10, kbps: 100 },
  { height: 144, fps: 6, kbps: 60 },
  { height: 120, fps: 3, kbps: 35 },
] as const;
export const PAUSED = CAMERA_LEVELS.length;

export function modeLimit(mode: CallMode): number {
  return mode === "audio" ? PAUSED : mode === "saver" ? 2 : 0;
}

export function cameraLimit(level: number, height: number | null) {
  const tier = CAMERA_LEVELS[Math.min(level, PAUSED - 1)]!;
  return {
    active: level < PAUSED,
    maxBitrate: tier.kbps * 1000,
    maxFramerate: tier.fps,
    scaleResolutionDownBy: Math.max(1, (height ?? tier.height) / tier.height),
  };
}

/** Round trips this far above the path's own delay mean queues are building: well above STUN
 * timing noise, and well below what an overflowing queue on a narrow link adds. */
const QUEUE_MS = 25;
/** Samples that establish the path's own round-trip time. Long enough to catch a queue
 * draining between bursts, short enough to follow a route change. */
const RTT_WINDOW = 30;
/** A cut this many samples after a lift means the link could not carry the larger picture. */
const LIFT_TRIAL = 10;
/** The longest wait, in samples, before retrying a failed lift or resuming a paused camera. */
const MAX_WAIT = 64;
/** A pause this many samples after the camera resumed continues the same series. */
const PAUSE_SERIES = 60;

/** Network evidence only. A motionless camera, distant peer or busy CPU isn't packet loss. */
function pressure(sample: StreamStats, voiceLoss: number, queued: boolean): number {
  const { audio, availableOutgoingKbps, rttMs } = sample;
  const video = sample.video;
  // Only the sustained speech check in LinkQuality can disable video.
  if (voiceLoss >= 20) return PAUSED - 1;
  if (voiceLoss >= 15) return PAUSED - 2;
  // A smaller picture cannot reduce loss that queues did not cause, such as random loss on a
  // fast link with a weak radio signal. The speech emergencies above apply either way.
  const voice = queued ? voiceLoss : 0;
  const loss = queued ? Math.max(voiceLoss, video?.packetLossPercent ?? 0) : 0;
  const jitter = Math.max(audio?.jitterMs ?? 0, video?.jitterMs ?? 0);
  let level = voice >= 8 || loss >= 12 ? 4 : loss >= 6 ? 3 : loss >= 3 ? 2 : 0;
  if (jitter >= 60 && (loss >= 1 || (audio?.bufferMs ?? 0) > 130)) level = Math.max(level, 2);
  if ((rttMs ?? 0) > 400 && loss >= 1) level = Math.max(level, 2);
  if ((video?.frozenMs ?? 0) > 300 && loss >= 1) level = Math.max(level, 3);

  // Chromium reports a "bandwidth" limitation whenever our own ceiling limits the encoder, and
  // stops updating its estimate while the encoder sends less than the estimate allows. Neither
  // is evidence of a bottleneck. Congestion on a narrow link is, and its estimate sizes the cut.
  if (sample.direction === "outbound" && availableOutgoingKbps !== null && loss >= 1) {
    const k = availableOutgoingKbps;
    level = Math.max(level, k < 95 ? 6 : k < 145 ? 5 : k < 275 ? 4 : k < 500 ? 3 : 0);
  }
  return level;
}

/** One per direction and media path. Poll once per second, never on a render or layout change. */
export class LinkQuality {
  level = 0;
  latest: StreamStats | null = null;
  private bad = 0;
  private good = 0;
  private pending = 0;
  private severeSamples = 0;
  private samples = 0;
  private readonly rtts: number[] = [];
  /** Clean samples required before lifting to a level, raised by failed attempts. */
  private readonly holds = new Map<number, number>();
  /** The latest lift, until it has held for {@link LIFT_TRIAL} samples. */
  private lift: { to: number; at: number } | null = null;
  private ceiling = 0;
  private pauses = 0;
  private resumedAt = -Infinity;

  /** `ceiling` is the limit in force while the sample was measured: the most restrictive of
   * this path's level and every other limit on the same video, such as the other end's view
   * of the link. */
  observe(sample: StreamStats, ceiling = this.level): number {
    if (
      sample.connectionState !== "connected" ||
      !sample.timestamp ||
      sample.timestamp <= (this.latest?.timestamp ?? 0)
    )
      return this.level;
    this.latest = sample;
    this.samples++;
    // Any limit may lift the ceiling. Congestion that follows counts against the larger picture.
    if (ceiling < this.ceiling) this.lift = { to: ceiling, at: this.samples };
    this.ceiling = ceiling;
    const queued = this.queued(sample.rttMs);
    const voiceLoss = Math.max(
      sample.audio?.concealedPercent ?? 0,
      sample.audio?.packetLossPercent ?? 0,
    );
    this.severeSamples = voiceLoss >= 20 ? this.severeSamples + 1 : 0;
    // Try the smallest picture first. A burst that has already ended must
    // never leave the other person waiting for the whole recovery ladder.
    if (this.severeSamples >= 5) {
      if (this.level !== PAUSED) this.pause();
      this.good = this.bad = 0;
      return this.level;
    }
    if (this.level === PAUSED) {
      if (voiceLoss >= 20) this.good = 0;
      else if (++this.good >= Math.min(MAX_WAIT, 2 << this.pauses)) {
        this.level = PAUSED - 1;
        this.good = 0;
        this.resumedAt = this.samples;
      }
      return this.level;
    }
    if (this.lift && this.samples - this.lift.at > LIFT_TRIAL) {
      // The link carries this picture now. Forget failed attempts at it and at smaller ones.
      for (const level of this.holds.keys()) if (level >= this.lift.to) this.holds.delete(level);
      this.lift = null;
    }
    const target = pressure(sample, voiceLoss, queued);
    if (target > this.level) {
      this.good = 0;
      this.pending = this.bad ? Math.min(this.pending, target) : target;
      this.bad++;
      const severe = (sample.audio?.concealedPercent ?? 0) >= 20;
      if (severe || this.bad >= (this.pending >= 3 ? 2 : 3)) {
        // Back off from a picture the link just failed to carry. Heavy loss looks like an
        // outage or a burst instead, which a lift does not cause.
        const heavy = severe || Math.max(voiceLoss, sample.video?.packetLossPercent ?? 0) >= 20;
        if (this.lift && !heavy)
          this.holds.set(this.lift.to, Math.min(MAX_WAIT, 2 * this.liftAfter(this.lift.to)));
        this.lift = null;
        this.level = severe ? PAUSED - 1 : this.pending;
        this.bad = 0;
      }
    } else {
      this.bad = 0;
      // Lift only after clean samples. Trouble that remains with a smaller picture means the
      // link cannot carry a larger one.
      if (target > 0 || this.level === 0) this.good = 0;
      else if (++this.good >= this.liftAfter(this.level - 1)) {
        this.level--;
        this.good = 0;
      }
    }
    return this.level;
  }

  /** Clean samples before lifting to `level`: three out of the two smallest pictures, four
   * above them, doubled by each failed attempt up to {@link MAX_WAIT}. */
  private liftAfter(level: number): number {
    return this.holds.get(level) ?? (level + 1 >= PAUSED - 2 ? 3 : 4);
  }

  /** Each pause soon after the camera resumed doubles the wait before the next attempt. */
  private pause() {
    this.pauses = this.samples - this.resumedAt <= PAUSE_SERIES ? Math.min(5, this.pauses + 1) : 0;
    this.level = PAUSED;
    this.lift = null;
  }

  /** Whether loss can be congestion: recent round trips above the path's own delay show
   * queues building. Without round-trip measurements, all loss counts. */
  private queued(rttMs: number | null): boolean {
    if (rttMs === null) return true;
    this.rtts.push(rttMs);
    if (this.rtts.length > RTT_WINDOW) this.rtts.shift();
    return Math.max(...this.rtts.slice(-3)) - Math.min(...this.rtts) >= QUEUE_MS;
  }
}

export interface CallDiagnostics {
  participantId: string;
  inbound: StreamStats | null;
  outbound: StreamStats | null;
  sendLevel: number;
  receiveLevel: number;
  /** Network limits only. Excludes intentional camera, layout and data saver choices. */
  congestion: number;
}

export interface SharePressure {
  /** Zero for mesh. A congested shared SFU uplink affects the whole presenter. */
  uplink: number;
  viewers: { participantId: string; level: number }[];
}

/** A single camera receiver may be shown on the stage and in a pop-out simultaneously. */
export function tileLimit(
  width: number,
  height: number,
  main: boolean,
  pixelRatio: number,
): number {
  if (!width || !height) return PAUSED;
  if (main) return 0;
  const pixels = Math.max(height, (width * 9) / 16) * Math.min(pixelRatio, 2);
  return pixels <= 180 ? 4 : pixels <= 240 ? 3 : pixels <= 360 ? 2 : pixels <= 540 ? 1 : 0;
}
