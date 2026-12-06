import { expect, test, type Page } from "@playwright/test";
import { newParticipantPage } from "./helpers";

/**
 * Playback sync through the real SyncController, socket client and server, using a local HTML5
 * media element on the /harness page. This does NOT exercise Netflix itself.
 */

async function position(page: Page): Promise<number> {
  return page.getByTestId("harness-video").evaluate((v: HTMLVideoElement) => v.currentTime);
}

async function paused(page: Page): Promise<boolean> {
  return page.getByTestId("harness-video").evaluate((v: HTMLVideoElement) => v.paused);
}

async function openHarness(page: Page, name: string) {
  await page.goto("/harness");
  await expect(page.getByTestId("harness")).toHaveAttribute("data-media-ready", "true");
  await page.getByTestId("harness-name").fill(name);
}

/** The controller ignores player events for 2 s after load (players emit spurious events while initializing). */
const SETTLE_MS = 2_500;

async function setUp(page: Page, other: Page) {
  await openHarness(page, "Alice");
  await page.getByTestId("harness-create").click();
  await expect(page.getByTestId("harness")).toHaveAttribute("data-phase", "joined");
  const roomId = await page.getByTestId("harness").getAttribute("data-room-id");
  if (!roomId) throw new Error("missing room id");

  await openHarness(other, "Bob");
  await other.getByTestId("harness-room-input").fill(roomId);
  await other.getByTestId("harness-join").click();
  await expect(other.getByTestId("harness")).toHaveAttribute("data-phase", "joined");
  // Both controllers settle on the shared media before any user action.
  await expect(page.getByTestId("harness-sync-phase")).toHaveText(/synced|syncing/);
  await expect(other.getByTestId("harness-sync-phase")).toHaveText(/synced|syncing/);
  await other.waitForTimeout(SETTLE_MS);
}

test.describe("playback synchronization (HTML5 harness)", () => {
  test("play, pause and seek propagate between participants", async ({ page, browser }) => {
    const other = await newParticipantPage(browser);
    await setUp(page, other);

    await page.getByTestId("harness-play").click();
    await expect.poll(() => paused(other), { timeout: 5_000 }).toBe(false);

    await page.waitForTimeout(1_500);
    await page.getByTestId("harness-pause").click();
    await expect.poll(() => paused(other), { timeout: 5_000 }).toBe(true);
    await expect
      .poll(async () => Math.abs((await position(other)) - (await position(page))), {
        timeout: 5_000,
      })
      .toBeLessThan(0.5);

    await page.getByTestId("harness-forward").click();
    await expect.poll(() => position(other), { timeout: 5_000 }).toBeGreaterThan(60);
    await expect
      .poll(async () => Math.abs((await position(other)) - (await position(page))), {
        timeout: 5_000,
      })
      .toBeLessThan(0.5);
  });

  test("either participant can control playback", async ({ page, browser }) => {
    const other = await newParticipantPage(browser);
    await setUp(page, other);

    await other.getByTestId("harness-play").click();
    await expect.poll(() => paused(page), { timeout: 5_000 }).toBe(false);
    await other.getByTestId("harness-back").click();
    await other.getByTestId("harness-pause").click();
    await expect.poll(() => paused(page), { timeout: 5_000 }).toBe(true);
    await expect
      .poll(async () => Math.abs((await position(other)) - (await position(page))), {
        timeout: 5_000,
      })
      .toBeLessThan(0.5);
  });

  test("a late joiner starts at the room's current position", async ({ page, browser }) => {
    await openHarness(page, "Alice");
    await page.getByTestId("harness-create").click();
    await expect(page.getByTestId("harness")).toHaveAttribute("data-phase", "joined");
    await expect(page.getByTestId("harness-sync-phase")).toHaveText(/synced|syncing/);
    await page.waitForTimeout(SETTLE_MS);
    await page.getByTestId("harness-forward").click();
    await page.getByTestId("harness-play").click();
    await page.waitForTimeout(2_000);
    const roomId = await page.getByTestId("harness").getAttribute("data-room-id");

    const other = await newParticipantPage(browser);
    await openHarness(other, "Bob");
    await other.getByTestId("harness-room-input").fill(roomId ?? "");
    await other.getByTestId("harness-join").click();
    await expect.poll(() => paused(other), { timeout: 8_000 }).toBe(false);
    await expect
      .poll(async () => Math.abs((await position(other)) - (await position(page))), {
        timeout: 10_000,
        intervals: [500],
      })
      .toBeLessThan(0.4);
  });
});
