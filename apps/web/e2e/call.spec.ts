import { expect, test, type Page } from "@playwright/test";
import { createRoom, joinRoom, newParticipantPage } from "./helpers";

// Chromium runs with fake capture devices (playwright.config.ts): the camera is a synthetic
// test pattern, the microphone a beep, and permission prompts are accepted automatically.

function tile(page: Page, name: string) {
  return page.locator(`[data-testid="call-tile"][data-participant-name="${name}"]`);
}

async function joinCall(page: Page) {
  await page.getByTestId("join-call").click();
  await expect(page.getByTestId("call-strip")).toBeVisible();
  await expect(page.getByTestId("call-mic")).toHaveAttribute("data-on", "true");
  await expect(page.getByTestId("call-camera")).toHaveAttribute("data-on", "true");
}

/** Proves the remote camera is decoded, not just negotiated. */
async function expectSeeing(page: Page, name: string) {
  const remote = tile(page, name);
  await expect(remote).toHaveAttribute("data-state", "connected", { timeout: 20_000 });
  await expect(remote).toHaveAttribute("data-video", "true");
  const video = remote.getByTestId("call-video");
  const frames = () =>
    video.evaluate((v: HTMLVideoElement) => v.getVideoPlaybackQuality().totalVideoFrames);
  await expect.poll(() => video.evaluate((v: HTMLVideoElement) => v.videoWidth)).toBeGreaterThan(0);
  const before = await frames();
  await expect.poll(frames, { timeout: 10_000 }).toBeGreaterThan(before + 5);
}

/** A remote audio track stops being `muted` once RTP packets arrive for it. */
async function expectHearingSomeone(page: Page) {
  await expect
    .poll(
      () =>
        page.getByTestId("call-audio").evaluateAll((elements) =>
          elements.some((element) => {
            const stream = (element as HTMLAudioElement).srcObject as MediaStream | null;
            const track = stream?.getAudioTracks()[0];
            return !!track && track.readyState === "live" && !track.muted;
          }),
        ),
      { timeout: 15_000 },
    )
    .toBe(true);
}

test.describe("calls", () => {
  test("two people see and hear each other", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Alice");
    const bob = await newParticipantPage(browser);
    await joinRoom(bob, roomId, "Bob");

    await joinCall(page);
    await expect(page.getByTestId("call-waiting")).toBeVisible();
    await expect(tile(page, "Alice")).toHaveAttribute("data-self", "true");
    // Bob sees a call in progress and joins it.
    await expect(bob.getByTestId("join-call")).toHaveAttribute("data-active", "true");
    await joinCall(bob);

    await expectSeeing(page, "Bob");
    await expectSeeing(bob, "Alice");
    await expectHearingSomeone(page);
    await expectHearingSomeone(bob);
    await expect(
      bob.getByTestId("sidebar").locator('[data-participant-name="Alice"]'),
    ).toHaveAttribute("data-in-call", "true");

    // Mute and camera off reach the other side; turning the camera back on needs no renegotiation.
    await page.getByTestId("call-mic").click();
    await expect(tile(bob, "Alice")).toHaveAttribute("data-muted", "true");
    await page.getByTestId("call-camera").click();
    await expect(page.getByTestId("call-camera")).toHaveAttribute("data-on", "false");
    await expect(tile(bob, "Alice")).toHaveAttribute("data-video", "false");
    await page.getByTestId("call-camera").click();
    await expectSeeing(bob, "Alice");
    await page.getByTestId("call-mic").click();
    await expect(tile(bob, "Alice")).toHaveAttribute("data-muted", "false");

    // Leaving removes the tile; the last one out ends the call.
    await bob.getByTestId("leave-call").click();
    await expect(bob.getByTestId("call-strip")).toBeHidden();
    await expect(tile(page, "Bob")).toBeHidden();
    await expect(page.getByTestId("call-waiting")).toBeVisible();
    await page.getByTestId("leave-call").click();
    await expect(bob.getByTestId("join-call")).toHaveAttribute("data-active", "false");
  });

  test("a call runs alongside screen sharing", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Alice");
    const bob = await newParticipantPage(browser);
    await joinRoom(bob, roomId, "Bob");
    await joinCall(page);
    await joinCall(bob);
    await expectSeeing(bob, "Alice");

    await page.getByTestId("share-screen").click();
    await expect(page.getByTestId("presenter-view")).toBeVisible();
    await expect(bob.getByTestId("stream-viewer")).toHaveAttribute("data-state", "connected", {
      timeout: 20_000,
    });
    await expect
      .poll(() => bob.getByTestId("remote-video").evaluate((v: HTMLVideoElement) => v.videoWidth))
      .toBeGreaterThan(0);
    // The call's connections are untouched by the share's.
    await expectSeeing(bob, "Alice");
    await expectSeeing(page, "Bob");
  });

  test("reloading during a call gives the seat up", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Alice");
    const bob = await newParticipantPage(browser);
    await joinRoom(bob, roomId, "Bob");
    await joinCall(page);
    await joinCall(bob);
    await expect(tile(page, "Bob")).toBeVisible();

    await bob.reload();
    await expect(bob.getByTestId("room")).toBeVisible();
    // Same participant, no longer in the call (and not left as a frozen tile for the others).
    await expect(tile(page, "Bob")).toBeHidden({ timeout: 10_000 });
    await expect(bob.getByTestId("join-call")).toHaveAttribute("data-active", "true");
    await joinCall(bob);
    await expectSeeing(page, "Bob");
  });
});
