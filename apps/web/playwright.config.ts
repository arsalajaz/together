import { defineConfig, devices } from "@playwright/test";

const WEB_PORT = Number(process.env.E2E_WEB_PORT ?? 3100);
const SERVER_PORT = Number(process.env.E2E_SERVER_PORT ?? 4100);
const WEB_URL = `http://localhost:${WEB_PORT}`;
const SOCKET_URL = `http://localhost:${SERVER_PORT}`;
/** `dev` runs `next dev` (no build needed); the default serves the production build. */
const useDevServer = process.env.E2E_WEB_MODE === "dev";
/**
 * LiveKit, for the tests of calls of three or more (e2e/livekit.spec.ts, skipped without it).
 * Only these variables are passed on: export them before running the tests.
 */
const LIVEKIT_ENV = Object.fromEntries(
  ["LIVEKIT_URL", "LIVEKIT_API_KEY", "LIVEKIT_API_SECRET", "LIVEKIT_E2EE"].flatMap((name) =>
    process.env[name] ? [[name, process.env[name]!]] : [],
  ),
);

export default defineConfig({
  testDir: "./e2e",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 1 : 0,
  workers: process.env.CI ? 2 : undefined,
  timeout: 45_000,
  expect: { timeout: 10_000 },
  reporter: process.env.CI ? [["list"], ["html", { open: "never" }]] : "list",
  use: {
    baseURL: WEB_URL,
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
  },
  projects: [
    {
      name: "chromium",
      testIgnore: /extension\.spec\.ts/,
      use: {
        ...devices["Desktop Chrome"],
        channel: process.env.E2E_CHROME_CHANNEL || undefined,
        launchOptions: {
          args: [
            // Fake capture devices and an auto-accepted picker for getDisplayMedia.
            "--use-fake-ui-for-media-stream",
            "--use-fake-device-for-media-stream",
            "--auto-select-desktop-capture-source=Entire screen",
            "--autoplay-policy=no-user-gesture-required",
          ],
        },
      },
    },
    { name: "extension-build", testMatch: /extension\.setup\.ts/, timeout: 120_000 },
    {
      // Loads the built extension into Playwright's bundled Chromium (branded Chrome no longer
      // allows side-loading). Launches its own persistent contexts.
      name: "extension",
      testMatch: /extension\.spec\.ts/,
      dependencies: ["extension-build"],
      timeout: 120_000,
    },
  ],
  webServer: [
    {
      name: "server",
      command: "pnpm --dir ../server exec tsx src/index.ts",
      url: `${SOCKET_URL}/ready`,
      reuseExistingServer: !process.env.CI,
      timeout: 60_000,
      env: {
        NODE_ENV: "test",
        SERVER_PORT: String(SERVER_PORT),
        PUBLIC_WEB_URL: WEB_URL,
        IP_RATE_LIMIT_SCALE: "100",
        ROOM_MAX_PARTICIPANTS: "4",
        // Short grace so "participant left" flows finish within a test.
        PARTICIPANT_RECONNECT_GRACE_SECONDS: "10",
        LOG_LEVEL: "warn",
        ...LIVEKIT_ENV,
      },
    },
    {
      name: "web",
      command: useDevServer
        ? `pnpm exec next dev --port ${WEB_PORT}`
        : `node scripts/serve-standalone.mjs ${WEB_PORT}`,
      url: WEB_URL,
      reuseExistingServer: !process.env.CI,
      timeout: 120_000,
      env: {
        PUBLIC_WEB_URL: WEB_URL,
        PUBLIC_SOCKET_URL: SOCKET_URL,
        ENABLE_TEST_HARNESS: "true",
        // The Content Security Policy allows the LiveKit server.
        ...(LIVEKIT_ENV.LIVEKIT_URL ? { LIVEKIT_URL: LIVEKIT_ENV.LIVEKIT_URL } : {}),
      },
    },
  ],
});
