/** Configuration read on the server at request time and passed to the client. */
export interface RuntimeConfig {
  socketUrl: string;
  webUrl: string;
  harnessEnabled: boolean;
}

export function readRuntimeConfig(): RuntimeConfig {
  const webUrl = process.env.PUBLIC_WEB_URL ?? "http://localhost:3000";
  return {
    socketUrl: process.env.PUBLIC_SOCKET_URL ?? "http://localhost:4000",
    webUrl: webUrl.replace(/\/+$/, ""),
    harnessEnabled:
      process.env.ENABLE_TEST_HARNESS === "true" || process.env.NODE_ENV !== "production",
  };
}
