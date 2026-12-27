import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, type BrowserContext, type Page } from "@playwright/test";

/**
 * The real built extension in Chromium, against the real server and web app. Netflix itself is
 * replaced by a local simulated watch page (e2e/fixtures/fake-netflix.html), so these tests
 * verify the extension's plumbing, NOT compatibility with Netflix's real player.
 */

const here = dirname(fileURLToPath(import.meta.url));
const extensionDir = join(here, "../../extension");
const outDir = join(extensionDir, ".output/e2e");
const builtExtension = join(outDir, "chrome-mv3");
const fakeNetflix = readFileSync(join(here, "fixtures/fake-netflix.html"), "utf8");
export const WEB_URL = `http://localhost:${process.env.E2E_WEB_PORT ?? 3100}`;
const SOCKET_URL = `http://localhost:${process.env.E2E_SERVER_PORT ?? 4100}`;

/** Builds it for the test ports. extension.setup.ts does so once, before every spec with it. */
export function buildExtension(): void {
  execFileSync("pnpm", ["exec", "wxt", "build"], {
    cwd: extensionDir,
    stdio: "pipe",
    env: {
      ...process.env,
      WXT_OUT_DIR: outDir,
      WXT_PUBLIC_WEB_URL: WEB_URL,
      WXT_PUBLIC_SOCKET_URL: SOCKET_URL,
    },
  });
}

/** The id that Chrome gives an unpacked extension, which depends on where it is. */
const extensionId = [...createHash("sha256").update(builtExtension).digest("hex").slice(0, 32)]
  .map((digit) => String.fromCharCode("a".charCodeAt(0) + parseInt(digit, 16)))
  .join("");

/** A browser of its own with the extension in it. */
export async function launchWithExtension(): Promise<BrowserContext> {
  const context = await chromium.launchPersistentContext("", {
    channel: "chromium",
    // Playwright's own switch would also silence what a shared tab sends.
    ignoreDefaultArgs: ["--mute-audio"],
    args: [
      // A tab may only be captured after a click on the extension's button in the toolbar, which
      // Playwright cannot reach. Here the popup is opened as a page instead.
      `--allowlisted-extension-id=${extensionId}`,
      `--disable-extensions-except=${builtExtension}`,
      `--load-extension=${builtExtension}`,
      "--autoplay-policy=no-user-gesture-required",
      // A player's clock follows the sound output, which stands still on a computer that has
      // none or is locked.
      "--disable-audio-output",
    ],
  });
  await context.route("https://www.netflix.com/**", (route) =>
    route.fulfill({ status: 200, contentType: "text/html", body: fakeNetflix }),
  );
  if (context.serviceWorkers().length === 0) await context.waitForEvent("serviceworker");
  return context;
}

/** The extension's popup, as a page. */
export async function openPopup(context: BrowserContext): Promise<Page> {
  const popup = await context.newPage();
  await popup.goto(`chrome-extension://${extensionId}/popup.html`);
  return popup;
}

export const playerTime = (page: Page) =>
  page.locator("#player").evaluate((v: HTMLVideoElement) => v.currentTime);
export const playerPaused = (page: Page) =>
  page.locator("#player").evaluate((v: HTMLVideoElement) => v.paused);
