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

/** Network evidence only. A motionless camera, distant peer or busy CPU isn't packet loss. */
function pressure(sample: StreamStats, probing: boolean, voiceLoss: number): number {
  const { audio, availableOutgoingKbps, rttMs } = sample;
  const video = sample.video;
  const loss = Math.max(voiceLoss, video?.packetLossPercent ?? 0);
  const jitter = Math.max(audio?.jitterMs ?? 0, video?.jitterMs ?? 0);
  // Even a very low bandwidth estimate is a reason to shrink the picture.
  // Only the sustained speech check below can disable video.
  if (voiceLoss >= 20) return PAUSED - 1;
  if (voiceLoss >= 15) return PAUSED - 2;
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
    const cap =
      k < 95 ? 6 : k < 145 ? 5 : k < 275 ? 4 : k < 500 ? 3 : k < 950 ? 2 : k < 1350 ? 1 : 0;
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
  private severeSamples = 0;
  private recoveringSpeech = false;

  observe(sample: StreamStats, externallyLimited = false): number {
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
    // A receiver can be the first to detect a burst and cap our sender. Its
    // low demand must not bootstrap a second, independent bandwidth cap here.
    if (sample.video && !externallyLimited) this.videoSamples++;
    else this.videoSamples = 0;
    this.latest = sample;
    const voiceLoss = Math.max(
      sample.audio?.concealedPercent ?? 0,
      sample.audio?.packetLossPercent ?? 0,
    );
    this.severeSamples = voiceLoss >= 20 ? this.severeSamples + 1 : 0;
    // A 35 kbps video cap can keep the encoder's bandwidth estimate low for
    // many seconds after a burst. Let WebRTC probe as we lift our ceiling.
    // Actual packet loss and late speech still interrupt recovery immediately.
    if (voiceLoss >= 15) this.recoveringSpeech = true;
    // Try the smallest picture first. A burst that has already ended must
    // never leave the other person waiting for the whole recovery ladder.
    if (this.severeSamples >= 5) {
      this.level = PAUSED;
      this.good = this.bad = 0;
      return this.level;
    }
    if (this.level === PAUSED) {
      if (voiceLoss >= 20) this.good = 0;
      else if (++this.good >= 2) {
        this.level = PAUSED - 1;
        this.good = 0;
      }
      return this.level;
    }
    const target = pressure(
      sample,
      this.videoSamples <= 5 || growing || this.recoveringSpeech,
      voiceLoss,
    );
    if (target > this.level) {
      this.good = 0;
      this.pending = this.bad ? Math.min(this.pending, target) : target;
      this.bad++;
      const severe = (sample.audio?.concealedPercent ?? 0) >= 20;
      if (severe || this.bad >= (this.pending >= 3 ? 2 : 3)) {
        this.level = severe ? PAUSED - 1 : this.pending;
        this.bad = 0;
      }
    } else {
      this.bad = 0;
      if (target >= this.level) this.good = 0;
      else if (++this.good >= (this.level >= 5 ? 3 : 4)) {
        this.level--;
        this.good = 0;
      }
    }
    if (this.level === 0 && this.recoveringSpeech && this.bad === 0) {
      this.recoveringSpeech = false;
      this.videoSamples = 0;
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
