import { expect, type Browser, type Page } from "@playwright/test";
import {
  createRoom,
  expectHearingSomeone,
  expectSeeing,
  joinCall,
  joinRoom,
  newParticipantPage,
  test,
  tile,
} from "./helpers";

async function pair(page: Page, browser: Browser) {
  const room = await createRoom(page, "Alice");
  const bob = await newParticipantPage(browser);
  await bob.addInitScript(() => {
    const original = RTCPeerConnection.prototype.getStats;
    RTCPeerConnection.prototype.getStats = async function (selector) {
      const stats = await original.call(this, selector);
      const camera = this.getSenders().find((s) => s.track?.kind === "video");
      if (camera) {
        document.documentElement.dataset.camera = JSON.stringify(
          camera.getParameters().encodings[0],
        );
      }
      return stats;
    };
  });
  await joinRoom(bob, room, "Bob");
  await joinCall(page);
  await joinCall(bob);
  await expectSeeing(page, "Bob");
  await expectSeeing(bob, "Alice");
  return bob;
}

async function chooseMode(page: Page, mode: "auto" | "saver" | "audio") {
  await page.getByTestId("call-devices").click();
  await page.getByTestId("call-mode-" + mode).click();
  await expect(page.getByRole("menu")).toHaveCount(0);
}

// Chromium probes bandwidth independently of the application. Check its actual sender
// settings to distinguish an application cap from a temporary lower decoded resolution.
function encoding(page: Page) {
  return page.evaluate(() => JSON.parse(document.documentElement.dataset.camera ?? "{}"));
}

function remoteHeight(page: Page, name: string) {
  return tile(page, name)
    .getByTestId("call-video")
    .evaluate((el: HTMLVideoElement) => el.videoHeight);
}

test("data saver limits both cameras and audio only releases the camera without losing voice", async ({
  page,
  browser,
}) => {
  const bob = await pair(page, browser);
  await expect
    .poll(() => encoding(bob))
    .toMatchObject({
      active: true,
      maxBitrate: 1500000,
      maxFramerate: 30,
      scaleResolutionDownBy: 1,
    });
  // A floating thumbnail needs less video. Minimizing must pause real transmission.
  await tile(page, "Alice").click();
  await expect.poll(async () => (await encoding(bob)).maxBitrate).toBeLessThan(1_500_000);
  const floating = page.getByTestId("call-floating");
  await floating.hover();
  await page.getByTestId("floating-minimize").click();
  await expect.poll(() => encoding(bob)).toMatchObject({ active: false });
  await expectHearingSomeone(page);
  await floating.click();
  await tile(page, "Bob").click();
  await expect.poll(() => encoding(bob)).toMatchObject({ active: true, maxBitrate: 1_500_000 });
  await chooseMode(page, "saver");
  await expect
    .poll(() => encoding(bob))
    .toMatchObject({ active: true, maxBitrate: 400000, maxFramerate: 20 });
  await expect.poll(() => remoteHeight(page, "Bob")).toBeLessThanOrEqual(360);
  await expect.poll(() => remoteHeight(bob, "Alice")).toBeLessThanOrEqual(360);
  await expectSeeing(page, "Bob");
  await expectSeeing(bob, "Alice");
  await expect(page.getByTestId("call-network-notice")).toHaveCount(0);
  await chooseMode(page, "audio");
  await expect(tile(page, "Bob")).toHaveAttribute("data-video", "false");
  await expect(tile(bob, "Alice")).toHaveAttribute("data-video", "false");
  await expect(page.getByTestId("call-camera")).toBeDisabled();
  await expect.poll(() => encoding(bob)).toMatchObject({ active: false });
  await expectHearingSomeone(page);
  await expectHearingSomeone(bob);
  await chooseMode(page, "auto");
  await expectSeeing(page, "Bob");
  await expect
    .poll(() => encoding(bob))
    .toMatchObject({
      active: true,
      maxBitrate: 1500000,
      maxFramerate: 30,
      scaleResolutionDownBy: 1,
    });
  await expect(page.getByTestId("call-camera")).toHaveAttribute("data-on", "false");
  await page.getByTestId("call-camera").click();
  await expectSeeing(bob, "Alice");
});

// Inject receiver reports only. Capture, signaling, encoder changes and decoding are real.
async function monitorUpload(page: Page) {
  await page.addInitScript(() => {
    const getStats = RTCPeerConnection.prototype.getStats;
    RTCPeerConnection.prototype.getStats = async function (selector) {
      const report = await getStats.call(this, selector);
      const share = this.getTransceivers().find(
        (t) => t.direction === "sendonly" && t.sender.track?.kind === "video",
      );
      if (share) {
        document.documentElement.dataset.shareRate = String(
          share.sender.getParameters().encodings[0]?.maxBitrate,
        );
        return report;
      }
      if (document.documentElement.dataset.congested !== "true") return report;
      const copy = new Map(report);
      copy.set("test-feedback", {
        id: "test-feedback",
        type: "remote-inbound-rtp",
        timestamp: Date.now(),
        kind: "audio",
        fractionLost: 0.22,
      });
      return copy as RTCStatsReport;
    };
  });
}

test("a sustained speech emergency tries low video, pauses one camera and restarts promptly", async ({
  page,
  browser,
}) => {
  test.setTimeout(60000);
  await monitorUpload(page);
  const bob = await pair(page, browser);
  await page.evaluate(() => {
    document.documentElement.dataset.congested = "true";
  });
  await expect(page.getByTestId("call-network-notice")).toContainText("Reducing");
  await expect(tile(bob, "Alice")).toHaveAttribute("data-video", "true");
  await expect(page.getByTestId("call-network-notice")).toContainText("paused");
  await expect(tile(bob, "Alice")).toHaveAttribute("data-video", "false");
  await expectHearingSomeone(bob);
  await expectSeeing(page, "Bob");
  await page.evaluate(() => {
    delete document.documentElement.dataset.congested;
  });
  await expect(tile(bob, "Alice")).toHaveAttribute("data-video", "true", { timeout: 5500 });
  await expectSeeing(bob, "Alice");
  await expect.poll(() => remoteHeight(bob, "Alice")).toBeLessThanOrEqual(180);
  await expectHearingSomeone(page);
});

test("a share keeps its full preset until the call struggles, then restores it on leave", async ({
  page,
  browser,
}) => {
  await monitorUpload(page);
  const bob = await pair(page, browser);
  await page.getByTestId("call-present").click();
  await expect(bob.getByTestId("stream-viewer")).toHaveAttribute("data-state", "connected", {
    timeout: 20000,
  });
  const rate = () => page.evaluate(() => Number(document.documentElement.dataset.shareRate));
  await expect.poll(rate).toBe(8_000_000);
  await page.evaluate(() => {
    document.documentElement.dataset.congested = "true";
  });
  await expect.poll(rate).toBe(250_000);
  await expectHearingSomeone(bob);
  await page.getByTestId("leave-call").click();
  await expect.poll(rate, { timeout: 12000 }).toBe(8_000_000);
});
