import {
  PlayerError,
  type PlayerEvent,
  type PlayerEventListener,
  type VideoPlayerAdapter,
} from "./types";

// HTMLMediaElement.readyState values (constants are not available in non-DOM test envs).
const HAVE_METADATA = 1;
const HAVE_FUTURE_DATA = 3;

export interface Html5AdapterOptions {
  /** Fixed element to control. */
  video?: HTMLVideoElement;
  /** Locates the element to control; re-evaluated by {@link Html5VideoAdapter.refresh}. */
  findVideo?: () => HTMLVideoElement | null;
  getMediaId?: () => string | null;
  getTitle?: () => string | null;
  midDriftStrategy?: VideoPlayerAdapter["midDriftStrategy"];
  seekTimeoutMs?: number;
}

/**
 * Adapter for a standard HTMLVideoElement. Subclasses (e.g. Netflix) override element
 * discovery, media identification and seeking.
 */
export class Html5VideoAdapter implements VideoPlayerAdapter {
  protected video: HTMLVideoElement | null = null;
  private readonly listeners = new Set<PlayerEventListener>();
  private elementAbort: AbortController | null = null;
  private buffering = false;
  private lastMediaId: string | null = null;
  private lastAvailable = false;
  private destroyed = false;
  readonly midDriftStrategy: VideoPlayerAdapter["midDriftStrategy"];

  constructor(protected readonly options: Html5AdapterOptions = {}) {
    this.midDriftStrategy = options.midDriftStrategy ?? "rate";
  }

  async initialize(): Promise<void> {
    this.destroyed = false;
    this.refresh();
  }

  destroy(): void {
    this.destroyed = true;
    this.detach();
    this.listeners.clear();
  }

  /** Re-resolves the controlled element and emits media/availability changes. */
  refresh(): void {
    if (this.destroyed) return;
    const next = this.findVideo();
    if (next !== this.video) this.attach(next);
    this.checkMedia();
    this.checkAvailability();
  }

  protected findVideo(): HTMLVideoElement | null {
    if (this.options.findVideo) return this.options.findVideo();
    return this.options.video ?? null;
  }

  isAvailable(): boolean {
    const v = this.video;
    return !!v && v.isConnected && v.readyState >= HAVE_METADATA && Number.isFinite(v.duration);
  }

  getMediaId(): string | null {
    return this.options.getMediaId?.() ?? null;
  }

  getTitle(): string | null {
    return this.options.getTitle?.() ?? null;
  }

  getCurrentTime(): number {
    return this.video?.currentTime ?? 0;
  }

  getDuration(): number {
    const d = this.video?.duration ?? 0;
    return Number.isFinite(d) ? d : 0;
  }

  getPlaybackRate(): number {
    return this.video?.playbackRate ?? 1;
  }

  isPaused(): boolean {
    return this.video?.paused ?? true;
  }

  isBuffering(): boolean {
    const v = this.video;
    if (!v) return false;
    return this.buffering || (!v.paused && (v.seeking || v.readyState < HAVE_FUTURE_DATA));
  }

  async play(): Promise<void> {
    const v = this.requireVideo();
    try {
      await v.play();
    } catch (error) {
      if (error instanceof DOMException && error.name === "NotAllowedError") {
        throw new PlayerError(
          "autoplay-blocked",
          "The browser blocked playback until you interact with the page.",
        );
      }
      throw new PlayerError("failed", error instanceof Error ? error.message : String(error));
    }
  }

  async pause(): Promise<void> {
    this.requireVideo().pause();
  }

  async seek(time: number): Promise<void> {
    const v = this.requireVideo();
    const duration = this.getDuration();
    const target =
      duration > 0 ? Math.min(Math.max(0, time), Math.max(0, duration - 0.25)) : Math.max(0, time);
    await this.performSeek(v, target);
  }

  /** Default seek: set currentTime and wait for `seeked`. */
  protected async performSeek(video: HTMLVideoElement, time: number): Promise<void> {
    const done = waitForMediaEvent(video, "seeked", this.options.seekTimeoutMs ?? 8_000);
    video.currentTime = time;
    await done;
  }

  async setPlaybackRate(rate: number): Promise<void> {
    this.requireVideo().playbackRate = rate;
  }

  subscribe(listener: PlayerEventListener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  protected emit(event: PlayerEvent): void {
    for (const listener of [...this.listeners]) {
      try {
        listener(event);
      } catch (error) {
        console.error("[together] player listener failed", error);
      }
    }
  }

  protected requireVideo(): HTMLVideoElement {
    if (!this.video || !this.video.isConnected) {
      throw new PlayerError("unavailable", "No video player is available.");
    }
    return this.video;
  }

  private attach(video: HTMLVideoElement | null): void {
    this.detach();
    this.video = video;
    this.buffering = false;
    if (!video) return;

    const abort = new AbortController();
    this.elementAbort = abort;
    const on = (type: string, handler: () => void) =>
      video.addEventListener(type, handler, { signal: abort.signal });

    on("play", () => this.emit({ type: "play" }));
    on("pause", () => {
      this.setBuffering(false);
      this.emit({ type: "pause" });
    });
    on("seeked", () => this.emit({ type: "seeked", time: video.currentTime }));
    on("ratechange", () => this.emit({ type: "ratechange", rate: video.playbackRate }));
    on("waiting", () => this.setBuffering(true));
    const maybeDoneBuffering = () => {
      if (video.readyState >= HAVE_FUTURE_DATA) this.setBuffering(false);
    };
    on("playing", maybeDoneBuffering);
    on("canplay", maybeDoneBuffering);
    on("canplaythrough", maybeDoneBuffering);
    on("ended", () => this.emit({ type: "ended" }));
    const recheck = () => {
      this.checkMedia();
      this.checkAvailability();
    };
    on("loadedmetadata", recheck);
    on("durationchange", recheck);
    on("emptied", recheck);
  }

  private detach(): void {
    this.elementAbort?.abort();
    this.elementAbort = null;
    this.video = null;
  }

  private setBuffering(buffering: boolean): void {
    if (this.buffering === buffering) return;
    this.buffering = buffering;
    this.emit({ type: "buffering", buffering });
  }

  private checkMedia(): void {
    const mediaId = this.getMediaId();
    if (mediaId !== this.lastMediaId) {
      this.lastMediaId = mediaId;
      this.emit({ type: "media", mediaId, title: this.getTitle() });
    }
  }

  private checkAvailability(): void {
    const available = this.isAvailable();
    if (available !== this.lastAvailable) {
      this.lastAvailable = available;
      this.emit({ type: "availability", available });
    }
  }
}

/** Resolves on the next `type` event, rejects with PlayerError("seek-timeout") after timeoutMs. */
export function waitForMediaEvent(
  target: EventTarget,
  type: string,
  timeoutMs: number,
): Promise<void> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      target.removeEventListener(type, onEvent);
      reject(new PlayerError("seek-timeout", `Timed out waiting for ${type}`));
    }, timeoutMs);
    const onEvent = () => {
      clearTimeout(timer);
      resolve();
    };
    target.addEventListener(type, onEvent, { once: true });
  });
}
