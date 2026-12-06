import type { ErrorCode } from "../errors";
import { createCommandId } from "../ids";
import type { PlaybackReadyRequest } from "../schemas/payloads";
import type { PlaybackState } from "../schemas/playback";
import { mediaUrlFor } from "../schemas/playback";
import {
  DEFAULT_DRIFT_THRESHOLDS,
  SeekLimiter,
  decideCorrection,
  type DriftThresholds,
} from "../sync/drift";
import { driftMs, expectedPosition } from "../sync/position";
import { SerialQueue } from "./serial-queue";
import { PlayerError, type PlayerEvent, type VideoPlayerAdapter } from "./types";

export type PlaybackCommand =
  | {
      type: "play" | "pause" | "seek";
      commandId: string;
      baseRevision: number;
      positionSeconds: number;
    }
  | { type: "rate"; commandId: string; baseRevision: number; playbackRate: number }
  | {
      type: "media";
      commandId: string;
      baseRevision: number;
      mediaId: string;
      title: string | null;
      positionSeconds: number;
      playing: boolean;
    };

export type CommandOutcome =
  { ok: true; state: PlaybackState } | { ok: false; code: ErrorCode; state: PlaybackState | null };

/** Connection between the controller and the room (socket, extension messaging, …). */
export interface SyncTransport {
  sendCommand(command: PlaybackCommand): Promise<CommandOutcome>;
  reportStatus(status: PlaybackReadyRequest): void;
  reportBuffering(buffering: boolean, mediaId: string | null): void;
  /** Current server time estimate (ms since epoch). */
  serverNow(): number;
}

export type SyncPhase =
  | "idle"
  | "unavailable"
  | "navigating"
  | "waiting-media"
  | "syncing"
  | "synced"
  | "drifting"
  | "buffering"
  | "blocked";

export interface SyncStatus {
  phase: SyncPhase;
  driftMs: number | null;
  revision: number;
  localMediaId: string | null;
  roomMediaId: string | null;
  autoplayBlocked: boolean;
  /** Set when a local action was reverted because only the host may control playback. */
  controlDenied: boolean;
  lastError: string | null;
}

export interface SyncControllerOptions {
  adapter: VideoPlayerAdapter;
  transport: SyncTransport;
  thresholds?: Partial<DriftThresholds>;
  autoSync?: boolean;
  /** Whether this participant may change room playback (host-only setting). */
  canControl?: () => boolean;
  /** Navigate the player to the room's media. */
  navigate?: (mediaId: string, mediaUrl: string | null) => void;
  tickIntervalMs?: number;
  bufferingDebounceMs?: number;
  statusIntervalMs?: number;
  /** Local events are not treated as user actions for this long after the player (re)loads. */
  initSettleMs?: number;
  onStatus?: (status: SyncStatus) => void;
}

interface PendingCommand {
  commandId: string;
  optimistic: PlaybackState;
}

/** Expected effect of one of our own player operations, used to recognise its events. */
interface Expectation {
  kind: "seek" | "play" | "pause" | "rate";
  value: number;
  expiresAt: number;
}

const EXPECTATION_TTL_MS = 15_000;
const SEEK_MATCH_TOLERANCE_S = 0.75;

/**
 * Keeps a local player in sync with the room's authoritative playback state.
 *
 * Feedback prevention is layered:
 * 1. State comparison — a local event only produces a command if the player now differs
 *    from the authoritative (or optimistic) state, so applying a remote change can never
 *    echo it back.
 * 2. Origin tracking — events caused by our own seeks/plays are matched against recorded
 *    expectations and consumed.
 * 3. Revisions and command ids — stale states are ignored, our own commands are recognised.
 * 4. Serialized execution — player operations never interleave.
 */
export class SyncController {
  private readonly adapter: VideoPlayerAdapter;
  private readonly transport: SyncTransport;
  private readonly thresholds: DriftThresholds;
  private readonly queue = new SerialQueue();
  private readonly seekLimiter: SeekLimiter;
  private readonly options: SyncControllerOptions;

  private authoritative: PlaybackState | null = null;
  private pending: PendingCommand | null = null;
  private expectations: Expectation[] = [];
  private applying = false;
  private reconcileQueued = false;
  private reconcileForce = false;
  private reconcileAfterPending = false;
  private correctionRate: number | null = null;
  private midDriftTicks = 0;
  private lastDrift: number | null = null;
  private settleUntil = 0;
  private navigatingTo: string | null = null;
  private navigatedAt = 0;
  private autoplayBlocked = false;
  private controlDenied = false;
  private lastError: string | null = null;
  private autoSync: boolean;

  private bufferTimer: ReturnType<typeof setTimeout> | null = null;
  private bufferReported = false;
  private tickTimer: ReturnType<typeof setInterval> | null = null;
  private lastStatusKey = "";
  private lastStatusAt = 0;
  private unsubscribe: (() => void) | null = null;
  private running = false;

  constructor(options: SyncControllerOptions) {
    this.options = options;
    this.adapter = options.adapter;
    this.transport = options.transport;
    this.thresholds = { ...DEFAULT_DRIFT_THRESHOLDS, ...options.thresholds };
    this.seekLimiter = new SeekLimiter(this.thresholds);
    this.autoSync = options.autoSync ?? true;
  }

  start(): void {
    if (this.running) return;
    this.running = true;
    this.unsubscribe = this.adapter.subscribe((event) => this.onPlayerEvent(event));
    this.tickTimer = setInterval(() => this.tick(), this.options.tickIntervalMs ?? 1_000);
    this.settleUntil = Date.now() + this.initSettleMs();
    this.reportStatus(true);
    if (this.authoritative) this.scheduleReconcile(false);
  }

  stop(): void {
    if (!this.running) return;
    this.running = false;
    this.unsubscribe?.();
    this.unsubscribe = null;
    if (this.tickTimer) clearInterval(this.tickTimer);
    this.tickTimer = null;
    if (this.bufferTimer) clearTimeout(this.bufferTimer);
    this.bufferTimer = null;
    if (this.correctionRate !== null && this.authoritative && this.adapter.isAvailable()) {
      const base = this.authoritative.playbackRate;
      this.correctionRate = null;
      void this.adapter.setPlaybackRate(base).catch(() => undefined);
    }
  }

  setAutoSync(enabled: boolean): void {
    this.autoSync = enabled;
    if (!enabled && this.correctionRate !== null) this.restoreRate();
  }

  /** Current authoritative state as known by the controller. */
  getState(): PlaybackState | null {
    return this.authoritative;
  }

  /** Feed an authoritative state from the server. Stale revisions are ignored. */
  applyRemoteState(
    state: PlaybackState,
    options: { force?: boolean; commandId?: string | null } = {},
  ): void {
    const current = this.authoritative;
    if (current && state.revision < current.revision) return;
    const isNew = !current || state.revision > current.revision;
    this.authoritative = state;
    // Our own command came back (as a broadcast or as the acknowledgement).
    if (
      this.pending &&
      (state.commandId === this.pending.commandId || options.commandId === this.pending.commandId)
    ) {
      this.pending = null;
    }
    if (isNew || options.force) this.scheduleReconcile(!!options.force);
    else this.reportStatus(false);
  }

  /** Re-align the player to the authoritative state even for small drift. */
  forceResync(state?: PlaybackState): void {
    this.autoplayBlocked = false;
    this.seekLimiter.relax(Date.now());
    if (state) this.applyRemoteState(state, { force: true });
    else this.scheduleReconcile(true);
  }

  getStatus(): SyncStatus {
    const s = this.authoritative;
    const localMediaId = this.adapter.getMediaId();
    return {
      phase: this.computePhase(),
      driftMs: this.lastDrift,
      revision: s?.revision ?? 0,
      localMediaId,
      roomMediaId: s?.mediaId ?? null,
      autoplayBlocked: this.autoplayBlocked,
      controlDenied: this.controlDenied,
      lastError: this.lastError,
    };
  }

  // -------------------------------------------------------------------------
  // Local player events
  // -------------------------------------------------------------------------

  private onPlayerEvent(event: PlayerEvent): void {
    switch (event.type) {
      case "buffering":
        this.handleBuffering(event.buffering);
        this.reportStatus(true);
        return;
      case "availability":
        if (event.available) {
          this.settleUntil = Date.now() + this.initSettleMs();
          this.scheduleReconcile(false);
          this.maybeProposeMedia();
        }
        this.reportStatus(true);
        return;
      case "media":
        this.settleUntil = Date.now() + this.initSettleMs();
        this.correctionRate = null;
        this.lastDrift = null;
        this.reportStatus(true);
        this.handleMediaChange();
        return;
      case "ended":
        return;
      default:
        break;
    }

    if (this.consumeExpectation(event)) return;
    if (this.applying) return; // State is re-evaluated once the remote change is applied.
    this.evaluateLocalChange(event.type);
  }

  private consumeExpectation(event: PlayerEvent): boolean {
    const now = Date.now();
    this.expectations = this.expectations.filter((e) => e.expiresAt > now);
    const index = this.expectations.findIndex((e) => {
      switch (event.type) {
        case "seeked":
          return e.kind === "seek" && Math.abs(event.time - e.value) <= SEEK_MATCH_TOLERANCE_S;
        case "play":
          return e.kind === "play";
        case "pause":
          return e.kind === "pause";
        case "ratechange":
          return e.kind === "rate" && Math.abs(event.rate - e.value) < 0.001;
        default:
          return false;
      }
    });
    if (index === -1) return false;
    this.expectations.splice(index, 1);
    // A late event from our own seek may leave us out of sync; let the tick/reconcile fix it.
    if (event.type === "seeked" && !this.applying) this.scheduleReconcile(false);
    return true;
  }

  private expect(kind: Expectation["kind"], value = 0): void {
    this.expectations.push({ kind, value, expiresAt: Date.now() + EXPECTATION_TTL_MS });
  }

  private evaluateLocalChange(kind: "play" | "pause" | "seeked" | "ratechange"): void {
    const state = this.effectiveState();
    if (!state || !this.adapter.isAvailable()) return;
    const localMedia = this.adapter.getMediaId();
    if (!state.mediaId || localMedia !== state.mediaId) return;

    // Right after the player loads, its own autoplay/resume behaviour is not a user action.
    if (Date.now() < this.settleUntil) {
      this.scheduleReconcile(true);
      return;
    }

    const paused = this.adapter.isPaused();
    const time = this.adapter.getCurrentTime();
    const rate = this.adapter.getPlaybackRate();

    if (paused === state.playing) {
      this.issue({ type: paused ? "pause" : "play", positionSeconds: time });
      return;
    }

    if (kind === "seeked" || kind === "play" || kind === "pause") {
      const expected = expectedPosition(state, this.transport.serverNow());
      const drift = Math.abs(driftMs(time, expected));
      const threshold = state.playing ? this.thresholds.seekAboveMs : this.thresholds.ignoreBelowMs;
      if (drift > threshold) {
        this.issue({ type: "seek", positionSeconds: time });
        return;
      }
    }

    if (kind === "ratechange") {
      if (this.correctionRate !== null && Math.abs(rate - this.correctionRate) < 0.001) return;
      if (Math.abs(rate - state.playbackRate) >= 0.001) {
        this.correctionRate = null;
        this.issue({ type: "rate", playbackRate: rate });
      }
    }
  }

  private handleMediaChange(): void {
    const localMedia = this.adapter.getMediaId();
    const state = this.authoritative;
    if (!localMedia) return;
    if (state?.mediaId === localMedia) {
      this.navigatingTo = null;
      this.scheduleReconcile(true);
      return;
    }
    this.maybeProposeMedia();
  }

  /** The user opened different media locally: propose it to the room (or go back). */
  private maybeProposeMedia(): void {
    const state = this.authoritative;
    const localMedia = this.adapter.getMediaId();
    if (!state || !localMedia || state.mediaId === localMedia) return;
    if (!this.adapter.isAvailable()) return; // Wait until the player has loaded (resume position known).
    if (this.pending) return;
    if (
      this.navigatingTo &&
      this.navigatingTo === state.mediaId &&
      Date.now() - this.navigatedAt < 15_000
    ) {
      return; // We are on our way to the room's media.
    }
    this.issue({
      type: "media",
      mediaId: localMedia,
      title: this.adapter.getTitle(),
      positionSeconds: this.adapter.getCurrentTime(),
      playing: !this.adapter.isPaused(),
    });
  }

  private issue(
    partial:
      | { type: "play" | "pause" | "seek"; positionSeconds: number }
      | { type: "rate"; playbackRate: number }
      | {
          type: "media";
          mediaId: string;
          title: string | null;
          positionSeconds: number;
          playing: boolean;
        },
  ): void {
    const base = this.authoritative;
    if (!base) return;
    if (this.options.canControl && !this.options.canControl()) {
      this.controlDenied = true;
      this.reportStatus(true);
      this.scheduleReconcile(true);
      return;
    }
    this.controlDenied = false;

    const commandId = createCommandId();
    const command = { ...partial, commandId, baseRevision: base.revision } as PlaybackCommand;
    this.pending = { commandId, optimistic: this.optimisticState(base, command) };

    this.transport.sendCommand(command).then(
      (outcome) => {
        if (this.pending?.commandId === commandId) this.pending = null;
        if (outcome.ok) {
          this.applyRemoteState(outcome.state, { commandId });
        } else if (outcome.state) {
          this.applyRemoteState(outcome.state, { force: true });
        } else {
          this.lastError = outcome.code;
          this.scheduleReconcile(true);
        }
        this.flushAfterPending();
      },
      (error: unknown) => {
        if (this.pending?.commandId === commandId) this.pending = null;
        this.lastError = error instanceof Error ? error.message : String(error);
        this.scheduleReconcile(true);
        this.flushAfterPending();
      },
    );
  }

  private flushAfterPending(): void {
    if (this.reconcileAfterPending && !this.pending) {
      this.reconcileAfterPending = false;
      this.scheduleReconcile(false);
    }
  }

  private optimisticState(base: PlaybackState, command: PlaybackCommand): PlaybackState {
    const now = this.transport.serverNow();
    const anchored = { ...base, positionSeconds: expectedPosition(base, now), updatedAt: now };
    switch (command.type) {
      case "play":
        return { ...anchored, playing: true, positionSeconds: command.positionSeconds };
      case "pause":
        return { ...anchored, playing: false, positionSeconds: command.positionSeconds };
      case "seek":
        return { ...anchored, positionSeconds: command.positionSeconds };
      case "rate":
        return { ...anchored, playbackRate: command.playbackRate };
      case "media":
        return {
          ...anchored,
          mediaId: command.mediaId,
          mediaUrl: mediaUrlFor(command.mediaId),
          title: command.title,
          positionSeconds: command.positionSeconds,
          playing: command.playing,
        };
    }
  }

  private effectiveState(): PlaybackState | null {
    return this.pending?.optimistic ?? this.authoritative;
  }

  // -------------------------------------------------------------------------
  // Applying the authoritative state
  // -------------------------------------------------------------------------

  private scheduleReconcile(force: boolean): void {
    this.reconcileForce ||= force;
    if (this.reconcileQueued) return;
    this.reconcileQueued = true;
    void this.queue.run(async () => {
      this.reconcileQueued = false;
      const f = this.reconcileForce;
      this.reconcileForce = false;
      await this.reconcile(f);
    });
  }

  private async reconcile(force: boolean): Promise<void> {
    const state = this.authoritative;
    if (!state || !this.running) return;
    if (this.pending) {
      this.reconcileAfterPending = true;
      return;
    }
    if (!this.adapter.isAvailable()) {
      this.reportStatus(true);
      return;
    }

    const localMedia = this.adapter.getMediaId();
    if (state.mediaId && localMedia !== state.mediaId) {
      const now = Date.now();
      if (this.navigatingTo !== state.mediaId || now - this.navigatedAt > 15_000) {
        this.navigatingTo = state.mediaId;
        this.navigatedAt = now;
        this.options.navigate?.(state.mediaId, state.mediaUrl);
      }
      this.reportStatus(true);
      return;
    }
    if (!state.mediaId) {
      // The room has no media yet: offer ours. Covers players that finished loading before the
      // controller subscribed, whose media/availability events were never observed.
      this.maybeProposeMedia();
      this.reportStatus(true);
      return;
    }

    this.applying = true;
    try {
      if (
        this.correctionRate === null &&
        Math.abs(this.adapter.getPlaybackRate() - state.playbackRate) >= 0.001
      ) {
        this.expect("rate", state.playbackRate);
        await this.adapter.setPlaybackRate(state.playbackRate);
      }

      const expected = expectedPosition(state, this.transport.serverNow());
      const drift = driftMs(this.adapter.getCurrentTime(), expected);
      const threshold =
        state.playing && !force ? this.thresholds.seekAboveMs : this.thresholds.ignoreBelowMs;
      if (Math.abs(drift) > threshold) {
        await this.seekTo(expectedPosition(state, this.transport.serverNow()));
      }

      if (state.playing && this.adapter.isPaused()) {
        this.expect("play");
        await this.adapter.play();
      } else if (!state.playing && !this.adapter.isPaused()) {
        this.expect("pause");
        await this.adapter.pause();
        const pausedDrift = driftMs(this.adapter.getCurrentTime(), state.positionSeconds);
        if (Math.abs(pausedDrift) > this.thresholds.ignoreBelowMs)
          await this.seekTo(state.positionSeconds);
      }
      this.autoplayBlocked = false;
      this.lastError = null;
    } catch (error) {
      if (error instanceof PlayerError && error.code === "autoplay-blocked") {
        this.autoplayBlocked = true;
      } else {
        this.lastError = error instanceof Error ? error.message : String(error);
      }
    } finally {
      this.applying = false;
    }
    this.lastDrift = this.measureDrift();
    this.reportStatus(true);
  }

  private async seekTo(position: number): Promise<void> {
    this.expect("seek", position);
    await this.adapter.seek(position);
  }

  // -------------------------------------------------------------------------
  // Periodic drift correction
  // -------------------------------------------------------------------------

  private tick(): void {
    const state = this.authoritative;
    if (!state || !state.mediaId || this.applying || this.pending) {
      this.reportStatus(false);
      return;
    }
    if (!this.adapter.isAvailable() || this.adapter.getMediaId() !== state.mediaId) {
      this.reportStatus(false);
      return;
    }

    // Missed divergence (no event fired, e.g. autoplay policy): re-apply the state.
    if (
      this.adapter.isPaused() === state.playing &&
      !this.autoplayBlocked &&
      Date.now() >= this.settleUntil
    ) {
      this.scheduleReconcile(false);
      return;
    }

    if (!state.playing || this.adapter.isPaused() || this.adapter.isBuffering()) {
      this.midDriftTicks = 0;
      this.lastDrift = state.playing ? this.lastDrift : this.measureDrift();
      this.reportStatus(false);
      return;
    }

    const drift = this.measureDrift();
    this.lastDrift = drift;
    const magnitude = drift === null ? 0 : Math.abs(drift);
    if (drift === null || !this.autoSync) {
      this.reportStatus(false);
      return;
    }

    const inMidBand =
      magnitude >= this.thresholds.ignoreBelowMs && magnitude <= this.thresholds.seekAboveMs;
    this.midDriftTicks = inMidBand ? this.midDriftTicks + 1 : 0;
    if (magnitude < this.thresholds.ignoreBelowMs) this.seekLimiter.relax(Date.now());

    const decision = decideCorrection({
      driftMs: drift,
      baseRate: state.playbackRate,
      strategy: this.adapter.midDriftStrategy,
      correcting: this.correctionRate !== null,
      midDriftTicks: this.midDriftTicks,
      thresholds: this.thresholds,
    });

    switch (decision.kind) {
      case "seek":
        if (this.seekLimiter.canSeek(Date.now())) {
          this.seekLimiter.record(Date.now());
          this.midDriftTicks = 0;
          if (this.correctionRate !== null) this.restoreRate();
          this.scheduleCorrectiveSeek();
        }
        break;
      case "rate":
        if (
          this.correctionRate === null ||
          Math.abs(this.correctionRate - decision.rate) >= 0.001
        ) {
          this.correctionRate = decision.rate;
          const rate = decision.rate;
          void this.queue.run(async () => {
            this.expect("rate", rate);
            await this.adapter.setPlaybackRate(rate).catch(() => undefined);
          });
        }
        break;
      case "restore-rate":
        this.restoreRate();
        break;
      case "none":
        break;
    }
    this.reportStatus(false);
  }

  private scheduleCorrectiveSeek(): void {
    void this.queue.run(async () => {
      const state = this.authoritative;
      if (!state || this.pending || !this.adapter.isAvailable()) return;
      this.applying = true;
      try {
        await this.seekTo(expectedPosition(state, this.transport.serverNow()));
      } catch (error) {
        this.lastError = error instanceof Error ? error.message : String(error);
      } finally {
        this.applying = false;
      }
    });
  }

  private restoreRate(): void {
    this.correctionRate = null;
    const base = this.authoritative?.playbackRate ?? 1;
    void this.queue.run(async () => {
      if (!this.adapter.isAvailable()) return;
      this.expect("rate", base);
      await this.adapter.setPlaybackRate(base).catch(() => undefined);
    });
  }

  private measureDrift(): number | null {
    const state = this.authoritative;
    if (!state || !state.mediaId || !this.adapter.isAvailable()) return null;
    if (this.adapter.getMediaId() !== state.mediaId) return null;
    return driftMs(
      this.adapter.getCurrentTime(),
      expectedPosition(state, this.transport.serverNow()),
    );
  }

  // -------------------------------------------------------------------------
  // Buffering and status
  // -------------------------------------------------------------------------

  private handleBuffering(buffering: boolean): void {
    if (buffering) {
      if (this.bufferTimer || this.bufferReported) return;
      this.bufferTimer = setTimeout(() => {
        this.bufferTimer = null;
        if (this.adapter.isBuffering()) {
          this.bufferReported = true;
          this.transport.reportBuffering(true, this.adapter.getMediaId());
        }
      }, this.options.bufferingDebounceMs ?? 1_500);
      return;
    }
    if (this.bufferTimer) {
      clearTimeout(this.bufferTimer);
      this.bufferTimer = null;
    }
    if (this.bufferReported) {
      this.bufferReported = false;
      this.transport.reportBuffering(false, this.adapter.getMediaId());
    }
  }

  private computePhase(): SyncPhase {
    const state = this.authoritative;
    if (!state) return "idle";
    if (!this.adapter.isAvailable()) return "unavailable";
    if (this.autoplayBlocked) return "blocked";
    const local = this.adapter.getMediaId();
    if (!state.mediaId) return "waiting-media";
    if (local !== state.mediaId) return "navigating";
    if (this.bufferReported || this.adapter.isBuffering()) return "buffering";
    if (this.applying || this.pending) return "syncing";
    if (this.lastDrift !== null && Math.abs(this.lastDrift) > this.thresholds.ignoreBelowMs)
      return "drifting";
    return "synced";
  }

  private reportStatus(immediate: boolean): void {
    const status = this.getStatus();
    this.options.onStatus?.(status);

    const available = this.adapter.isAvailable();
    const mediaId = this.adapter.getMediaId();
    const roomMedia = this.authoritative?.mediaId ?? null;
    const ready =
      available &&
      !!mediaId &&
      (roomMedia === null || roomMedia === mediaId) &&
      !this.adapter.isBuffering();
    const report: PlaybackReadyRequest = {
      available,
      ready,
      mediaId,
      title: this.adapter.getTitle(),
      driftMs: status.driftMs === null ? null : Math.round(status.driftMs),
    };
    const key = `${report.available}|${report.ready}|${report.mediaId}|${report.title}`;
    const now = Date.now();
    const interval = this.options.statusIntervalMs ?? 5_000;
    if (
      key !== this.lastStatusKey ||
      (immediate && now - this.lastStatusAt > 500) ||
      now - this.lastStatusAt >= interval
    ) {
      this.lastStatusKey = key;
      this.lastStatusAt = now;
      this.transport.reportStatus(report);
    }
  }

  private initSettleMs(): number {
    return this.options.initSettleMs ?? 2_000;
  }
}
