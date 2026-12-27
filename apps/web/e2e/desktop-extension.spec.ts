import { randomUUID } from "node:crypto";
import { expect, test, type BrowserContext, type Page } from "@playwright/test";
import {
  BROWSER_FILM,
  Desktop,
  DESKTOP_VOICE,
  hear,
  look,
  PATCH,
  PEER,
  seesNewPictures,
  shareTestPicture,
  WEB_URL,
  type Report,
} from "./desktop";
import { launchWithExtension, openPopup, playerPaused, playerTime } from "./extension";
import { createRoom, joinRoom, openSettings } from "./helpers";

// The desktop app and the browser extension as its companion: the app gives a code, the extension
// is connected with it and acts as the same person. See desktop.ts for how to run it, and
// extension.ts for the simulated player. The app's own window is tested by its walkthrough.

const WATCH = "https://www.netflix.com/watch/80000001";
/** What a player does shortly after it appeared is taken for its page still loading. */
const SETTLE_MS = 2_500;

interface ChromeWithCaptures {
  tabs: { query(which: { audible: boolean }): Promise<unknown[]> };
  tabCapture: { getCapturedTabs(): Promise<Array<{ status: string }>> };
}

test.describe("the extension as the desktop app's companion", () => {
  test.skip(!PEER, "Set VIBE_DESKTOP_PEER to the built desktop peer");
  let desktop: Desktop;
  const browsers: BrowserContext[] = [];
  const browserWithExtension = async () => {
    const context = await launchWithExtension();
    browsers.push(context);
    return context;
  };
  test.beforeEach(() => {
    desktop = new Desktop();
  });
  test.afterEach(async () => {
    desktop.close();
    await Promise.all(browsers.splice(0).map((context) => context.close()));
  });

  const code = async () => (await desktop.ask<{ code: string }>("pairing:create", {})).code;
  /** What the app's own buttons send. */
  const play = async (event: "play" | "pause" | "seek", positionSeconds: number) =>
    desktop.ask(`netflix:${event}`, {
      commandId: randomUUID(),
      baseRevision: (await desktop.report()).playback!.revision,
      positionSeconds,
    });
  /** Types a code into the extension's popup, as someone copies it from the app. */
  const connect = async (popup: Page, code: string) => {
    await popup.locator("#popup-code").fill(code);
    await popup.getByRole("button", { name: "Connect", exact: true }).click();
  };
  const isPaired = (popup: Page) =>
    expect(popup.getByTestId("popup-paired")).toBeVisible({ timeout: 15_000 });
  const readyAre =
    (...names: string[]) =>
    (r: Report) =>
      r.playback!.ready.toSorted().join() === names.toSorted().join();

  test("a room of two stays one of two, and what the app does reaches both players", async () => {
    const alice = await browserWithExtension();
    const room = await alice.newPage();
    const roomId = await createRoom(room, "Alice");
    await room.getByTestId("mode-netflix").click();
    await desktop.do(`join ${WEB_URL}/room/${roomId} Dora`);
    await desktop.ask("room:mode:change", { mode: "netflix" });

    // Dora's browser knows neither the room nor who Dora is before the code.
    const doras = await browserWithExtension();
    const popup = await openPopup(doras);
    await expect(popup.getByText("Not in a room")).toBeVisible();
    const given = await code();
    expect(given).toMatch(/^[0-9A-HJKMNP-TV-Z]{8}$/);
    await connect(popup, `${given.slice(0, 4).toLowerCase()}-${given.slice(4).toLowerCase()}`);
    await isPaired(popup);
    await expect(popup.getByRole("button", { name: "Leave" })).toHaveCount(0);
    let now = await desktop.until("the extension", (r) => r.extensions.includes("Dora"));
    expect(now.people.toSorted(), "still two people").toEqual(["Alice", "Dora"]);
    await expect(
      room.locator('[data-testid="people-panel"] [data-testid="participant"]'),
    ).toHaveCount(2);
    await expect(
      room.locator('[data-participant-name="Dora"]').first().getByLabel("Extension connected"),
    ).toBeVisible();

    // Alice opens a film first. Dora comes late, to another one, and is taken to the room's.
    const alices = await alice.newPage();
    await alices.goto(WATCH);
    await expect(room.getByTestId("netflix-title")).toHaveText(/Simulated Show/, {
      timeout: 15_000,
    });
    await desktop.until("the title", (r) => r.playback!.title?.includes("Simulated Show") ?? false);
    const netflix = await doras.newPage();
    await netflix.goto("https://www.netflix.com/watch/80000999");
    await netflix.waitForURL(WATCH, { timeout: 15_000 });
    await desktop.until("both are ready", readyAre("Alice", "Dora"));
    await expect(room.getByTestId("netflix-ready-count")).toHaveText("2 of 2 ready");
    await netflix.waitForTimeout(SETTLE_MS);

    // The app's own buttons: play, skip and pause.
    await play("play", 0);
    for (const player of [alices, netflix])
      await expect.poll(() => playerPaused(player), { timeout: 8_000 }).toBe(false);
    await play("seek", 300);
    for (const player of [alices, netflix])
      await expect.poll(() => playerTime(player), { timeout: 8_000 }).toBeGreaterThan(299);
    now = await desktop.report();
    await play("pause", now.playback!.position);
    for (const player of [alices, netflix])
      await expect.poll(() => playerPaused(player), { timeout: 8_000 }).toBe(true);
    await expect
      .poll(async () => Math.abs((await playerTime(alices)) - (await playerTime(netflix))), {
        timeout: 8_000,
      })
      .toBeLessThan(0.5);

    // What Alice does on her own player reaches the app and Dora's player.
    await alices.locator("#player").evaluate((v: HTMLVideoElement) => v.play());
    await desktop.until("it plays", (r) => r.playback!.playing);
    await expect.poll(() => playerPaused(netflix), { timeout: 8_000 }).toBe(false);
    const position = (await desktop.report()).playback!.position;
    expect(Math.abs(position - (await playerTime(netflix)))).toBeLessThan(1);

    // Screens again: the film pauses for both, then the players stop following each other. The
    // connection stays.
    await desktop.ask("room:mode:change", { mode: "screen" });
    await desktop.until("screens", (r) => r.mode === "screen");
    for (const player of [alices, netflix])
      await expect.poll(() => playerPaused(player), { timeout: 8_000 }).toBe(true);
    await alices.waitForTimeout(1_000); // Until both pages know that it is over.
    await alices.locator("#player").evaluate((v: HTMLVideoElement) => v.play());
    await netflix.waitForTimeout(1_500);
    expect(await playerPaused(netflix), "Alice's film is only hers now").toBe(true);
    expect(await playerPaused(alices)).toBe(false);
    now = await desktop.report();
    expect(now.extensions.toSorted()).toEqual(["Alice", "Dora"]);
    expect(now.sharing, "nothing is shared by itself").toBe(false);
  });

  test("either side ends it, and a new code starts it again", async () => {
    const browser = await browserWithExtension();
    await desktop.do("create Dora");
    await desktop.ask("room:mode:change", { mode: "netflix" });
    const popup = await openPopup(browser);
    const first = await code();
    await connect(popup, first);
    await isPaired(popup);
    await desktop.until("the extension", (r) => r.extensions.length === 1);
    const netflix = await browser.newPage();
    await netflix.goto(WATCH);
    await desktop.until("ready", readyAre("Dora"));

    // From the browser. The person stays in the room; the code is used up.
    await popup.getByRole("button", { name: "Disconnect" }).click();
    await expect(popup.getByText("Not in a room")).toBeVisible();
    let now = await desktop.until("no extension", (r) => r.extensions.length === 0);
    expect(now.people).toEqual(["Dora"]);
    expect(now.playback!.ready, "nobody watches").toEqual([]);
    await connect(popup, first);
    await expect(popup.getByRole("alert")).toContainText("code");
    await expect(popup.getByTestId("popup-paired")).toHaveCount(0);

    // From the app.
    await connect(popup, await code());
    await isPaired(popup);
    await desktop.until("ready again", readyAre("Dora"));
    await desktop.ask("pairing:end", {});
    await expect(popup.getByText("Not in a room")).toBeVisible({ timeout: 15_000 });
    now = await desktop.until("no extension", (r) => r.extensions.length === 0);
    expect(now.people).toEqual(["Dora"]);

    // With the app itself gone, so is the extension's place.
    await connect(popup, await code());
    await isPaired(popup);
    await desktop.do("leave");
    await expect(popup.getByText("Not in a room")).toBeVisible({ timeout: 15_000 });
  });

  test("only the host plays when the room says so, whoever's extension asks", async () => {
    const alice = await browserWithExtension();
    const room = await alice.newPage();
    const roomId = await createRoom(room, "Alice");
    await room.getByTestId("mode-netflix").click();
    await desktop.do(`join ${WEB_URL}/room/${roomId} Dora`);
    const doras = await browserWithExtension();
    const popup = await openPopup(doras);
    await connect(popup, await code());
    await isPaired(popup);
    const alices = await alice.newPage();
    await alices.goto(WATCH);
    const netflix = await doras.newPage();
    await netflix.goto(WATCH);
    await desktop.until("both are ready", readyAre("Alice", "Dora"));
    await netflix.waitForTimeout(SETTLE_MS);

    await openSettings(room, "room");
    await room.getByRole("switch", { name: "Only I control what’s playing" }).click();
    await room.keyboard.press("Escape");
    await desktop.until("only the host", (r) => r.settings!.host_only_controls);

    // Neither the app nor its companion may start the film; Alice may.
    await expect(play("play", 0)).rejects.toThrow();
    await netflix.locator("#player").evaluate((v: HTMLVideoElement) => v.play());
    await expect.poll(() => playerPaused(netflix), { timeout: 8_000 }).toBe(true);
    expect((await desktop.report()).playback!.playing).toBe(false);
    expect(await playerPaused(alices)).toBe(true);
    await alices.locator("#player").evaluate((v: HTMLVideoElement) => v.play());
    await expect.poll(() => playerPaused(netflix), { timeout: 8_000 }).toBe(false);
  });

  test("a web page cannot take over, or even see, a connected extension", async () => {
    const browser = await browserWithExtension();
    await desktop.do("create Dora");
    const popup = await openPopup(browser);
    await connect(popup, await code());
    await isPaired(popup);

    // The same browser opens the website and another room there.
    const page = await browser.newPage();
    await createRoom(page, "Alice");
    await page.getByTestId("mode-netflix").click();
    await expect(page.getByTestId("step-extension")).toHaveAttribute("data-done", "true");
    await page.waitForTimeout(2_000);
    await expect(page.getByTestId("step-connected")).toHaveAttribute("data-done", "false");
    await isPaired(popup);
    const now = await desktop.report();
    expect(now.extensions).toEqual(["Dora"]);
    expect(now.people).toEqual(["Dora"]);
    // The page does not get the other room's name or invitation either.
    await expect(page.getByText("Dora")).toHaveCount(0);
  });

  /** A page of somebody else's site that shows moving pictures and plays a tone. */
  const openFilm = async (
    context: BrowserContext,
    title: string,
    tone: number,
    patch: number[],
  ) => {
    const page = await context.newPage();
    await page.route("https://film.example/**", (route) =>
      route.fulfill({
        contentType: "text/html",
        body: `<title>${title}</title><video style="position:fixed;inset:0;width:100vw;height:100vh">`,
      }),
    );
    await shareTestPicture(page, 1_280, 720, { tone, patch });
    await page.goto("https://film.example/");
    await page.locator("video").evaluate(async (video: HTMLVideoElement) => {
      video.srcObject = await navigator.mediaDevices.getDisplayMedia();
      await video.play();
    });
    return page;
  };
  /** How many tabs Chrome itself says are captured. */
  const captures = (popup: Page) =>
    popup.evaluate(async () => {
      const { tabCapture } = (globalThis as unknown as { chrome: ChromeWithCaptures }).chrome;
      const tabs = await tabCapture.getCapturedTabs();
      return tabs.filter((tab) => tab.status === "active").length;
    });

  test("one tab goes out with its own sound, and no other tab is seen or heard", async ({
    browser: plain,
  }) => {
    const { invitation } = await desktop.do<{ invitation: string }>("create Dora");
    const watcher = await (await plain.newContext()).newPage();
    await joinRoom(watcher, invitation.split("/").pop()!, "Bob");
    const dan = new Desktop();
    try {
      await dan.do(`join ${invitation} Dan`);
      const browser = await browserWithExtension();
      const popup = await openPopup(browser);
      await connect(popup, await code());
      await isPaired(popup);
      const other = await openFilm(browser, "Something private", DESKTOP_VOICE, [40, 60, 200]);
      const film = await openFilm(browser, "The film", BROWSER_FILM, PATCH);
      /** What a click on the extension's button does: the popup is about the tab in front. */
      const share = async () => {
        await film.bringToFront();
        await popup.reload();
        await popup.getByRole("button", { name: "Share this tab" }).click();
        await expect(popup.getByRole("button", { name: "Stop sharing" })).toBeVisible();
      };
      const audible = () =>
        popup.evaluate(async () => {
          const { tabs } = (globalThis as unknown as { chrome: ChromeWithCaptures }).chrome;
          return (await tabs.query({ audible: true })).length;
        });
      await expect.poll(audible, "both tabs make a sound").toBe(2);
      await share();
      const started = await desktop.until("the tab is shared", (r) => r.sharing);
      expect(started.presenter).toMatchObject({ name: "Dora", client: "extension", audio: true });
      expect(started.people.toSorted(), "nobody new").toEqual(["Bob", "Dan", "Dora"]);
      expect(started.devices, "the app itself captures nothing").toBe(0);

      // In a browser and in another desktop app: the chosen tab, also once it is not in front.
      const video = watcher.getByTestId("remote-video");
      await seesNewPictures(video);
      await dan.do("watch");
      await dan.seesMotion("the tab", (r) => r.film?.eye, "changes");
      await other.bringToFront();
      await other.waitForTimeout(1_000);
      await seesNewPictures(video);
      const { colour } = (await look(video))!;
      PATCH.forEach((part, index) => expect(Math.abs(colour[index]! - part)).toBeLessThan(40));
      await expect
        .poll(async () => (await hear(video, [BROWSER_FILM]))[0], { timeout: 15_000 })
        .toBeGreaterThan(-45);
      const [loud, quiet] = await hear(video, [BROWSER_FILM, DESKTOP_VOICE]);
      expect(loud! - quiet!, "the other tab is not heard").toBeGreaterThan(40);
      const seen = await dan.until("its tone", (r) => (r.film?.tone ?? 0) > 0.02);
      expect(seen.film!.own_voice, "and not in the other app either").toBeLessThan(0.002);
      const red = seen.film!.eye.colour;
      PATCH.forEach((part, index) => expect(Math.abs(red[index]! - part)).toBeLessThan(40));

      // It ends from the app…
      await desktop.ask("screen:stop", { sessionId: started.presenter!.session });
      await expect(popup.getByRole("button", { name: "Stop sharing" })).toHaveCount(0);
      await expect.poll(() => captures(popup)).toBe(0);
      await expect(video).toHaveCount(0);
      await dan.until("nothing to watch", (r) => !r.sharing);
      await isPaired(popup);

      // …from the browser…
      await share();
      await desktop.until("shared again", (r) => r.sharing);
      await popup.getByRole("button", { name: "Stop sharing" }).click();
      const over = await desktop.until("stopped", (r) => !r.sharing);
      expect(over.extensions, "still connected").toEqual(["Dora"]);
      await expect.poll(() => captures(popup)).toBe(0);

      // …and with the connection to the app.
      await share();
      await desktop.until("shared once more", (r) => r.sharing);
      await desktop.ask("pairing:end", {});
      await expect(popup.getByText("Not in a room")).toBeVisible({ timeout: 15_000 });
      await desktop.until("over", (r) => !r.sharing && r.extensions.length === 0);
      await expect.poll(() => captures(popup)).toBe(0);
    } finally {
      dan.close();
      await watcher.context().close();
    }
  });

  test("one person shares one thing: the app's window or the browser's tab", async () => {
    const browser = await browserWithExtension();
    await desktop.do("create Dora");
    const popup = await openPopup(browser);
    await connect(popup, await code());
    await isPaired(popup);
    await desktop.do("share 1280 720 30");
    await expect(popup.getByText("You’re sharing from the Vibe app.")).toBeVisible();
    await expect(popup.getByRole("button", { name: "Share this tab" })).toHaveCount(0);
    await desktop.do("stop");

    const film = await openFilm(browser, "The film", BROWSER_FILM, PATCH);
    await film.bringToFront();
    await popup.reload();
    await popup.getByRole("switch", { name: "Include tab audio" }).click();
    await popup.getByRole("button", { name: "Share this tab" }).click();
    const now = await desktop.until("the tab is shared", (r) => r.sharing);
    expect(now.presenter, "without sound, as chosen").toMatchObject({
      client: "extension",
      audio: false,
    });
    await expect(desktop.do("share 1280 720 30")).rejects.toThrow();
    expect((await desktop.report()).presenter).toEqual(now.presenter);
    // Leaving the room with the app ends it, with nobody at the browser.
    await desktop.do("leave");
    await expect(popup.getByText("Not in a room")).toBeVisible({ timeout: 15_000 });
    await expect.poll(() => captures(popup)).toBe(0);
  });
});
