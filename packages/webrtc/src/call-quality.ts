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

/** Network evidence only. A motionless camera, distant peer or busy CPU isn't packet loss. */
function pressure(sample: StreamStats, paused: boolean, probing: boolean): number {
  const { audio, availableOutgoingKbps, rttMs } = sample;
  const video = paused ? null : sample.video;
  const voiceLoss = Math.max(audio?.concealedPercent ?? 0, audio?.packetLossPercent ?? 0);
  const loss = Math.max(voiceLoss, video?.packetLossPercent ?? 0);
  const jitter = Math.max(audio?.jitterMs ?? 0, video?.jitterMs ?? 0);
  if (voiceLoss >= 15) return PAUSED;
  let level = voiceLoss >= 8 || loss >= 12 ? 4 : loss >= 6 ? 3 : loss >= 3 ? 2 : 0;
  if (jitter >= 60 && (loss >= 1 || (audio?.bufferMs ?? 0) > 130)) level = Math.max(level, 2);
  if ((rttMs ?? 0) > 400 && loss >= 1) level = Math.max(level, 2);
  if ((video?.frozenMs ?? 0) > 300 && loss >= 1) level = Math.max(level, 3);

  // An early bandwidth estimate can be low during probing. Require corroboration and
  // leave bandwidth estimation to WebRTC once a cap is in place.
  if (
    sample.direction === "outbound" &&
    availableOutgoingKbps !== null &&
    ((!probing && video?.qualityLimitationReason === "bandwidth") || loss >= 1)
  ) {
    const k = availableOutgoingKbps;
    const cap = k < 145 ? PAUSED : k < 275 ? 4 : k < 500 ? 3 : k < 950 ? 2 : k < 1350 ? 1 : 0;
    level = Math.max(level, cap);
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
  private videoSamples = 0;

  observe(sample: StreamStats): number {
    if (
      sample.connectionState !== "connected" ||
      !sample.timestamp ||
      sample.timestamp <= (this.latest?.timestamp ?? 0)
    )
      return this.level;
    // Browsers ramp up a new camera from a low estimate even on loopback. Leave
    // that ramp alone while capacity grows. Loss and concealment always count.
    const before = this.latest?.availableOutgoingKbps;
    const growing = before != null && (sample.availableOutgoingKbps ?? 0) > before * 1.1;
    if (sample.video) this.videoSamples++;
    else this.videoSamples = 0;
    this.latest = sample;
    const target = pressure(sample, this.level === PAUSED, this.videoSamples <= 5 || growing);
    if (target > this.level) {
      this.good = 0;
      this.pending = this.bad ? Math.min(this.pending, target) : target;
      this.bad++;
      const severe = (sample.audio?.concealedPercent ?? 0) >= 20;
      if (severe || this.bad >= (this.pending >= 3 ? 2 : 3)) {
        this.level = severe ? PAUSED : this.pending;
        this.bad = 0;
      }
    } else {
      this.bad = 0;
      if (target >= this.level) this.good = 0;
      else if (++this.good >= 12) {
        this.level--;
        this.good = 0;
      }
    }
    return this.level;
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
