/** Normalized events emitted by a {@link VideoPlayerAdapter}. */
export type PlayerEvent =
  | { type: "play" }
  | { type: "pause" }
  | { type: "seeked"; time: number }
  | { type: "ratechange"; rate: number }
  | { type: "buffering"; buffering: boolean }
  /** The media (movie/episode) shown by the player changed. */
  | { type: "media"; mediaId: string | null; title: string | null }
  /** A controllable player appeared or disappeared (element replaced, navigation, …). */
  | { type: "availability"; available: boolean }
  | { type: "ended" };

export type PlayerEventListener = (event: PlayerEvent) => void;

/**
 * Abstraction over a controllable video player (HTML5 element, Netflix, …).
 * Implementations must not attach duplicate listeners and must release obsolete players.
 */
export interface VideoPlayerAdapter {
  initialize(): Promise<void>;
  destroy(): void;

  isAvailable(): boolean;
  getMediaId(): string | null;
  /** Human-readable title of the current media when reliably available. */
  getTitle(): string | null;
  getCurrentTime(): number;
  getDuration(): number;
  getPlaybackRate(): number;

  isPaused(): boolean;
  isBuffering(): boolean;

  play(): Promise<void>;
  pause(): Promise<void>;
  seek(time: number): Promise<void>;
  setPlaybackRate(rate: number): Promise<void>;

  /** How mid-range drift (250 ms – 1 s) is corrected on this player. */
  readonly midDriftStrategy: "rate" | "seek" | "ignore";

  subscribe(listener: PlayerEventListener): () => void;
}

export type PlayerErrorCode = "unavailable" | "autoplay-blocked" | "seek-timeout" | "failed";

export class PlayerError extends Error {
  constructor(
    readonly code: PlayerErrorCode,
    message?: string,
  ) {
    super(message ?? code);
    this.name = "PlayerError";
  }
}
