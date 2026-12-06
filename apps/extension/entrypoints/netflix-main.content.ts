import {
  PAGE_REQUEST_EVENT,
  PAGE_RESPONSE_EVENT,
  parsePageRequest,
  type PageResponseDetail,
} from "@/lib/netflix-page";

/**
 * Page-world helper for seeking. Setting `video.currentTime` directly breaks Netflix's player, so
 * seeks go through the player object Netflix exposes on `window.netflix`. That interface is
 * undocumented: every access is feature-detected and failures are reported, never assumed away.
 */

interface NetflixPlayer {
  seek(timeMs: number): void;
}

interface NetflixVideoPlayerApi {
  getAllPlayerSessionIds(): string[];
  getVideoPlayerBySessionId(id: string): unknown;
}

function findPlayer(): NetflixPlayer | null {
  try {
    const root = (
      window as unknown as {
        netflix?: {
          appContext?: { state?: { playerApp?: { getAPI?: () => { videoPlayer?: unknown } } } };
        };
      }
    ).netflix;
    const api = root?.appContext?.state?.playerApp?.getAPI?.()?.videoPlayer as
      Partial<NetflixVideoPlayerApi> | undefined;
    if (
      !api ||
      typeof api.getAllPlayerSessionIds !== "function" ||
      typeof api.getVideoPlayerBySessionId !== "function"
    )
      return null;
    const ids = api.getAllPlayerSessionIds();
    // Prefer the main watch session over preview/billboard sessions.
    const id = ids.find((value) => value.startsWith("watch")) ?? ids[ids.length - 1];
    const player = id
      ? (api.getVideoPlayerBySessionId(id) as Partial<NetflixPlayer> | undefined)
      : undefined;
    return player && typeof player.seek === "function" ? (player as NetflixPlayer) : null;
  } catch {
    return null;
  }
}

export default defineContentScript({
  matches: ["https://www.netflix.com/*"],
  world: "MAIN",
  runAt: "document_start",
  main() {
    window.addEventListener(PAGE_REQUEST_EVENT, (event) => {
      const request = parsePageRequest((event as CustomEvent<unknown>).detail);
      if (!request) return;
      const respond = (response: PageResponseDetail) =>
        window.dispatchEvent(
          new CustomEvent(PAGE_RESPONSE_EVENT, { detail: JSON.stringify(response) }),
        );
      const player = findPlayer();
      if (!player) {
        respond({ id: request.id, ok: false, error: "Netflix player interface not found" });
        return;
      }
      try {
        if (request.action === "seek") player.seek(Math.round(request.timeMs ?? 0));
        respond({ id: request.id, ok: true });
      } catch (error) {
        respond({
          id: request.id,
          ok: false,
          error: error instanceof Error ? error.message : "Seek failed",
        });
      }
    });
  },
});
