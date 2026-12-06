/** Netflix URL helpers shared by the background, content script and adapter. */

const WATCH_PATH = /^\/watch\/(\d{1,16})(?:[/?#]|$)/;

export function isNetflixUrl(url: string | undefined | null): boolean {
  if (!url) return false;
  try {
    return new URL(url).origin === "https://www.netflix.com";
  } catch {
    return false;
  }
}

/** `netflix:<id>` for a /watch/<id> URL, otherwise null. */
export function mediaIdFromUrl(url: string): string | null {
  try {
    const parsed = new URL(url);
    if (parsed.origin !== "https://www.netflix.com") return null;
    const match = WATCH_PATH.exec(parsed.pathname);
    return match ? `netflix:${match[1]}` : null;
  } catch {
    return null;
  }
}

/** Only navigate to well-formed Netflix watch URLs. */
export function safeWatchUrl(mediaUrl: string | null): string | null {
  return mediaUrl && mediaIdFromUrl(mediaUrl) ? mediaUrl : null;
}
