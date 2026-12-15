/** Configuration read on the server at request time and passed to the client. */
export interface RuntimeConfig {
  socketUrl: string;
  webUrl: string;
  harnessEnabled: boolean;
}

export function readRuntimeConfig(
  env: Record<string, string | undefined> = process.env,
): RuntimeConfig {
  const webUrl = (env.PUBLIC_WEB_URL ?? "http://localhost:3000").replace(/\/+$/, "");
  const production = env.NODE_ENV === "production";
  return {
    // In production the signaling server is reached through this app's own origin (`/socket.io`
    // is proxied to it), so the socket URL defaults to the web URL. Development runs the server
    // separately on port 4000.
    socketUrl: env.PUBLIC_SOCKET_URL || (production ? webUrl : "http://localhost:4000"),
    webUrl,
    harnessEnabled: env.ENABLE_TEST_HARNESS === "true" || !production,
  };
}

/** LiveKit Cloud domains: a project's clients are moved between regional hosts under them. */
const LIVEKIT_CLOUD_DOMAINS = ["livekit.cloud", "livekit.run"];

/**
 * Content Security Policy `connect-src` entries for the LiveKit server that larger calls use
 * (`LIVEKIT_URL`, read on the server only): its WebSocket and its HTTP API on the same host.
 */
export function liveKitConnectSources(liveKitUrl: string | undefined): string[] {
  if (!liveKitUrl) return [];
  let url: URL;
  try {
    url = new URL(liveKitUrl);
  } catch {
    return [];
  }
  if (url.protocol !== "wss:" && url.protocol !== "ws:") return [];
  const secure = url.protocol === "wss:";
  const cloud = LIVEKIT_CLOUD_DOMAINS.find((domain) => url.hostname.endsWith(`.${domain}`));
  const host = cloud ? `*.${cloud}` : url.host;
  return [`${secure ? "wss" : "ws"}://${host}`, `${secure ? "https" : "http"}://${host}`];
}
