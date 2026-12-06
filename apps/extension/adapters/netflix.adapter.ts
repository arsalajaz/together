import { PlayerError } from "@together/shared/playback";
import {
  PAGE_REQUEST_EVENT,
  PAGE_RESPONSE_EVENT,
  parsePageResponse,
  type PageAction,
} from "@/lib/netflix-page";
import { mediaIdFromUrl } from "@/lib/netflix";
import { Html5VideoAdapter, waitForMediaEvent } from "./html5.adapter";

/** Talks to the page-world script (entrypoints/netflix-main.content.ts). */
export class NetflixPageBridge {
  private counter = 0;

  constructor(private readonly target: Window = window) {}

  async call(action: PageAction, timeMs?: number, timeoutMs = 1_500): Promise<void> {
    const id = `${Date.now().toString(36)}-${++this.counter}`;
    await new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => {
        cleanup();
        reject(new PlayerError("unavailable", "Netflix player did not respond"));
      }, timeoutMs);
      const onResponse = (event: Event) => {
        const response = parsePageResponse((event as CustomEvent<unknown>).detail);
        if (!response || response.id !== id) return;
        cleanup();
        if (response.ok) resolve();
        else reject(new PlayerError("unavailable", response.error ?? "Netflix player unavailable"));
      };
      const cleanup = () => {
        clearTimeout(timer);
        this.target.removeEventListener(PAGE_RESPONSE_EVENT, onResponse);
      };
      this.target.addEventListener(PAGE_RESPONSE_EVENT, onResponse);
      this.target.dispatchEvent(
        new CustomEvent(PAGE_REQUEST_EVENT, { detail: JSON.stringify({ id, action, timeMs }) }),
      );
    });
  }
}

interface VideoCandidate {
  inPlayer: boolean;
  area: number;
  readyState: number;
}

/**
 * Picks the main player among the page's videos: inside the watch player container when
 * possible, otherwise the largest loaded one. Preview/billboard videos are ignored because they
 * only appear outside /watch pages.
 */
export function pickPlayerVideo<T extends VideoCandidate>(candidates: readonly T[]): T | null {
  const inPlayer = candidates.filter((c) => c.inPlayer);
  const pool = inPlayer.length > 0 ? inPlayer : candidates.filter((c) => c.readyState > 0);
  return [...pool].sort((a, b) => b.area - a.area)[0] ?? null;
}

/** Reads "Show · Episode" from the player overlay when present. */
export function readNetflixTitle(doc: Document): string | null {
  const container = doc.querySelector('[data-uia="video-title"]');
  if (!container) return null;
  const parts = [...container.querySelectorAll("h4, span")]
    .map((el) => el.textContent?.replace(/\s+/g, " ").trim() ?? "")
    .filter(Boolean);
  const text = (
    parts.length > 0 ? parts.join(" · ") : (container.textContent ?? "").replace(/\s+/g, " ").trim()
  ).slice(0, 200);
  return text || null;
}

/**
 * Netflix adapter: standard HTMLMediaElement events and play/pause/playbackRate on the player's
 * <video> element, plus seeking through Netflix's player (feature-detected in the page world).
 */
export class NetflixAdapter extends Html5VideoAdapter {
  private titleCache: { mediaId: string | null; title: string } | null = null;

  constructor(
    private readonly page = new NetflixPageBridge(),
    private readonly doc: Document = document,
  ) {
    // Netflix offers 0.5×–1.5× playback itself, so small rate corrections are supported.
    super({ midDriftStrategy: "rate", seekTimeoutMs: 10_000 });
  }

  protected override findVideo(): HTMLVideoElement | null {
    if (!this.getMediaId()) return null;
    const videos = [...this.doc.querySelectorAll("video")];
    const candidates = videos.map((el) => ({
      el,
      inPlayer: !!el.closest('.watch-video, [data-uia="video-canvas"]'),
      area: el.clientWidth * el.clientHeight,
      readyState: el.readyState,
    }));
    return pickPlayerVideo(candidates)?.el ?? null;
  }

  override getMediaId(): string | null {
    return mediaIdFromUrl(this.doc.location.href);
  }

  override getTitle(): string | null {
    // The overlay hides while playing: remember the last title seen for this media.
    const mediaId = this.getMediaId();
    const title = readNetflixTitle(this.doc);
    if (title) this.titleCache = { mediaId, title };
    return title ?? (this.titleCache?.mediaId === mediaId ? this.titleCache.title : null);
  }

  /** Whether Netflix's player interface for seeking is reachable. */
  async probe(): Promise<boolean> {
    try {
      await this.page.call("probe");
      return true;
    } catch {
      return false;
    }
  }

  protected override async performSeek(video: HTMLVideoElement, time: number): Promise<void> {
    const done = waitForMediaEvent(video, "seeked", 10_000);
    try {
      await this.page.call("seek", time * 1000);
    } catch (error) {
      done.catch(() => undefined);
      throw error;
    }
    await done;
  }
}
