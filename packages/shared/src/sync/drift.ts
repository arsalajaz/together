export interface DriftThresholds {
  /** Drift below this is ignored. */
  ignoreBelowMs: number;
  /** Drift above this is corrected by seeking immediately. */
  seekAboveMs: number;
  /** Rate correction stops once drift falls below this (hysteresis, < ignoreBelowMs). */
  settleBelowMs: number;
  /** Relative rate change used for gradual correction, e.g. 0.05 → 0.95×/1.05×. */
  rateAdjustment: number;
  /** Minimum time between two corrective seeks. */
  minSeekIntervalMs: number;
  /** Corrective seeks allowed within `seekBudgetWindowMs` before backing off. */
  seekBudget: number;
  seekBudgetWindowMs: number;
  /** Consecutive drift samples in the mid band required before a controlled seek. */
  midDriftPersistTicks: number;
}

export const DEFAULT_DRIFT_THRESHOLDS: DriftThresholds = {
  ignoreBelowMs: 250,
  seekAboveMs: 1_000,
  settleBelowMs: 80,
  rateAdjustment: 0.05,
  minSeekIntervalMs: 3_000,
  seekBudget: 4,
  seekBudgetWindowMs: 60_000,
  midDriftPersistTicks: 4,
};

export type MidDriftStrategy = "rate" | "seek" | "ignore";

export type CorrectionDecision =
  | { kind: "none" }
  | { kind: "rate"; rate: number }
  | { kind: "restore-rate" }
  | { kind: "seek"; reason: "large" | "persistent" };

export interface CorrectionInput {
  driftMs: number;
  /** Rate the room is playing at (authoritative). */
  baseRate: number;
  /** How the player corrects drift between ignoreBelowMs and seekAboveMs. */
  strategy: MidDriftStrategy;
  /** True while a rate correction is in progress. */
  correcting: boolean;
  /** Consecutive ticks (including this one) with drift in the mid band. */
  midDriftTicks: number;
  thresholds?: DriftThresholds;
}

/**
 * Pure drift-correction policy.
 *
 * | |drift|               | behaviour                                                |
 * |-----------------------|----------------------------------------------------------|
 * | < ignoreBelowMs       | nothing (or finish an active rate correction)            |
 * | ignore … seekAboveMs  | "rate": gradual rate change; "seek": controlled seek once |
 * |                       | the drift persisted; "ignore": nothing                   |
 * | > seekAboveMs         | seek to the authoritative position                       |
 */
export function decideCorrection(input: CorrectionInput): CorrectionDecision {
  const t = input.thresholds ?? DEFAULT_DRIFT_THRESHOLDS;
  const magnitude = Math.abs(input.driftMs);

  if (magnitude > t.seekAboveMs) return { kind: "seek", reason: "large" };

  if (input.correcting) {
    if (magnitude < t.settleBelowMs || input.strategy !== "rate") return { kind: "restore-rate" };
    // Overshoot protection: the direction follows the current sign of the drift.
    return { kind: "rate", rate: correctionRate(input.driftMs, input.baseRate, t) };
  }

  if (magnitude < t.ignoreBelowMs) return { kind: "none" };

  switch (input.strategy) {
    case "rate":
      return { kind: "rate", rate: correctionRate(input.driftMs, input.baseRate, t) };
    case "seek":
      return input.midDriftTicks >= t.midDriftPersistTicks
        ? { kind: "seek", reason: "persistent" }
        : { kind: "none" };
    case "ignore":
      return { kind: "none" };
  }
}

export function correctionRate(drift: number, baseRate: number, t: DriftThresholds): number {
  // Local ahead (positive drift) → slow down; behind → speed up.
  const factor = drift > 0 ? 1 - t.rateAdjustment : 1 + t.rateAdjustment;
  return round3(baseRate * factor);
}

function round3(value: number): number {
  return Math.round(value * 1000) / 1000;
}

/**
 * Tracks corrective seeks to prevent oscillation: enforces a minimum interval and a budget
 * per window, doubling the interval after the budget is exhausted.
 */
export class SeekLimiter {
  private readonly history: number[] = [];
  private backoffMultiplier = 1;

  constructor(private readonly thresholds: DriftThresholds = DEFAULT_DRIFT_THRESHOLDS) {}

  canSeek(now: number): boolean {
    this.prune(now);
    const last = this.history[this.history.length - 1];
    const interval = this.thresholds.minSeekIntervalMs * this.backoffMultiplier;
    if (last !== undefined && now - last < interval) return false;
    return true;
  }

  record(now: number): void {
    this.prune(now);
    this.history.push(now);
    if (this.history.length >= this.thresholds.seekBudget) {
      this.backoffMultiplier = Math.min(this.backoffMultiplier * 2, 16);
    }
  }

  /** Call when the player has been in sync for a while. */
  relax(now: number): void {
    this.prune(now);
    if (this.history.length === 0) this.backoffMultiplier = 1;
  }

  private prune(now: number): void {
    while (this.history.length > 0 && now - this.history[0]! > this.thresholds.seekBudgetWindowMs) {
      this.history.shift();
    }
  }
}
