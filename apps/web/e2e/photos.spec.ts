import { readFile } from "node:fs/promises";
import { expect, type Browser, type Page } from "@playwright/test";
import {
  createRoom,
  expectSeeing,
  joinCall,
  joinRoom,
  newParticipantPage,
  test,
  tile,
} from "./helpers";

async function startTwoPersonCall(page: Page, browser: Browser): Promise<Page> {
  const roomId = await createRoom(page, "Alice");
  const bob = await newParticipantPage(browser);
  await joinRoom(bob, roomId, "Bob");
  await joinCall(page);
  await joinCall(bob);
  await expectSeeing(page, "Bob");
  return bob;
}

/** What a page's own camera captures (its self view shows the captured track). */
function capturedSize(page: Page, name: string) {
  return tile(page, name)
    .getByTestId("call-video")
    .evaluate((video: HTMLVideoElement) => {
      const track = (video.srcObject as MediaStream).getVideoTracks()[0]!;
      const { width, height } = track.getSettings();
      return { width: width!, height: height! };
    });
}

/** The size of the video this page receives from someone. */
function receivedHeight(page: Page, name: string) {
  return tile(page, name)
    .getByTestId("call-video")
    .evaluate((video: HTMLVideoElement) => video.videoHeight);
}

async function setAllowPhotos(page: Page, allowed: boolean) {
  await page.getByTestId("call-devices").click();
  const item = page.getByTestId("call-allow-photos");
  if ((await item.getAttribute("aria-checked")) !== String(allowed)) await item.click();
  await expect(item).toHaveAttribute("aria-checked", String(allowed));
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toHaveCount(0);
}

test.describe("photos in calls", () => {
  test("takes a full-resolution photo with the other person's camera and sends it back", async ({
    page,
    browser,
  }) => {
    test.setTimeout(90_000);
    const bob = await startTwoPersonCall(page, browser);
    const camera = await capturedSize(bob, "Bob");
    expect(camera.height).toBeGreaterThanOrEqual(480);

    // Data saver: Alice receives Bob's camera at 360p, but the photo still has every pixel.
    await page.getByTestId("call-devices").click();
    await page.getByTestId("call-mode-saver").click();
    await page.keyboard.press("Escape");
    await expect
      .poll(() => receivedHeight(page, "Bob"), { timeout: 20_000 })
      .toBeLessThan(camera.height);

    const bobTile = tile(page, "Bob");
    await bobTile.hover();
    const shutter = bobTile.getByTestId("tile-photo");
    await expect(shutter).toHaveAccessibleName("Take a photo of Bob");
    await shutter.click();

    const photo = page.getByTestId("photo");
    await expect(photo).toBeVisible({ timeout: 15_000 });
    await expect(photo).toHaveAttribute("data-width", String(camera.width));
    await expect(photo).toHaveAttribute("data-height", String(camera.height));
    const decoded = await photo
      .getByRole("img", { name: "Photo of Bob" })
      .evaluate(async (img: HTMLImageElement) => {
        await img.decode();
        return { width: img.naturalWidth, height: img.naturalHeight };
      });
    expect(decoded).toEqual(camera);

    // Bob is told, as FaceTime tells people.
    await expect(bob.getByTestId("photo-notice")).toHaveText("Alice took a photo of you");
    await expect(page.getByTestId("photo-notice")).toHaveCount(0);

    // Saving downloads the JPEG.
    const [download] = await Promise.all([
      page.waitForEvent("download"),
      photo.getByTestId("photo-save").click(),
    ]);
    expect(download.suggestedFilename()).toMatch(
      /^Photo of Bob \d{4}-\d{2}-\d{2} at \d{2}\.\d{2}\.\d{2}\.jpg$/,
    );
    const bytes = await readFile(await download.path());
    expect([...bytes.subarray(0, 3)]).toEqual([0xff, 0xd8, 0xff]);

    // Seen big, then discarded.
    await photo.getByRole("button", { name: "See the photo of Bob" }).click();
    const dialog = page.getByTestId("photo-dialog");
    await expect(dialog).toContainText(`${camera.width} × ${camera.height}`);
    await dialog.getByRole("button", { name: "Discard" }).click();
    await expect(page.getByTestId("photo-tray")).toHaveCount(0);
  });

  test("respects people who turn photos off, and cameras that are off", async ({
    page,
    browser,
  }) => {
    test.setTimeout(90_000);
    const bob = await startTwoPersonCall(page, browser);
    const shutter = tile(page, "Bob").getByTestId("tile-photo");
    await expect(shutter).toHaveCount(1);

    await setAllowPhotos(bob, false);
    await expect(shutter).toHaveCount(0);
    // Remembered for the next calls.
    expect(
      await bob.evaluate(() => JSON.parse(localStorage.getItem("vibe:preferences")!).state),
    ).toMatchObject({ callAllowPhotos: false });

    await setAllowPhotos(bob, true);
    await expect(shutter).toHaveCount(1);

    await bob.getByTestId("call-camera").click();
    await expect(bob.getByTestId("call-camera")).toHaveAttribute("data-on", "false");
    await expect(shutter).toHaveCount(0);
    await expect(bob.getByTestId("photo-notice")).toHaveCount(0);
  });
});
