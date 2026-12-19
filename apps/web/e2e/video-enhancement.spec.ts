import { expect, type Page } from "@playwright/test";
import { createRoom, joinRoom, newParticipantPage, test } from "./helpers";

async function share(presenter: Page, viewer: Page) {
  const room = await createRoom(presenter, "Alice");
  await joinRoom(viewer, room, "Bob");
  await presenter.getByTestId("share-screen").click();
  await expect(viewer.getByTestId("stream-viewer")).toHaveAttribute("data-state", "connected", {
    timeout: 20_000,
  });
  await expect.poll(() => frames(viewer)).toBeGreaterThan(2);
  await viewer.getByTestId("stream-viewer").hover();
  await expect(viewer.getByTestId("enhancement-toggle")).toHaveAttribute("aria-pressed", "false");
  await expect(presenter.getByTestId("enhancement-toggle")).toHaveCount(0);
}

function frames(page: Page) {
  return page
    .getByTestId("remote-video")
    .evaluate((v: HTMLVideoElement) => v.getVideoPlaybackQuality().totalVideoFrames);
}

test("enhancement is local, persists, and leaves video playing without WebGPU", async ({
  page,
  browser,
}) => {
  const viewer = await newParticipantPage(browser);
  await viewer.addInitScript(() => Object.defineProperty(navigator, "gpu", { value: undefined }));
  await share(page, viewer);
  const toggle = viewer.getByRole("button", { name: "Enhance video" });
  const canvas = viewer.getByTestId("enhanced-video");
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "true");
  await expect(canvas).toHaveAttribute("data-mode", "native");
  await expect(canvas).toBeHidden();
  const before = await frames(viewer);
  await expect.poll(() => frames(viewer)).toBeGreaterThan(before + 3);

  await viewer.reload();
  await expect(toggle).toHaveAttribute("aria-pressed", "true");
  await expect(canvas).toHaveAttribute("data-mode", "native", { timeout: 20_000 });
  await viewer.getByTestId("stream-viewer").hover();
  await toggle.click();
  await expect(canvas).toHaveAttribute("data-mode", "off");
  await expect(toggle).toHaveAttribute("aria-pressed", "false");
});

test("WebSR enhances a low-resolution share and falls back after device loss", async ({
  page,
  browser,
}) => {
  const viewer = await newParticipantPage(browser);
  // Send known moving pixels through the real peer connection at a size below the stage.
  await page.addInitScript(() => {
    navigator.mediaDevices.getDisplayMedia = async () => {
      const canvas = document.createElement("canvas");
      canvas.width = 240;
      canvas.height = 136;
      const ctx = canvas.getContext("2d")!;
      let x = 0;
      setInterval(() => {
        ctx.fillStyle = "#6030e0";
        ctx.fillRect(0, 0, 240, 136);
        ctx.fillStyle = "white";
        ctx.fillRect(x++ % 240, 10, 20, 40);
      }, 33);
      return canvas.captureStream(30);
    };
  });
  await viewer.addInitScript(() => {
    if (!navigator.gpu) return;
    const requestDevice = GPUAdapter.prototype.requestDevice;
    GPUAdapter.prototype.requestDevice = async function (...args) {
      const device = await requestDevice.apply(this, args);
      window.addEventListener("test-device-loss", () => device.destroy(), { once: true });
      return device;
    };
  });
  await share(page, viewer);
  const hardware = await viewer.evaluate(async () => {
    const adapter = await navigator.gpu?.requestAdapter();
    return adapter && !adapter.info?.isFallbackAdapter;
  });
  test.skip(!hardware, "Requires a hardware WebGPU adapter");
  const canvas = viewer.getByTestId("enhanced-video");
  const toggle = viewer.getByTestId("enhancement-toggle");
  await toggle.click();
  await expect(canvas).toHaveAttribute("data-mode", /^(s|m|l)$/, { timeout: 15000 });
  await expect(canvas).toBeVisible();
  // The WebRTC encoder can reduce the original capture size under load.
  const dimensions = await viewer
    .getByTestId("remote-video")
    .evaluate((v: HTMLVideoElement) => ({ width: v.videoWidth, height: v.videoHeight }));
  await expect(canvas).toHaveAttribute("width", String(2 * dimensions.width));
  await expect(canvas).toHaveAttribute("height", String(2 * dimensions.height));
  await viewer.getByTestId("stream-viewer").hover();
  await viewer.getByTestId("stats-toggle").click();
  await expect(viewer.getByTestId("stats-overlay")).toContainText("WebSR");
  // Turn it off while the GPU is rendering and ensure a fresh device can start.
  await toggle.click();
  await expect(canvas).toBeHidden();
  await expect(canvas).toHaveAttribute("data-mode", "off");
  await toggle.click();
  await expect(canvas).toHaveAttribute("data-mode", /^(s|m|l)$/, { timeout: 15000 });
  await viewer.evaluate(() => window.dispatchEvent(new Event("test-device-loss")));
  await expect(canvas).toHaveAttribute("data-mode", "native");
  await expect(canvas).toBeHidden();
  const before = await frames(viewer);
  await expect.poll(() => frames(viewer)).toBeGreaterThan(before + 3);
  await viewer.getByTestId("stream-viewer").hover();
  await toggle.click();
  await expect(canvas).toHaveAttribute("data-mode", "off");

  // Missing weights leave the shader path available.
  await viewer.route("**/websr/*.json", (route) => route.fulfill({ status: 404 }));
  const missing = viewer.waitForResponse("**/websr/*.json");
  await toggle.click();
  expect((await missing).status()).toBe(404);
  await expect(canvas).toHaveAttribute("data-mode", "filters");
  await expect(canvas).toBeVisible();
  await page.getByTestId("stop-sharing").click();
  await expect(canvas).toHaveCount(0);
});
