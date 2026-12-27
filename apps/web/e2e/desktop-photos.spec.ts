import { readFile } from "node:fs/promises";
import { expect, type Locator, type Page } from "@playwright/test";
import { Desktop, expectColour, PEER, WEB_URL, type Photo } from "./desktop";
import { createRoom, expectSeeing, joinCall, test, tile } from "./helpers";

// Photos between the web app and the desktop app, both ways. See desktop.ts for how to run it, and
// photos.spec.ts for the same between two browsers.
test.describe("photos with the desktop app", () => {
  test.skip(!PEER, "Set VIBE_DESKTOP_PEER to the built desktop peer");
  test.setTimeout(90_000);
  let desktop: Desktop;
  test.beforeEach(() => {
    desktop = new Desktop();
  });
  test.afterEach(() => desktop.close());

  /** Bob in the browser and Dora in the desktop app see each other. */
  async function startCall(page: Page) {
    const roomId = await createRoom(page, "Bob");
    await desktop.do(`join ${WEB_URL}/room/${roomId} Dora`);
    await joinCall(page);
    await desktop.do("call");
    await desktop.do("camera hd");
    await expectSeeing(page, "Dora");
    await desktop.seesMotion("Bob's camera arrives", (r) => r.members[0]?.eye, "frames");
  }

  /** The size of a picture, and the colour in its top left corner. */
  function decoded(image: Locator) {
    return image.evaluate(async (img: HTMLImageElement) => {
      await img.decode();
      const { naturalWidth: width, naturalHeight: height } = img;
      const context = new OffscreenCanvas(width, height).getContext("2d")!;
      context.drawImage(img, 0, 0);
      const { data } = context.getImageData(width / 16, height / 16, 1, 1);
      return { width, height, colour: [...data.slice(0, 3)] };
    });
  }

  async function allowPhotos(page: Page, allowed: boolean) {
    await page.getByTestId("call-devices").click();
    const item = page.getByTestId("call-allow-photos");
    await item.click();
    await expect(item).toHaveAttribute("aria-checked", String(allowed));
    await page.keyboard.press("Escape");
    await expect(page.getByRole("menu")).toHaveCount(0);
  }

  test("the browser takes one with the desktop's camera, in its full size", async ({ page }) => {
    // Without WebGPU the photo stays as it came, so its colours can be compared.
    await page.addInitScript(() => Object.defineProperty(navigator, "gpu", { value: undefined }));
    await startCall(page);
    // Bob gets small pictures, but the photo has every pixel.
    await page.getByTestId("call-devices").click();
    await page.getByTestId("call-mode-saver").click();
    await page.keyboard.press("Escape");
    await expect
      .poll(
        () =>
          tile(page, "Dora")
            .getByTestId("call-video")
            .evaluate((video: HTMLVideoElement) => video.videoHeight),
        { timeout: 20_000 },
      )
      .toBeLessThan(720);

    await tile(page, "Dora").hover();
    const shutter = tile(page, "Dora").getByTestId("tile-photo");
    await expect(shutter).toHaveAccessibleName("Take a photo of Dora");
    await shutter.click();
    const photo = page.getByTestId("photo");
    await expect(photo).toBeVisible({ timeout: 15_000 });
    await expect(photo).toHaveAttribute("data-width", "1280");
    const { width, height, colour } = await decoded(
      photo.getByRole("img", { name: "Photo of Dora" }),
    );
    expect([width, height]).toEqual([1280, 720]);
    expectColour(colour);
    await desktop.until(
      "Dora learns who took it",
      (r) => r.photographed?.by === "Bob" && r.photographed.times === 1,
    );

    const [download] = await Promise.all([
      page.waitForEvent("download"),
      photo.getByTestId("photo-save").click(),
    ]);
    const bytes = await readFile(await download.path());
    expect([...bytes.subarray(0, 3)]).toEqual([0xff, 0xd8, 0xff]);
  });

  test("the desktop takes one with the browser's camera, in its full size", async ({ page }) => {
    await startCall(page);
    const camera = await tile(page, "Bob")
      .getByTestId("call-video")
      .evaluate((video: HTMLVideoElement) => {
        const settings = (video.srcObject as MediaStream).getVideoTracks()[0]!.getSettings();
        return [settings.width!, settings.height!] as [number, number];
      });
    await desktop.do("mode saver");
    await desktop.until(
      "it gets smaller pictures than the camera takes",
      (r) => (r.members[0]?.eye.size[1] ?? Infinity) < camera[1],
      30_000,
    );
    const photo = await desktop.do<Photo>("photo Bob");
    expect(photo).toMatchObject({ size: camera, said: camera });
    await expect(page.getByTestId("photo-notice")).toHaveText("Dora took a photo of you");
    expect((await desktop.report()).photographed).toBeNull();
  });

  test("nobody is photographed who does not want it, or whose camera is off", async ({ page }) => {
    await startCall(page);
    const shutter = tile(page, "Dora").getByTestId("tile-photo");
    await expect(shutter).toHaveCount(1);
    await desktop.do("photos off");
    await expect(shutter).toHaveCount(0);
    await desktop.do("photos on");
    await expect(shutter).toHaveCount(1);
    await desktop.do("camera off");
    await expect(shutter).toHaveCount(0);

    const bob = (check: "photos" | "video", on: boolean) =>
      desktop.until(`Bob: ${check} ${on}`, (r) => r.members[0]?.[check] === on);
    await bob("photos", true);
    await allowPhotos(page, false);
    await bob("photos", false);
    expect(await desktop.do<Photo>("photo Bob")).toEqual({ failed: "NotAllowed" });
    await allowPhotos(page, true);
    await bob("photos", true);
    await page.getByTestId("call-camera").click();
    await bob("video", false);
    expect((await desktop.do<Photo>("photo Bob")).failed).toBeTruthy();

    await expect(page.getByTestId("photo-notice")).toHaveCount(0);
    expect((await desktop.report()).photographed).toBeNull();
  });
});
