import { expect, type Page } from "@playwright/test";
import { createRoom, joinRoom, newParticipantPage, test } from "./helpers";

/** Decoded video frames of the remote stream: proves media actually flows over WebRTC. */
async function decodedFrames(page: Page): Promise<number> {
  return page
    .getByTestId("remote-video")
    .evaluate((video: HTMLVideoElement) => video.getVideoPlaybackQuality().totalVideoFrames);
}

async function startSharing(page: Page) {
  await page.getByTestId("share-screen").click();
  await expect(page.getByTestId("presenter-view")).toBeVisible();
}

async function expectReceivingVideo(page: Page) {
  const viewer = page.getByTestId("stream-viewer");
  await expect(viewer).toHaveAttribute("data-state", "connected", { timeout: 20_000 });
  await expect
    .poll(() => page.getByTestId("remote-video").evaluate((v: HTMLVideoElement) => v.videoWidth), {
      timeout: 15_000,
    })
    .toBeGreaterThan(0);
  const before = await decodedFrames(page);
  await expect.poll(() => decodedFrames(page), { timeout: 10_000 }).toBeGreaterThan(before + 5);
}

test.describe("screen sharing", () => {
  test("a presenter's screen reaches the viewer over WebRTC", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Alice");
    const viewer = await newParticipantPage(browser);
    await joinRoom(viewer, roomId, "Bob");

    await startSharing(page);
    await expect(viewer.getByTestId("presenter-label")).toContainText("Alice");
    await expectReceivingVideo(viewer);
    await expect(page.getByTestId("viewer-peer")).toHaveAttribute("data-state", "connected");
  });

  test("viewer controls work on the received stream", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Alice");
    const viewer = await newParticipantPage(browser);
    await joinRoom(viewer, roomId, "Bob");
    await startSharing(page);
    await expectReceivingVideo(viewer);
    const video = viewer.getByTestId("remote-video");

    // Mute and unmute.
    await viewer.getByTestId("stream-viewer").hover();
    await viewer.getByTestId("mute-toggle").click();
    await expect.poll(() => video.evaluate((v: HTMLVideoElement) => v.muted)).toBe(true);
    await viewer.getByTestId("mute-toggle").click();
    await expect.poll(() => video.evaluate((v: HTMLVideoElement) => v.muted)).toBe(false);

    // Volume via keyboard on the slider.
    await viewer.getByTestId("volume-slider").getByRole("slider").focus();
    await viewer.keyboard.press("Home");
    await expect.poll(() => video.evaluate((v: HTMLVideoElement) => v.volume)).toBe(0);
    await viewer.keyboard.press("End");
    await expect.poll(() => video.evaluate((v: HTMLVideoElement) => v.volume)).toBe(1);

    // Statistics overlay shows the real resolution.
    await viewer.getByTestId("stats-toggle").click();
    await expect(viewer.getByTestId("stats-overlay")).toContainText(/\d+×\d+/);
    // Bitrate needs two samples (one per second).
    await expect(viewer.getByTestId("stats-overlay")).toContainText(/\d+(\.\d)? (kbps|Mbps)/);

    // Theater mode hides the header and the dock.
    await viewer.getByTestId("theater-toggle").click();
    await expect(viewer.getByTestId("leave-room")).toHaveCount(0);
    await viewer.keyboard.press("t");
    await expect(viewer.getByTestId("leave-room")).toBeVisible();

    // Full screen.
    await viewer.getByTestId("fullscreen-toggle").click();
    await expect
      .poll(() =>
        viewer.evaluate(() => document.fullscreenElement?.getAttribute("data-testid") ?? null),
      )
      .toBe("stream-viewer");
    await viewer.keyboard.press("f");
    await expect.poll(() => viewer.evaluate(() => document.fullscreenElement)).toBeNull();
  });

  test("stopping the share returns everyone to the idle state", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Alice");
    const viewer = await newParticipantPage(browser);
    await joinRoom(viewer, roomId, "Bob");
    await startSharing(page);
    await expectReceivingVideo(viewer);

    await page.getByTestId("stop-sharing").click();
    await expect(page.getByTestId("share-picker")).toBeVisible();
    await expect(viewer.getByTestId("share-picker")).toBeVisible();
    await expect(viewer.getByTestId("stream-viewer")).toHaveCount(0);
  });

  test("a viewer who reloads receives the stream again", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Alice");
    const viewer = await newParticipantPage(browser);
    await joinRoom(viewer, roomId, "Bob");
    await startSharing(page);
    await expectReceivingVideo(viewer);

    await viewer.reload();
    await expectReceivingVideo(viewer);
  });

  test("a viewer who joins after sharing started receives the stream", async ({
    page,
    browser,
  }) => {
    const roomId = await createRoom(page, "Alice");
    await startSharing(page);
    const viewer = await newParticipantPage(browser);
    await joinRoom(viewer, roomId, "Bob");
    await expectReceivingVideo(viewer);
  });

  test("the presenter can change quality while live", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Alice");
    const viewer = await newParticipantPage(browser);
    await joinRoom(viewer, roomId, "Bob");
    await startSharing(page);
    await expectReceivingVideo(viewer);

    // The simple choices first; the detailed ones under More options.
    await page.getByTestId("quality-choice-saver").click();
    await expect(page.getByTestId("quality-choice-saver")).toHaveAttribute("aria-pressed", "true");
    await page.getByTestId("quality-advanced").click();
    await expect(page.getByTestId("quality-preset")).toContainText("720p · 30 FPS");
    await page.getByTestId("quality-preset").click();
    await page.getByRole("option", { name: "1080p · 30 FPS" }).click();
    await expect(page.getByTestId("quality-choice-saver")).toHaveAttribute("aria-pressed", "false");
    await page.getByTestId("quality-preset").click();
    await page.getByRole("option", { name: "720p · 30 FPS" }).click();
    await expect(page.getByTestId("quality-preset")).toContainText("720p · 30 FPS");
    // The stream keeps flowing after the encoder parameters change.
    await expectReceivingVideo(viewer);
  });
  test("switching to Netflix while sharing asks first", async ({ page }) => {
    await createRoom(page, "Alice");
    await startSharing(page);

    // While sharing, the switch is in the room's More menu.
    await page.getByTestId("room-menu").click();
    await page.getByTestId("menu-mode-netflix").click();
    await expect(page.getByTestId("mode-confirm")).toBeVisible();
    await page.getByRole("button", { name: "Keep sharing" }).click();
    // Let the dialog finish closing: a click during its exit animation lands on the overlay.
    await expect(page.getByTestId("mode-confirm")).toBeHidden();
    await expect(page.getByTestId("room")).toHaveAttribute("data-mode", "screen");
    await expect(page.getByTestId("presenter-view")).toBeVisible();

    await page.getByTestId("room-menu").click();
    await page.getByTestId("menu-mode-netflix").click();
    await page.getByTestId("mode-confirm-switch").click();
    await expect(page.getByTestId("room")).toHaveAttribute("data-mode", "netflix");
    await expect(page.getByTestId("netflix-setup")).toBeVisible();
  });
});
