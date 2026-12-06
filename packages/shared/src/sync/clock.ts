export interface ClockSample {
  /** Round-trip time in ms. */
  rttMs: number;
  /** Estimated serverTime − localTime in ms. */
  offsetMs: number;
  receivedAt: number;
}

export interface ClockSyncOptions {
  /** Number of recent samples kept. */
  windowSize?: number;
  /** Fraction of lowest-RTT samples used for the offset estimate. */
  bestFraction?: number;
  now?: () => number;
}

/**
 * NTP-style clock offset estimation.
 *
 * For a ping sent at local time t0, answered with server time ts and received at t1:
 *   rtt    = t1 − t0
 *   offset = ts − (t0 + rtt / 2)
 *
 * Samples with low RTT have the smallest asymmetry error, so the estimate is the median
 * offset of the lowest-RTT subset of a sliding window.
 */
export class ClockSync {
  private readonly samples: ClockSample[] = [];
  private readonly windowSize: number;
  private readonly bestFraction: number;
  private readonly nowFn: () => number;
  private cachedOffset = 0;
  private cachedRtt: number | null = null;

  constructor(options: ClockSyncOptions = {}) {
    this.windowSize = options.windowSize ?? 12;
    this.bestFraction = options.bestFraction ?? 0.5;
    this.nowFn = options.now ?? (() => Date.now());
  }

  /** Record a ping result. Returns the accepted sample, or null if it was invalid. */
  addSample(t0: number, serverTime: number, t1: number): ClockSample | null {
    const rttMs = t1 - t0;
    if (!Number.isFinite(rttMs) || rttMs < 0 || rttMs > 30_000 || !Number.isFinite(serverTime)) {
      return null;
    }
    const sample: ClockSample = { rttMs, offsetMs: serverTime - (t0 + rttMs / 2), receivedAt: t1 };
    this.samples.push(sample);
    if (this.samples.length > this.windowSize) this.samples.shift();
    this.recompute();
    return sample;
  }

  private recompute(): void {
    const byRtt = [...this.samples].sort((a, b) => a.rttMs - b.rttMs);
    const count = Math.max(1, Math.ceil(byRtt.length * this.bestFraction));
    const best = byRtt.slice(0, count);
    this.cachedOffset = median(best.map((s) => s.offsetMs));
    this.cachedRtt = median(this.samples.map((s) => s.rttMs));
  }

  get offsetMs(): number {
    return this.cachedOffset;
  }

  /** Median RTT of the window, or null before the first sample. */
  get rttMs(): number | null {
    return this.cachedRtt;
  }

  get sampleCount(): number {
    return this.samples.length;
  }

  /** Current server time estimate in ms since epoch. */
  serverNow(): number {
    return this.nowFn() + this.cachedOffset;
  }

  reset(): void {
    this.samples.length = 0;
    this.cachedOffset = 0;
    this.cachedRtt = null;
  }
}

export function median(values: readonly number[]): number {
  if (values.length === 0) return 0;
  const sorted = [...values].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 0 ? (sorted[mid - 1]! + sorted[mid]!) / 2 : sorted[mid]!;
}
