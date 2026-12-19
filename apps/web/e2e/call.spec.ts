import { expect, type Browser, type Locator, type Page } from "@playwright/test";
import {
  createRoom,
  expectHearingSomeone,
  expectSeeing,
  joinCall,
  joinRoom,
  newParticipantPage,
  openPeople,
  test,
  tile,
} from "./helpers";

// Chromium runs with fake capture devices (playwright.config.ts): the camera is a synthetic
// test pattern, the microphone a beep, and permission prompts are accepted automatically.

/** Alice creates a room, Bob joins it, and both join the call and see each other. */
async function startTwoPersonCall(page: Page, browser: Browser): Promise<Page> {
  const roomId = await createRoom(page, "Alice");
  const bob = await newParticipantPage(browser);
  await joinRoom(bob, roomId, "Bob");
  await joinCall(page);
  await joinCall(bob);
  await expectSeeing(page, "Bob");
  return bob;
}

/** Closes an open menu and waits for its closing animation, so it can be opened again. */
async function closeMenu(page: Page) {
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toHaveCount(0);
}

async function box(locator: Locator) {
  const rect = await locator.boundingBox();
  if (!rect) throw new Error("Not visible");
  return rect;
}

/**
 * Mixes steady white noise into this page's microphone (Chrome's fake one beeps once a second),
 * as a fan or traffic would add.
 */
async function addMicrophoneNoise(page: Page) {
  await page.addInitScript(() => {
    const devices = navigator.mediaDevices;
    const capture = devices.getUserMedia.bind(devices);
    devices.getUserMedia = async (constraints) => {
      const stream = await capture(constraints);
      const [microphone] = stream.getAudioTracks();
      if (!microphone) return stream;
      const context = new AudioContext({ sampleRate: 48_000 });
      const noise = context.createBuffer(1, 48_000 * 2, 48_000);
      const samples = noise.getChannelData(0);
      for (let i = 0; i < samples.length; i++) samples[i] = (Math.random() * 2 - 1) * 0.2;
      const source = context.createBufferSource();
      source.buffer = noise;
      source.loop = true;
      const mix = context.createMediaStreamDestination();
      source.connect(mix);
      context.createMediaStreamSource(new MediaStream([microphone])).connect(mix);
      source.start();
      stream.removeTrack(microphone);
      stream.addTrack(mix.stream.getAudioTracks()[0]!);
      return stream;
    };
  });
}

/**
 * Loudness of the others' voices as this page plays them, over `ms`: `floor` is the quiet part
 * between sounds (20 ms windows, 20th percentile RMS), `peak` the loudest sample. 0 to 1.
 */
async function voiceLevels(page: Page, ms = 3_000): Promise<{ floor: number; peak: number }> {
  return page.evaluate(async (duration) => {
    const context = new AudioContext();
    const analysers = [...document.querySelectorAll<HTMLAudioElement>('[data-testid="call-audio"]')]
      .map((element) => element.srcObject as MediaStream | null)
      .filter((stream): stream is MediaStream => !!stream?.getAudioTracks().length)
      .map((stream) => {
        const analyser = context.createAnalyser();
        analyser.fftSize = 1024;
        context.createMediaStreamSource(stream).connect(analyser);
        return analyser;
      });
    const samples = new Float32Array(1024);
    const windows: number[] = [];
    let peak = 0;
    const end = performance.now() + duration;
    while (performance.now() < end) {
      for (const analyser of analysers) {
        analyser.getFloatTimeDomainData(samples);
        let sum = 0;
        for (const sample of samples) {
          sum += sample * sample;
          peak = Math.max(peak, Math.abs(sample));
        }
        windows.push(Math.sqrt(sum / samples.length));
      }
      await new Promise((resolve) => setTimeout(resolve, 20));
    }
    await context.close();
    windows.sort((a, b) => a - b);
    return { floor: windows[Math.floor(windows.length * 0.2)] ?? 0, peak };
  }, ms);
}

test.describe("calls", () => {
  test("the lobby previews first, with the camera off until turned on", async ({ page }) => {
    await createRoom(page, "Alice");
    await page.getByTestId("join-call").click();
    const lobby = page.getByTestId("call-lobby");
    await expect(lobby).toContainText("Start a call");
    await expect(page.getByTestId("call-lobby-mic")).toHaveAttribute("data-on", "true");
    await expect(page.getByTestId("call-lobby-camera")).toHaveAttribute("data-on", "false");
    await expect(page.getByTestId("call-lobby-meter")).toBeVisible();
    await expect(page.getByTestId("call-lobby-video")).toHaveCount(0);

    // The preview shows the camera once it's on, and "Not now" lets it go.
    await page.getByTestId("call-lobby-camera").click();
    await expect
      .poll(() =>
        page.getByTestId("call-lobby-video").evaluate((v: HTMLVideoElement) => v.videoWidth),
      )
      .toBeGreaterThan(0);
    await page.getByRole("button", { name: "Not now" }).click();
    await expect(lobby).toHaveCount(0);
    await expect(page.getByTestId("call-stage")).toHaveCount(0);

    // Joining without the camera: the tile shows the avatar.
    await page.getByTestId("join-call").click();
    await expect(page.getByTestId("call-lobby-camera")).toHaveAttribute("data-on", "true");
    await page.getByTestId("call-lobby-camera").click();
    await page.getByTestId("call-lobby-join").click();
    await expect(page.getByTestId("call-stage")).toBeVisible();
    await expect(page.getByTestId("call-camera")).toHaveAttribute("data-on", "false");
    await expect(page.getByTestId("call-mic")).toHaveAttribute("data-on", "true");
    await expect(tile(page, "Alice")).toHaveAttribute("data-video", "false");
  });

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
    // In the call the people panel is closed until opened.
    await openPeople(bob);
    await expect(
      bob.getByTestId("people-panel").locator('[data-participant-name="Alice"]'),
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
    await expect(bob.getByTestId("call-stage")).toBeHidden();
    await expect(tile(page, "Bob")).toBeHidden();
    await expect(page.getByTestId("call-waiting")).toBeVisible();
    await page.getByTestId("leave-call").click();
    await expect(bob.getByTestId("join-call")).toHaveAttribute("data-active", "false");
  });

  test("background noise reduction cleans the microphone and can be turned off", async ({
    page,
    browser,
  }) => {
    const problems: string[] = [];
    page.on("console", (message) => {
      if (/noise reduction|Content Security Policy/i.test(message.text()))
        problems.push(message.text());
    });
    await addMicrophoneNoise(page);
    const bob = await startTwoPersonCall(page, browser);
    await expectHearingSomeone(bob);

    // On by default: Bob hears Alice's beeps but hardly the noise between them.
    await page.getByTestId("call-devices").click();
    const toggle = page.getByTestId("call-noise-reduction");
    await expect(toggle).toHaveAttribute("aria-checked", "true");
    const cleaned = await voiceLevels(bob);
    expect(cleaned.peak).toBeGreaterThan(0.3);
    expect(cleaned.floor).toBeLessThan(0.02);

    // Off: the noise comes through. The menu stays open for the next click.
    await toggle.click();
    await expect(toggle).toHaveAttribute("aria-checked", "false");
    await expect
      .poll(async () => (await voiceLevels(bob)).floor, { timeout: 15_000 })
      .toBeGreaterThan(0.05);

    // On again during the call.
    await toggle.click();
    await expect(toggle).toHaveAttribute("aria-checked", "true");
    await expect
      .poll(async () => (await voiceLevels(bob)).floor, { timeout: 15_000 })
      .toBeLessThan(0.02);

    // The choice is kept for the next call.
    await toggle.click();
    await expect(toggle).toHaveAttribute("aria-checked", "false");
    await closeMenu(page);
    await page.getByTestId("leave-call").click();
    await joinCall(page);
    await page.getByTestId("call-devices").click();
    await expect(page.getByTestId("call-noise-reduction")).toHaveAttribute("aria-checked", "false");
    expect(problems).toEqual([]);
  });

  test("a call runs alongside screen sharing", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Alice");
    const bob = await newParticipantPage(browser);
    await joinRoom(bob, roomId, "Bob");
    await joinCall(page);
    await joinCall(bob);
    await expectSeeing(bob, "Alice");

    // In a call, sharing starts from the call's controls (the browser's picker asks what to share).
    await page.getByTestId("call-present").click();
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

test("camera enhancement belongs to the receiver, with native fallback and a grid menu", async ({
  page,
  browser,
}) => {
  await page.addInitScript(() => Object.defineProperty(navigator, "gpu", { value: undefined }));
  const bob = await startTwoPersonCall(page, browser);
  await expectSeeing(bob, "Alice");
  const toggle = tile(page, "Bob").getByRole("button", { name: "Enhance incoming cameras" });
  await expect(toggle).toBeVisible();
  await page.setViewportSize({ width: 360, height: 740 });
  await expect(toggle).toBeInViewport({ ratio: 1 });
  await expect(toggle).toHaveAttribute("aria-pressed", "false");
  await expect(tile(page, "Alice").getByTestId("call-enhancement-toggle")).toHaveCount(0);
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "true");
  await expect(toggle).toContainText("Original");
  await expect(page.getByTestId("enhanced-camera")).toBeHidden();
  await expect(bob.getByTestId("call-enhancement-toggle")).toHaveAttribute("aria-pressed", "false");
  await expectSeeing(page, "Bob");
  await expectHearingSomeone(page);
  await page.getByTestId("call-layout").click();
  await page.getByTestId("layout-grid").click();
  await closeMenu(page);
  await page.getByTestId("call-devices").click();
  const setting = page.getByTestId("call-enhancement-menu");
  await expect(setting).toHaveAttribute("data-state", "checked");
  await setting.click();
  await expect(setting).toHaveAttribute("data-state", "unchecked");
  await expect(page.getByTestId("enhanced-camera")).toHaveCount(0);
});

test("WebSR and camera filters follow the remote webcam through swaps and camera restarts", async ({
  page,
  browser,
}) => {
  await page.setViewportSize({ width: 1680, height: 960 });
  const bob = await startTwoPersonCall(page, browser);
  const hardware = await page.evaluate(async () => {
    const adapter = await navigator.gpu?.requestAdapter();
    return adapter && !adapter.info?.isFallbackAdapter;
  });
  test.skip(!hardware, "Requires a hardware WebGPU adapter");
  const remote = tile(page, "Bob");
  const own = tile(page, "Alice");
  const canvas = remote.getByTestId("enhanced-camera");
  const toggle = remote.getByTestId("call-enhancement-toggle");
  await toggle.click();
  await expect(canvas).toHaveAttribute("data-mode", /^(s|m|l)$/, { timeout: 15_000 });
  await expect(canvas).toBeVisible();
  await expect(canvas).toHaveCSS("object-fit", "cover");
  await expect(own.getByTestId("enhanced-camera")).toHaveCount(0);
  await expect(bob.getByTestId("enhanced-camera")).toHaveCount(0);
  await own.click();
  await expect(remote).toHaveAttribute("data-slot", "floating");
  await expect(canvas).toHaveAttribute("data-mode", "filters");
  await expect(own.getByTestId("enhanced-camera")).toHaveCount(0);
  await remote.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "true");
  await bob.getByTestId("call-camera").click();
  await expect(canvas).toHaveCount(0);
  await bob.getByTestId("call-camera").click();
  await expectSeeing(page, "Bob");
  await expect(canvas).toBeVisible();
  await toggle.click();
  await expect(canvas).toHaveCount(0);
  await expectSeeing(page, "Bob");
});

test.describe("call layouts", () => {
  test("a call of two looks like FaceTime, and the layout can be changed", async ({
    page,
    browser,
  }) => {
    const roomId = await createRoom(page, "Alice");
    const bob = await newParticipantPage(browser);
    await joinRoom(bob, roomId, "Bob");
    await joinCall(page);
    // Alone: yourself big, waiting.
    await expect(tile(page, "Alice")).toHaveAttribute("data-slot", "main");
    await expect(page.getByTestId("call-waiting")).toBeVisible();
    await joinCall(bob);
    await expectSeeing(page, "Bob");

    // The other person big, yourself floating in a corner, no strip.
    await expect(tile(page, "Bob")).toHaveAttribute("data-slot", "main");
    await expect(tile(page, "Alice")).toHaveAttribute("data-slot", "floating");
    await expect(page.getByTestId("call-strip")).toHaveCount(0);
    await expect(page.getByTestId("call-waiting")).toHaveCount(0);

    // Clicking the floating tile swaps; clicking it again swaps back.
    await tile(page, "Alice").click();
    await expect(tile(page, "Alice")).toHaveAttribute("data-slot", "main");
    await expect(tile(page, "Bob")).toHaveAttribute("data-slot", "floating");
    await expect(page.getByTestId("tile-unpin")).toBeVisible();
    await tile(page, "Bob").click();
    await expect(tile(page, "Bob")).toHaveAttribute("data-slot", "main");
    await expect(page.getByTestId("tile-unpin")).toHaveCount(0);

    // Dragging the floating tile snaps it to the nearest corner (and is not a click).
    const floating = page.getByTestId("call-floating");
    await expect(floating).toHaveAttribute("data-corner", "bottom-right");
    const area = await box(page.getByTestId("call-main"));
    const start = await box(floating);
    await page.mouse.move(start.x + start.width / 2, start.y + start.height / 2);
    await page.mouse.down();
    await page.mouse.move(area.x + 60, area.y + 60, { steps: 10 });
    await page.mouse.up();
    await expect(floating).toHaveAttribute("data-corner", "top-left");
    await expect(tile(page, "Bob")).toHaveAttribute("data-slot", "main");
    const moved = await box(floating);
    expect(moved.x - area.x).toBeLessThan(20);
    expect(moved.y - area.y).toBeLessThan(20);
    // Minimize it to a label and bring it back.
    await floating.hover();
    await page.getByTestId("floating-minimize").click();
    await expect(floating).toHaveAttribute("data-minimized", "true");
    await expect(tile(page, "Alice")).toHaveCount(0);
    await floating.click();
    await expect(tile(page, "Alice")).toHaveAttribute("data-slot", "floating");

    // Grid: everyone the same size.
    await page.getByTestId("call-layout").click();
    await page.getByTestId("layout-grid").click();
    await expect(tile(page, "Bob")).toHaveAttribute("data-slot", "grid");
    await expect(tile(page, "Alice")).toHaveAttribute("data-slot", "grid");
    const [bobTile, aliceTile] = [await box(tile(page, "Bob")), await box(tile(page, "Alice"))];
    expect(Math.abs(bobTile.width - aliceTile.width)).toBeLessThan(2);

    // Spotlight with yourself in the strip, then the strip on the left, then hidden.
    await page.getByTestId("layout-spotlight").click();
    await page.getByTestId("self-tile").click();
    await expect(tile(page, "Bob")).toHaveAttribute("data-slot", "main");
    await expect(tile(page, "Alice")).toHaveAttribute("data-slot", "strip");
    const strip = page.getByTestId("call-strip");
    await expect(strip).toHaveAttribute("data-placement", "right");
    expect((await box(strip)).x).toBeGreaterThan((await box(page.getByTestId("call-main"))).x);
    await page.getByTestId("placement-left").click();
    await expect(strip).toHaveAttribute("data-placement", "left");
    expect((await box(strip)).x).toBeLessThan((await box(page.getByTestId("call-main"))).x);
    await page.getByTestId("placement-bottom").click();
    await expect(strip).toHaveAttribute("data-placement", "bottom");
    expect((await box(strip)).y).toBeGreaterThan((await box(page.getByTestId("call-main"))).y);
    await closeMenu(page);

    // The strip can be resized from the keyboard (and by dragging the divider).
    const resizer = page.getByTestId("strip-resizer");
    const height = Number(await resizer.getAttribute("aria-valuenow"));
    await resizer.focus();
    await page.keyboard.press("ArrowUp");
    await expect(resizer).toHaveAttribute("aria-valuenow", String(height + 16));
    await expect.poll(async () => Math.round((await box(strip)).height)).toBe(height + 16);

    await page.getByTestId("call-layout").click();
    await page.getByTestId("placement-hidden").click();
    await expect(strip).toHaveCount(0);
    await expect(tile(page, "Alice")).toHaveCount(0);
    await closeMenu(page);

    // Choices are remembered for the next call.
    await page.getByTestId("leave-call").click();
    await joinCall(page);
    await expect(tile(page, "Bob")).toHaveAttribute("data-slot", "main", { timeout: 20_000 });
    await expect(page.getByTestId("call-strip")).toHaveCount(0);
    await expect(page.getByTestId("call-floating")).toHaveCount(0);
  });

  test("cameras go beside a shared screen, and anyone can be shown big", async ({
    page,
    browser,
  }) => {
    const bob = await startTwoPersonCall(page, browser);

    await page.getByTestId("call-present").click();
    await expect(page.getByTestId("presenter-view")).toBeVisible();
    await expect(page.getByTestId("call-main")).toHaveAttribute("data-kind", "content");
    await expect(tile(page, "Bob")).toHaveAttribute("data-slot", "strip");
    // On the stage the presenter sees the preview; the stream settings are in a dialog.
    await expect(page.getByTestId("presenter-view")).toHaveAttribute("data-compact", "true");
    await expect(page.getByTestId("presenter-audio")).toHaveCount(0);

    // The share takes the stage; both cameras go in the strip.
    await expect(bob.getByTestId("stream-viewer")).toHaveAttribute("data-state", "connected", {
      timeout: 20_000,
    });
    await expect(bob.getByTestId("call-main")).toHaveAttribute("data-kind", "content");
    await expect(tile(bob, "Alice")).toHaveAttribute("data-slot", "strip");
    await expect(tile(bob, "Bob")).toHaveAttribute("data-slot", "strip");
    await expect(bob.getByTestId("share-audio-out")).toHaveCount(0);

    // Bob shows Alice big: the share becomes a tile that keeps playing, sound included.
    await tile(bob, "Alice").click();
    await expect(tile(bob, "Alice")).toHaveAttribute("data-slot", "main");
    await expect(bob.getByTestId("stream-viewer")).toHaveCount(0);
    const share = bob.getByTestId("content-tile");
    await expect(share).toHaveAttribute("data-content", "viewing");
    await expect
      .poll(() =>
        share.getByTestId("content-video").evaluate((v: HTMLVideoElement) => v.videoWidth),
      )
      .toBeGreaterThan(0);
    await expect
      .poll(() =>
        bob
          .getByTestId("share-audio-out")
          .evaluate((a: HTMLAudioElement) => a.srcObject instanceof MediaStream),
      )
      .toBe(true);

    // And back to the share.
    await share.click();
    await expect(bob.getByTestId("stream-viewer")).toBeVisible();
    await expect(bob.getByTestId("call-main")).toHaveAttribute("data-kind", "content");

    // Stopping from the call's controls goes back to the faces.
    await page.getByTestId("call-stop-present").click();
    await expect(page.getByTestId("call-main")).toHaveAttribute("data-kind", "person");
    await expect(tile(page, "Bob")).toHaveAttribute("data-slot", "main");
    await expect(tile(bob, "Alice")).toHaveAttribute("data-slot", "main");
  });

  test("full screen keeps the stage, and its dialogs and menus work there", async ({
    page,
    browser,
  }) => {
    await startTwoPersonCall(page, browser);
    await page.getByTestId("call-present").click();
    await expect(page.getByTestId("presenter-view")).toBeVisible();

    await page.getByTestId("call-fullscreen").click();
    await expect
      .poll(() =>
        page.evaluate(() => document.fullscreenElement?.getAttribute("data-testid") ?? null),
      )
      .toBe("call-stage");
    await expect(page.getByTestId("call-stage")).toHaveAttribute("data-fullscreen", "true");
    await expect(tile(page, "Bob")).toBeVisible();

    // Only the stage is shown in full screen: the dialog and the select's options must be in it.
    const insideStage = (testId: string) =>
      page.evaluate(
        (id) =>
          !!document.fullscreenElement?.contains(document.querySelector(`[data-testid="${id}"]`)),
        testId,
      );
    await page.getByTestId("stream-settings").click();
    await expect(page.getByTestId("stream-settings-dialog")).toBeVisible();
    expect(await insideStage("stream-settings-dialog")).toBe(true);
    await page.getByTestId("quality-advanced").click();
    await page.getByTestId("quality-preset").click();
    const option = page.getByRole("option", { name: "720p · 30 FPS" });
    await expect(option).toBeVisible();
    expect(await option.evaluate((el) => !!document.fullscreenElement?.contains(el))).toBe(true);
    await option.click();
    await expect(page.getByTestId("quality-preset")).toContainText("720p");
    await page.getByTestId("presenter-audio").click();
    await expect(page.getByTestId("presenter-audio")).toHaveAttribute("data-state", "unchecked");
    // (Escape would also leave full screen.)
    await page.getByTestId("stream-settings-dialog").getByRole("button", { name: "Close" }).click();
    await expect(page.getByTestId("stream-settings-dialog")).toHaveCount(0);

    await page.getByTestId("call-layout").click();
    expect(await insideStage("layout-grid")).toBe(true);
    await page.getByTestId("layout-grid").click();
    await expect(tile(page, "Bob")).toHaveAttribute("data-slot", "grid");
    await page.mouse.click(4, 4);
    await expect(page.getByRole("menu")).toHaveCount(0);
    await expect(page.getByTestId("call-stage")).toHaveAttribute("data-fullscreen", "true");

    await page.getByTestId("call-fullscreen").click();
    await expect.poll(() => page.evaluate(() => document.fullscreenElement)).toBeNull();
  });

  test("in full screen the controls float over the picture, up only while wanted", async ({
    page,
  }) => {
    await createRoom(page, "Alice");
    await joinCall(page);
    await page.getByTestId("call-fullscreen").click();
    await expect(page.getByTestId("call-stage")).toHaveAttribute("data-fullscreen", "true");
    const overlay = page.getByTestId("call-controls-overlay");
    const { width, height } = page.viewportSize()!;

    // Away from the bottom they are out of sight, and the picture reaches under them.
    await page.mouse.move(width / 2, height / 3);
    await expect(overlay).toHaveAttribute("data-shown", "false");
    await expect(overlay).toHaveCSS("opacity", "0");
    const main = await box(page.getByTestId("call-main"));
    const dock = await box(page.getByTestId("call-controls"));
    expect(main.y + main.height).toBeGreaterThan(dock.y + dock.height / 2);

    // The mouse anywhere along the bottom of the screen brings them up.
    await page.mouse.move(8, height - 8);
    await expect(overlay).toHaveAttribute("data-shown", "true");
    await expect(overlay).toHaveCSS("opacity", "1");
    await page.mouse.move(width / 2, height / 3);
    await expect(overlay).toHaveAttribute("data-shown", "false");

    // A menu opened from them keeps them up while the mouse is away in it.
    await page.getByTestId("call-layout").click();
    await expect(page.getByRole("menu")).toBeVisible();
    await page.mouse.move(width / 2, 8);
    await expect(overlay).toHaveAttribute("data-shown", "true");
    await page.mouse.click(4, 4);
    await expect(page.getByRole("menu")).toHaveCount(0);
    await expect(overlay).toHaveAttribute("data-shown", "false");
    // Nor is the menu button's tooltip left up over the picture.
    await expect(page.getByRole("tooltip")).toHaveCount(0);

    // So does keyboard focus in them.
    await page.getByTestId("dock-people").focus();
    await page.keyboard.press("Tab");
    await expect(page.getByTestId("call-mic")).toBeFocused();
    await expect(overlay).toHaveAttribute("data-shown", "true");
    await page.mouse.click(width / 2, height / 3);
    await expect(overlay).toHaveAttribute("data-shown", "false");

    await page.getByTestId("call-fullscreen").click();
    await expect.poll(() => page.evaluate(() => document.fullscreenElement)).toBeNull();
    await expect(overlay).not.toHaveAttribute("data-shown");
  });

  test("the camera shown big fills the screen, unless that is turned off", async ({
    page,
    browser,
  }) => {
    await startTwoPersonCall(page, browser);
    // On by default, and nothing to click: Bob fills his area, cropped rather than with bars.
    const bobVideo = tile(page, "Bob").getByTestId("call-video");
    await expect(bobVideo).toHaveAttribute("data-fit", "cover");
    await expect(bobVideo).toHaveCSS("object-fit", "cover");

    await page.getByTestId("call-fullscreen").click();
    const stage = page.getByTestId("call-stage");
    await expect(stage).toHaveAttribute("data-fullscreen", "true");
    const { width, height } = page.viewportSize()!;

    // In full screen he covers the whole screen.
    await expect(stage).toHaveAttribute("data-fill", "true");
    expect(await box(page.getByTestId("call-main"))).toEqual({ x: 0, y: 0, width, height });
    await expect(bobVideo).toHaveAttribute("data-fit", "cover");
    await expect(tile(page, "Bob")).toHaveCSS("border-radius", "0px");
    // Alice still floats over him, inside the screen.
    const floating = await box(page.getByTestId("call-floating"));
    expect(floating.x + floating.width).toBeLessThanOrEqual(width);
    expect(floating.y + floating.height).toBeLessThanOrEqual(height);

    // Turned off (and remembered), the picture is whole and framed again.
    await page.getByTestId("call-layout").click();
    await page.getByTestId("layout-fill").click();
    await expect(page.getByTestId("layout-fill")).toHaveAttribute("data-state", "unchecked");
    await expect(stage).toHaveAttribute("data-fill", "false");
    await expect(bobVideo).toHaveAttribute("data-fit", "contain");
    const framed = await box(page.getByTestId("call-main"));
    expect(framed.x).toBeGreaterThan(0);
    expect(framed.width).toBeLessThan(width);
    expect(
      await page.evaluate(() => JSON.parse(localStorage.getItem("vibe:preferences")!).state),
    ).toMatchObject({ callFillScreen: false });
    await page.getByTestId("layout-fill").click();
    await expect(stage).toHaveAttribute("data-fill", "true");
  });

  test("a grid of cameras fills the screen too, without clicking one", async ({ page }) => {
    await createRoom(page, "Alice");
    await joinCall(page);
    await page.getByTestId("call-layout").click();
    await page.getByTestId("layout-grid").click();
    await closeMenu(page);
    const me = tile(page, "Alice");
    await expect(me).toHaveAttribute("data-slot", "grid");

    // Alone in the grid, the one camera covers the grid's whole area, not a 16:9 tile in it.
    const grid = await box(page.getByTestId("call-grid"));
    await expect.poll(() => box(me)).toEqual(grid);

    // In full screen, the whole screen, edge to edge.
    await page.getByTestId("call-fullscreen").click();
    await expect(page.getByTestId("call-stage")).toHaveAttribute("data-fill", "true");
    const { width, height } = page.viewportSize()!;
    await expect.poll(() => box(me)).toEqual({ x: 0, y: 0, width, height });
    await expect(me).toHaveCSS("border-radius", "0px");
    await expect(me).toHaveAttribute("data-slot", "grid");
  });

  test("a shared screen is never cropped, while a camera shown big fills the screen", async ({
    page,
    browser,
  }) => {
    const bob = await startTwoPersonCall(page, browser);
    await page.getByTestId("call-present").click();
    await expect(bob.getByTestId("stream-viewer")).toHaveAttribute("data-state", "connected", {
      timeout: 20_000,
    });
    await bob.getByTestId("call-fullscreen").click();
    const stage = bob.getByTestId("call-stage");
    await expect(stage).toHaveAttribute("data-fullscreen", "true");

    // The share is whole, in its frame, with the cameras beside it rather than over it.
    await expect(stage).toHaveAttribute("data-fill", "false");
    await expect(bob.getByTestId("remote-video")).toHaveCSS("object-fit", "contain");
    const strip = bob.getByTestId("call-strip");
    await expect(strip).toHaveAttribute("data-floating", "false");
    const viewer = await box(bob.getByTestId("stream-viewer"));
    expect(viewer.x + viewer.width).toBeLessThanOrEqual((await box(strip)).x);

    // Alice's camera shown big fills the screen; the share beside it stays whole.
    await tile(bob, "Alice").click();
    await expect(tile(bob, "Alice")).toHaveAttribute("data-slot", "main");
    await expect(stage).toHaveAttribute("data-fill", "true");
    await expect(tile(bob, "Alice").getByTestId("call-video")).toHaveAttribute("data-fit", "cover");
    await expect(strip).toHaveAttribute("data-floating", "true");
    await expect(bob.getByTestId("content-video")).toHaveAttribute("data-fit", "contain");
  });

  test("the call can be popped out into a picture-in-picture window", async ({ page, browser }) => {
    const bob = await startTwoPersonCall(page, browser);
    const supported = await page.evaluate(() => "documentPictureInPicture" in window);
    test.skip(!supported, "Document Picture-in-Picture is not available in this browser");
    void bob;

    await page.getByTestId("call-popout").click();
    await expect(page.getByTestId("call-popout")).toHaveAttribute("aria-pressed", "true");
    const popout = () =>
      page.evaluate(() => {
        const doc = (window as Window & { documentPictureInPicture?: { window: Window | null } })
          .documentPictureInPicture?.window?.document;
        if (!doc?.querySelector('[data-testid="call-popout-view"]')) return null;
        return [...doc.querySelectorAll<HTMLElement>('[data-testid="call-tile"]')].map(
          (el) => `${el.dataset.participantName}:${el.dataset.slot}`,
        );
      });
    await expect.poll(popout).toEqual(["Bob:main", "Alice:floating"]);

    // Leaving the call closes it.
    await page.getByTestId("leave-call").click();
    await expect.poll(popout).toBeNull();
  });
});
