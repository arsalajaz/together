import { readFile, writeFile } from "node:fs/promises";
import { chromium, expect, type Browser, type Page } from "@playwright/test";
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

/** The size an image decodes to. */
function decodedSize(image: ReturnType<Page["getByRole"]>) {
  return image.evaluate(async (img: HTMLImageElement) => {
    await img.decode();
    return { width: img.naturalWidth, height: img.naturalHeight };
  });
}

/** The Monk Skin Tone scale's ten colours, lightest to darkest. */
const MONK = [
  "f6ede4",
  "f3e7db",
  "f7ead0",
  "eadaba",
  "d7bd96",
  "a07e56",
  "825c43",
  "604134",
  "3a312a",
  "292420",
];
/** Colours that aren't skin, which the looks do change: blue, green, red. */
const NOT_SKIN = ["2850c8", "3ca050", "c82832"];
const CHART = { width: 640, height: 360 };
/** How far, in 0 to 255 levels, a look may move skin's brightness or colour. */
const SKIN_TOLERANCE = 1;

/** Where the chart puts patch `i` of a row: 0 lit, 1 in shade, 2 not skin. */
function patchAt(row: number, i: number) {
  return { x: 20 + i * 60, y: 40 + row * 90, size: 50 };
}

/** A camera file (y4m: BT.601, 4:2:0) showing the skin tones lit and in shade, on mid grey. */
function skinToneChart(): Buffer {
  const { width, height } = CHART;
  const rgb = new Float32Array(width * height * 3).fill(128);
  const paint = (row: number, i: number, hex: string, light: number) => {
    const colour = [0, 2, 4].map((k) => parseInt(hex.slice(k, k + 2), 16) * light);
    const { x, y, size } = patchAt(row, i);
    for (let py = y; py < y + size; py++) {
      for (let px = x; px < x + size; px++) rgb.set(colour, (py * width + px) * 3);
    }
  };
  MONK.forEach((hex, i) => {
    paint(0, i, hex, 1);
    paint(1, i, hex, 0.6);
  });
  NOT_SKIN.forEach((hex, i) => paint(2, i, hex, 1));
  const at = (x: number, y: number) => [0, 1, 2].map((c) => rgb[(y * width + x) * 3 + c]! / 255);
  const luma = Buffer.alloc(width * height);
  const cb = Buffer.alloc((width * height) / 4);
  const cr = Buffer.alloc((width * height) / 4);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const [r, g, b] = at(x, y) as [number, number, number];
      luma[y * width + x] = Math.round(16 + 65.481 * r + 128.553 * g + 24.966 * b);
    }
  }
  for (let y = 0; y < height / 2; y++) {
    for (let x = 0; x < width / 2; x++) {
      const [r, g, b] = [0, 1, 2].map(
        (c) =>
          (at(2 * x, 2 * y)[c]! +
            at(2 * x + 1, 2 * y)[c]! +
            at(2 * x, 2 * y + 1)[c]! +
            at(2 * x + 1, 2 * y + 1)[c]!) /
          4,
      ) as [number, number, number];
      cb[(y * width) / 2 + x] = Math.round(128 - 37.797 * r - 74.203 * g + 112 * b);
      cr[(y * width) / 2 + x] = Math.round(128 + 112 * r - 93.786 * g - 18.214 * b);
    }
  }
  const header = `YUV4MPEG2 W${width} H${height} F30:1 Ip A1:1 C420jpeg\nFRAME\n`;
  return Buffer.concat([Buffer.from(header), luma, cb, cr]);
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
    // Without WebGPU, Alice's computer can't make the looks: she gets the photo as it came.
    await page.addInitScript(() => Object.defineProperty(navigator, "gpu", { value: undefined }));
    const bob = await startTwoPersonCall(page, browser);
    // Bob's computer merges a burst of frames in a worker; it falls back to one frame on failure.
    const mergeFailures: string[] = [];
    bob.on("console", (message) => {
      if (message.text().includes("could not merge")) mergeFailures.push(message.text());
    });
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
    expect(await decodedSize(photo.getByRole("img", { name: "Photo of Bob" }))).toEqual(camera);

    expect(mergeFailures).toEqual([]);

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
    await expect(dialog).toContainText(
      `${camera.width} × ${camera.height}, as their camera took it`,
    );
    await expect(dialog.getByRole("tab")).toHaveCount(0);
    await dialog.getByRole("button", { name: "Discard" }).click();
    await expect(page.getByTestId("photo-tray")).toHaveCount(0);
  });

  test("finishes the photo with looks on the taker's computer, and saves the one chosen", async ({
    page,
    browser,
  }) => {
    test.setTimeout(90_000);
    const bob = await startTwoPersonCall(page, browser);
    const hardware = await page.evaluate(async () => {
      const adapter = await navigator.gpu?.requestAdapter();
      return adapter && !adapter.info?.isFallbackAdapter;
    });
    test.skip(!hardware, "Requires a hardware WebGPU adapter");
    const camera = await capturedSize(bob, "Bob");

    await tile(page, "Bob").hover();
    await tile(page, "Bob").getByTestId("tile-photo").click();
    const photo = page.getByTestId("photo");
    await expect(photo).toBeVisible({ timeout: 15_000 });
    await photo.getByRole("button", { name: "See the photo of Bob" }).click();
    const dialog = page.getByTestId("photo-dialog");
    const look = (name: string) => dialog.getByRole("tab", { name });
    const image = dialog.getByRole("img", { name: "Photo of Bob" });
    const save = dialog.getByTestId("photo-dialog-save");

    // Enhanced first; every version keeps every pixel.
    await expect(look("Enhanced")).toHaveAttribute("aria-selected", "true");
    await expect(dialog).toContainText("enhanced on your computer");
    expect(await decodedSize(image)).toEqual(camera);
    const enhanced = await image.getAttribute("src");
    await expect(save).toHaveAttribute("download", /\d\.jpg$/);

    await look("Original").click();
    await expect(dialog).toContainText("as their camera took it");
    await expect(image).not.toHaveAttribute("src", enhanced!);
    await expect(save).toHaveAttribute("download", / \(original\)\.jpg$/);
    // The tray shows and saves the same version.
    await expect(photo.getByTestId("photo-save")).toHaveAttribute(
      "download",
      / \(original\)\.jpg$/,
    );

    await look("Smooth skin").click();
    await expect(dialog).toContainText("with smoother skin");
    expect(await decodedSize(image)).toEqual(camera);
    const [download] = await Promise.all([page.waitForEvent("download"), save.click()]);
    expect(download.suggestedFilename()).toMatch(/ \(smooth skin\)\.jpg$/);
    const bytes = await readFile(await download.path());
    expect([...bytes.subarray(0, 3)]).toEqual([0xff, 0xd8, 0xff]);
  });

  test("leaves every skin tone as the camera saw it, lit or in shade", async ({
    baseURL,
  }, testInfo) => {
    test.setTimeout(90_000);
    // Bob's camera shows the skin tone chart.
    const camera = testInfo.outputPath("skin-tones.y4m");
    await writeFile(camera, skinToneChart());
    const browser = await chromium.launch({
      channel: process.env.E2E_CHROME_CHANNEL || undefined,
      args: [
        "--use-fake-ui-for-media-stream",
        "--use-fake-device-for-media-stream",
        `--use-file-for-fake-video-capture=${camera}`,
        "--autoplay-policy=no-user-gesture-required",
      ],
    });
    try {
      const page = await (await browser.newContext({ baseURL })).newPage();
      await page.goto("/");
      const hardware = await page.evaluate(async () => {
        const adapter = await navigator.gpu?.requestAdapter();
        return adapter && !adapter.info?.isFallbackAdapter;
      });
      test.skip(!hardware, "Requires a hardware WebGPU adapter");
      const roomId = await createRoom(page, "Alice");
      const bob = await (await browser.newContext({ baseURL })).newPage();
      await joinRoom(bob, roomId, "Bob");
      await joinCall(page);
      await joinCall(bob);
      await expectSeeing(page, "Bob");
      await tile(page, "Bob").hover();
      await tile(page, "Bob").getByTestId("tile-photo").click();
      const photo = page.getByTestId("photo");
      await expect(photo).toBeVisible({ timeout: 15_000 });
      await expect(photo).toHaveAttribute("data-width", String(CHART.width));
      await photo.getByRole("button", { name: "See the photo of Bob" }).click();
      const dialog = page.getByTestId("photo-dialog");
      const urls: string[] = [];
      for (const look of ["Original", "Enhanced", "Smooth skin"]) {
        await dialog.getByRole("tab", { name: look }).click();
        await expect(dialog.getByRole("tab", { name: look })).toHaveAttribute(
          "aria-selected",
          "true",
        );
        urls.push((await dialog.getByRole("img", { name: "Photo of Bob" }).getAttribute("src"))!);
      }

      // The mean colour inside each patch, in the original and in each look.
      const patches = [0, 1, 2].flatMap((row) =>
        (row < 2 ? MONK : NOT_SKIN).map((_, i) => patchAt(row, i)),
      );
      const [original, ...looks] = await page.evaluate(
        ({ urls, patches }) =>
          Promise.all(
            urls.map(async (url) => {
              // Through an image, as the page's policy lets it fetch nothing from blob URLs.
              const image = new Image();
              image.src = url;
              await image.decode();
              const canvas = new OffscreenCanvas(image.naturalWidth, image.naturalHeight);
              const context = canvas.getContext("2d")!;
              context.drawImage(image, 0, 0);
              return patches.map(({ x, y, size }) => {
                const { data } = context.getImageData(x + 12, y + 12, size - 24, size - 24);
                const sum = [0, 0, 0];
                for (let i = 0; i < data.length; i += 4)
                  for (let c = 0; c < 3; c++) sum[c]! += data[i + c]!;
                return sum.map((v) => v / (data.length / 4));
              });
            }),
          ),
        { urls, patches },
      );
      const luma = ([r, g, b]: number[]) => 0.299 * r! + 0.587 * g! + 0.114 * b!;
      const chroma = (c: number[]) =>
        Math.hypot((c[2]! - luma(c)) * 0.564, (c[0]! - luma(c)) * 0.713);
      const moved: string[] = [];
      const unchanged: string[] = [];
      looks.forEach((look, l) => {
        const name = ["Enhanced", "Smooth skin"][l];
        look.forEach((after, k) => {
          const before = original![k]!;
          const brightness = luma(after) - luma(before);
          const colour = chroma(after) - chroma(before);
          if (k >= MONK.length * 2) {
            if (colour <= chroma(before) * 0.05) unchanged.push(`${name}: ${NOT_SKIN[k - 20]}`);
          } else if (Math.abs(brightness) > SKIN_TOLERANCE || Math.abs(colour) > SKIN_TOLERANCE) {
            const tone = `Monk ${(k % 10) + 1}${k >= 10 ? " in shade" : ""}`;
            moved.push(
              `${name}: ${tone}, brightness ${brightness.toFixed(1)}, colour ${colour.toFixed(1)}`,
            );
          }
        });
      });
      // Skin keeps the brightness and colour the camera saw (in 0 to 255 levels)...
      expect(moved).toEqual([]);
      // ...though the look did run: colours that aren't skin get more vivid.
      expect(unchanged).toEqual([]);
    } finally {
      await browser.close();
    }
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
