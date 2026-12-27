import { expect, type Page } from "@playwright/test";
import { Desktop, PEER, WEB_URL, type Report } from "./desktop";
import {
  createRoom,
  expectHearingSomeone,
  expectSeeing,
  joinCall,
  newParticipantPage,
  test,
  tile,
} from "./helpers";

// How much of the connection a call between the web app and the desktop app uses. See desktop.ts
// for how to run it, and call-quality.spec.ts for the same between two browsers.
test.describe("call quality with the desktop app", () => {
  test.skip(!PEER, "Set VIBE_DESKTOP_PEER to the built desktop peer");
  let desktop: Desktop;
  test.beforeEach(() => {
    desktop = new Desktop();
  });
  test.afterEach(() => desktop.close());

  const alice = (r: Report) => r.members[0]?.eye;
  const heard = (r: Report) => (r.members[0]?.loudness ?? 0) > 0.02;

  /** Keeps what the browser's camera encoder was told, and lets a test spoil the network. */
  async function watchCamera(page: Page) {
    await page.addInitScript(() => {
      const getStats = RTCPeerConnection.prototype.getStats;
      RTCPeerConnection.prototype.getStats = async function (selector) {
        const report = await getStats.call(this, selector);
        const camera = this.getSenders().find((s) => s.track?.kind === "video");
        const data = document.documentElement.dataset;
        if (camera) data.camera = JSON.stringify(camera.getParameters().encodings[0]);
        if (data.congested !== "true") return report;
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

  const encoding = (page: Page) =>
    page.evaluate(() => JSON.parse(document.documentElement.dataset.camera ?? "{}"));

  const height = (page: Page) =>
    tile(page, "Dora")
      .getByTestId("call-video")
      .evaluate((el: HTMLVideoElement) => el.videoHeight);

  async function chooseMode(page: Page, mode: "auto" | "saver" | "audio") {
    await page.getByTestId("call-devices").click();
    await page.getByTestId("call-mode-" + mode).click();
    await expect(page.getByRole("menu")).toHaveCount(0);
  }

  async function talk(page: Page) {
    const roomId = await createRoom(page, "Alice");
    await desktop.do(`join ${WEB_URL}/room/${roomId} Dora`);
    await joinCall(page);
    await desktop.do("call");
    await desktop.do("camera hd");
    await expectSeeing(page, "Dora");
    await desktop.seesMotion("Alice's camera", alice, "frames");
    await expect.poll(() => encoding(page)).toMatchObject({ active: true, maxBitrate: 1_500_000 });
    await expect.poll(() => height(page), { timeout: 25_000 }).toBe(720);
  }

  test("each side's choice holds for both of them", async ({ browser }) => {
    const page = await newParticipantPage(browser);
    await watchCamera(page);
    await talk(page);

    await chooseMode(page, "saver");
    await expect.poll(() => encoding(page)).toMatchObject({ active: true, maxBitrate: 400_000 });
    await expect.poll(() => height(page)).toBeLessThanOrEqual(360);
    await desktop.until("a small Alice", (r) => (alice(r)?.size[1] ?? 0) <= 360);
    await desktop.seesMotion("who moves", alice, "frames");
    await chooseMode(page, "auto");
    await expect.poll(() => height(page), { timeout: 25_000 }).toBe(720);

    await desktop.do("mode saver");
    await expect.poll(() => encoding(page)).toMatchObject({ active: true, maxBitrate: 400_000 });
    await expect.poll(() => height(page)).toBeLessThanOrEqual(360);

    // No cameras: the browser stops sending, and both go on talking.
    await desktop.do("mode audio");
    await expect.poll(() => encoding(page)).toMatchObject({ active: false });
    await expect(tile(page, "Dora")).toHaveAttribute("data-video", "false");
    await expectHearingSomeone(page);
    const quiet = await desktop.until("no pictures", (r) => !alice(r)?.showing && heard(r));
    expect(quiet.members[0]).toMatchObject({ video: true, paused: true });
    expect(quiet.devices, "only the microphone").toBe(1);
    await page.waitForTimeout(1_000);
    expect(alice(await desktop.report())!.frames).toBe(alice(quiet)!.frames);

    await desktop.do("mode auto");
    await desktop.seesMotion("Alice is back", alice, "frames");
    await expect(tile(page, "Dora"), "until Dora turns it on").toHaveAttribute(
      "data-video",
      "false",
    );
    await desktop.do("camera hd");
    await expectSeeing(page, "Dora");

    // The web app's side of the same.
    await chooseMode(page, "audio");
    await desktop.until("Alice's camera is off", (r) => !r.members[0]!.video && heard(r));
    await expect(tile(page, "Dora")).toHaveAttribute("data-video", "false");
    await expectHearingSomeone(page);
  });

  test("a picture is as large as it is shown", async ({ browser }) => {
    const page = await newParticipantPage(browser);
    await watchCamera(page);
    await talk(page);
    // Small in the desktop app's window, and then not on the screen at all.
    await desktop.do("shown 4");
    await expect.poll(async () => (await encoding(page)).maxBitrate).toBeLessThan(400_000);
    await desktop.until("a tiny Alice", (r) => (alice(r)?.size[1] ?? 0) <= 180);
    await desktop.do("shown 7");
    await expect.poll(() => encoding(page)).toMatchObject({ active: false });
    await desktop.until("still heard", heard);
    await desktop.do("shown 0");
    await expect.poll(() => encoding(page)).toMatchObject({ active: true, maxBitrate: 1_500_000 });
    await desktop.seesMotion("Alice is back", alice, "frames");

    // The other way round: the browser only shows a small Dora.
    await tile(page, "Alice").click();
    await expect.poll(() => height(page)).toBeLessThan(720);
    const floating = page.getByTestId("call-floating");
    await floating.hover();
    await page.getByTestId("floating-minimize").click();
    await expectHearingSomeone(page);
    await floating.click();
    await tile(page, "Dora").click();
    await expect.poll(() => height(page), { timeout: 25_000 }).toBe(720);
  });

  test("the voices stay when the browser's network gets worse", async ({ browser }) => {
    test.setTimeout(90_000);
    const page = await newParticipantPage(browser);
    await watchCamera(page);
    await talk(page);
    await page.evaluate(() => {
      document.documentElement.dataset.congested = "true";
    });
    await expect(page.getByTestId("call-network-notice")).toContainText("Reducing");
    await expect(page.getByTestId("call-network-notice")).toContainText("paused");
    // The desktop app knows from the browser why the picture is gone.
    await desktop.until("no picture, but a voice", (r) => {
      const [member] = r.members;
      return !!member?.paused && !member.eye.showing && heard(r);
    });
    await expectHearingSomeone(page);
    await page.evaluate(() => {
      delete document.documentElement.dataset.congested;
    });
    await desktop.until("Alice comes back", (r) => !r.members[0]!.paused && !!alice(r)?.showing);
    await desktop.seesMotion("and moves", alice, "frames");
  });
});
