import { expect, type Locator, type Page } from "@playwright/test";
import { Desktop, DESKTOP_FILM, DESKTOP_VOICE, hear, look, PEER, seesNewPictures } from "./desktop";
import { expectHearingSomeone, joinCall, joinRoom, newParticipantPage, test } from "./helpers";

const SECOND_FILM = 880;
const quality = (presetId: string, more = {}) =>
  `quality ${JSON.stringify({ presetId, priority: "balanced", maxBitrateKbps: null, codec: "auto", ...more })}`;

/** Counts connections, so that a test can tell a change from a new beginning. */
async function countConnections(page: Page) {
  await page.addInitScript(() => {
    const counted = window as unknown as { connections: number };
    counted.connections = 0;
    const Original = window.RTCPeerConnection;
    window.RTCPeerConnection = class extends Original {
      constructor(configuration?: RTCConfiguration) {
        super(configuration);
        counted.connections += 1;
      }
    };
  });
}

/** What would be others after joining again: the connections made, and the tracks played. */
const identity = async (page: Page, video: Locator) => ({
  connections: await page.evaluate(
    () => (window as unknown as { connections: number }).connections,
  ),
  tracks: await video.evaluate((element: HTMLVideoElement) =>
    (element.srcObject as MediaStream).getTracks().map((track) => `${track.kind} ${track.id}`),
  ),
});

/** The longest time without a new picture while something else happens, in milliseconds. */
async function longestPause(video: Locator, meanwhile: () => Promise<unknown>) {
  const watching = await video.evaluateHandle((element: HTMLVideoElement) => {
    const seen = { longest: 0, last: performance.now(), over: false };
    const next = () => {
      const now = performance.now();
      seen.longest = Math.max(seen.longest, now - seen.last);
      seen.last = now;
      if (!seen.over) element.requestVideoFrameCallback(next);
    };
    element.requestVideoFrameCallback(next);
    return seen;
  });
  await meanwhile();
  return watching.evaluate((seen) => {
    seen.over = true;
    return Math.max(seen.longest, performance.now() - seen.last);
  });
}

const height = async (video: Locator) => (await look(video))?.height;

// What a presenter changes while others watch. See desktop.ts for how to run it.
test.describe("a share from the desktop app", () => {
  test.skip(!PEER, "Set VIBE_DESKTOP_PEER to the built desktop peer");
  let desktop: Desktop;
  let invitation: string;
  test.beforeEach(async ({ page }) => {
    desktop = new Desktop();
    ({ invitation } = await desktop.do<{ invitation: string }>("create Dora"));
    await countConnections(page);
    await joinRoom(page, invitation.split("/").pop()!, "Bob");
  });
  test.afterEach(() => desktop.close());

  test("becomes smaller and larger again without joining again", async ({ page, browser }) => {
    await desktop.do("share 1920 1080 60");
    const video = page.getByTestId("remote-video");
    await expect.poll(() => height(video), { timeout: 20_000 }).toBe(1080);
    const before = await identity(page, video);

    await desktop.do(quality("720p30", { maxBitrateKbps: 1_000 }));
    await expect.poll(() => height(video), { timeout: 10_000 }).toBe(720);
    await seesNewPictures(video);
    // Somebody who comes now gets the same.
    const late = await newParticipantPage(browser);
    await joinRoom(late, invitation.split("/").pop()!, "Eve");
    const lateVideo = late.getByTestId("remote-video");
    await expect.poll(() => height(lateVideo), { timeout: 20_000 }).toBe(720);

    await desktop.do(quality("1080p60"));
    await expect.poll(() => height(video), { timeout: 10_000 }).toBe(1080);
    await expect.poll(() => height(lateVideo), { timeout: 10_000 }).toBe(1080);
    // Another codec comes over the same connection too.
    await desktop.do(quality("720p30", { codec: "vp8" }));
    await desktop.until("VP8 goes out", (r) => r.sent.split('Some("VP8")').length === 3);
    await expect.poll(() => height(video), { timeout: 10_000 }).toBe(720);
    await seesNewPictures(video);
    expect(await identity(page, video)).toEqual(before);
    await late.context().close();
  });

  test("goes on when changing its source fails, and through it", async ({ page }) => {
    await desktop.do("share 1280 720 30");
    const video = page.getByTestId("remote-video");
    await seesNewPictures(video);
    await joinCall(page);
    await desktop.do("call");
    await expectHearingSomeone(page);
    const before = await identity(page, video);
    const label = page.getByTestId("presenter-label");
    await expect(label).toContainText("window");

    const pause = await longestPause(video, async () => {
      await expect(desktop.do("replace nothing 1280 720 30 0")).rejects.toThrow();
    });
    console.log(`longest pause while changing failed: ${Math.round(pause)} ms`);
    expect(pause).toBeLessThan(500);
    await expect.poll(async () => (await hear(video, [DESKTOP_FILM]))[0]).toBeGreaterThan(-40);

    await desktop.do(`replace screen 1280 720 30 ${SECOND_FILM}`);
    await expect(label).toContainText("screen");
    await seesNewPictures(video);
    await expect
      .poll(async () => {
        const [old = 0, next = -Infinity, voice = 0] = await hear(video, [
          DESKTOP_FILM,
          SECOND_FILM,
          DESKTOP_VOICE,
        ]);
        return next > -45 && old < next - 30 && voice < next - 40;
      })
      .toBe(true);
    expect((await desktop.report()).devices, "one film and a voice").toBe(2);

    // Without sound, and with it from then on.
    await desktop.do("replace window 1280 720 30 0");
    await expect(label).toContainText("No sound");
    await expect.poll(async () => (await hear(video, [SECOND_FILM]))[0]).toBeLessThan(-80);
    await desktop.do(`replace window 1280 720 30 ${SECOND_FILM}`);
    await expect(label).not.toContainText("No sound");
    await expect.poll(async () => (await hear(video, [SECOND_FILM]))[0]).toBeGreaterThan(-45);
    expect(await identity(page, video)).toEqual(before);
    await expectHearingSomeone(page);
  });
});
