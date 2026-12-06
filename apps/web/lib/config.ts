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
