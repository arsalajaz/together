import { expect } from "@playwright/test";
import {
  BROWSER_FILM,
  Desktop,
  DESKTOP_FILM,
  DESKTOP_VOICE,
  expectColour,
  hear,
  look,
  PEER,
  seesNewPictures,
  shareTestPicture,
  WEB_URL,
  type Report,
} from "./desktop";
import {
  createRoom,
  expectHearingSomeone,
  expectSeeing,
  joinCall,
  joinRoom,
  openPeople,
  participants,
  test,
  tile,
} from "./helpers";

test.describe("the desktop app", () => {
  test.skip(!PEER, "Set VIBE_DESKTOP_PEER to the built desktop peer");
  let desktop: Desktop;
  test.beforeEach(() => {
    desktop = new Desktop();
  });
  test.afterEach(() => desktop.close());

  test("shares a room and its chat, over the website's own address", async ({ page }) => {
    // Through the Next.js proxy, as in production, where only the website is public.
    const proxied = new Desktop(WEB_URL);
    try {
      const { invitation } = await proxied.do<{ invitation: string }>("create Dora");
      await joinRoom(page, invitation.split("/").pop()!, "Bob");
      await openPeople(page);
      await expect(participants(page)).toHaveCount(2);
      await proxied.do("chat hello from the desktop");
      await page.getByTestId("chat-toggle").click();
      await expect(page.getByTestId("chat-message")).toContainText(["hello from the desktop"]);
      await page.getByTestId("chat-input").fill("hello from the browser");
      await page.keyboard.press("Enter");
      await proxied.until("the answer arrives", (r) => r.chat.length === 2);

      await proxied.do("interrupt");
      await proxied.until("it is back", (r) => r.status === "Connected" && r.people.length === 2);
      await proxied.do("chat back again");
      const report = await proxied.until("everything once", (r) => r.chat.length === 3);
      expect(report.chat).toEqual([
        "hello from the desktop",
        "hello from the browser",
        "back again",
      ]);
      await openPeople(page);
      await expect(participants(page)).toHaveCount(2);
      await proxied.do("leave");
      await expect(participants(page)).toHaveCount(1);
    } finally {
      proxied.close();
    }
  });

  for (const [width, height] of [
    [1280, 720],
    [640, 360],
  ] as const) {
    test(`shows and plays a browser's ${height}p share`, async ({ page }) => {
      await shareTestPicture(page, width, height);
      const roomId = await createRoom(page, "Alice");
      await desktop.do(`join ${WEB_URL}/room/${roomId} Dora`);
      await page.getByTestId("share-screen").click();
      await desktop.do("watch");
      const film = (r: Report) => r.film?.eye;
      await desktop.seesMotion("new pictures", film, "changes");
      const report = await desktop.until("its sound", (r) => r.film!.tone > 0.05);
      expectColour(report.film!.eye.colour);
      console.log(
        `${height}p from Chrome: colour ${report.film!.eye.colour}, ${report.film!.stats}`,
      );

      // Stopped and started again: the old picture goes, a new one comes.
      await page.getByTestId("stop-sharing").click();
      await desktop.until("nothing is left", (r) => !r.film!.eye.showing && !r.sharing);
      await page.getByTestId("share-screen").click();
      await desktop.do("watch");
      await desktop.seesMotion("the second share", film, "changes");
    });
  }

  test("is served when it joins after the share started", async ({ page }) => {
    await shareTestPicture(page, 1280, 720);
    const roomId = await createRoom(page, "Alice");
    await page.getByTestId("share-screen").click();
    await expect(page.getByTestId("presenter-view")).toBeVisible();
    await desktop.do(`join ${WEB_URL}/room/${roomId} Dora`);
    await desktop.do("watch");
    await desktop.seesMotion("new pictures", (r) => r.film?.eye, "changes");
    await desktop.do("interrupt");
    await desktop.seesMotion("still, after a lost connection", (r) => r.film?.eye, "changes");
  });

  test("shares its picture and sound with a browser", async ({ page }) => {
    const { invitation } = await desktop.do<{ invitation: string }>("create Dora");
    await joinRoom(page, invitation.split("/").pop()!, "Bob");
    await desktop.do("share 1920 1080 60");
    const video = page.getByTestId("remote-video");
    await seesNewPictures(video);
    await expect.poll(async () => (await look(video))?.height, { timeout: 20_000 }).toBe(1080);
    const seen = (await look(video))!;
    console.log(`1080p in Chrome: colour ${seen.colour}`);
    expectColour(seen.colour);
    const [film = -Infinity, other = 0] = await hear(video, [DESKTOP_FILM, BROWSER_FILM]);
    expect(film).toBeGreaterThan(-40);
    expect(other).toBeLessThan(film - 30);

    // The page can reload, and it ends for both.
    await page.reload();
    await seesNewPictures(video);
    const speed = await video.evaluate(async (element: HTMLVideoElement) => {
      const count = () => element.getVideoPlaybackQuality().totalVideoFrames;
      const before = count();
      await new Promise((resolve) => setTimeout(resolve, 2_000));
      return (count() - before) / 2;
    });
    console.log(`1080p60 in Chrome: ${speed} frames per second; ${(await desktop.report()).sent}`);
    expect(speed).toBeGreaterThan(24);
    await desktop.do("stop");
    expect((await desktop.report()).devices).toBe(0);
    await expect(page.getByTestId("stream-viewer")).toHaveCount(0);
  });

  test("talks to a browser, with cameras, while a film runs", async ({ page }) => {
    await shareTestPicture(page, 1280, 720);
    const roomId = await createRoom(page, "Alice");
    await desktop.do(`join ${WEB_URL}/room/${roomId} Dora`);
    await joinCall(page);
    await desktop.do("call");
    await desktop.do("camera on");
    await expectSeeing(page, "Dora");
    await expectHearingSomeone(page);
    const voice = page.getByTestId("call-audio").first();
    const [spoken = -Infinity] = await hear(voice, [DESKTOP_VOICE]);
    expect(spoken).toBeGreaterThan(-60);
    const alice = (r: Report) => r.members[0]?.eye;
    await desktop.seesMotion("Alice's camera", alice, "frames");
    await desktop.until("Alice's voice (Chrome's beep)", (r) => r.members[0]!.loudness > 0.02);

    // Now the browser shares, then the desktop app takes over. The call goes on.
    await page.getByTestId("call-present").click();
    await desktop.do("watch");
    await desktop.seesMotion("the film", (r) => r.film?.eye, "changes");
    const during = await desktop.until("its sound", (r) => r.film!.tone > 0.05);
    expect(during.film!.own_voice).toBeLessThan(0.002);
    await page.getByTestId("stop-sharing").click();
    await desktop.until("the film ended", (r) => !r.sharing);
    await desktop.do("share 1280 720 30");
    const video = page.getByTestId("remote-video");
    await seesNewPictures(video);
    const [film = -Infinity, leaked = 0] = await hear(video, [DESKTOP_FILM, DESKTOP_VOICE]);
    expect(film).toBeGreaterThan(-40);
    expect(leaked, "the voice is not part of the film").toBeLessThan(film - 40);
    await desktop.seesMotion("Alice's camera goes on", alice, "frames");

    // Microphone and camera off, then goodbye. The film stays.
    await desktop.do("microphone off");
    await desktop.do("camera off");
    await expect(tile(page, "Dora")).toHaveAttribute("data-video", "false");
    await desktop.do("hang-up");
    await expect(tile(page, "Dora")).toHaveCount(0);
    await seesNewPictures(video);
    await desktop.do("leave");
    await expect(video).toHaveCount(0);
    expect((await desktop.report()).devices).toBe(0);
  });
});
