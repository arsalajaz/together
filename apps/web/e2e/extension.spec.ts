import { expect, test, type Page } from "@playwright/test";
import { launchWithExtension, openPopup, playerPaused, playerTime, WEB_URL } from "./extension";

// The real built extension with the web app. See extension.ts for what is real and what is not.

const SETTLE_MS = 2_500;

test.describe.configure({ mode: "serial" });

async function createRoom(page: Page, name: string): Promise<string> {
  await page.goto(`${WEB_URL}/`);
  await page.getByTestId("display-name-input").fill(name);
  await page.getByTestId("create-room").click();
  await page.waitForURL(/\/room\/[A-Za-z0-9_-]{22}$/);
  return new URL(page.url()).pathname.split("/").pop()!;
}

async function joinRoom(page: Page, roomId: string, name: string) {
  await page.goto(`${WEB_URL}/room/${roomId}`);
  await page.getByTestId("join-name-input").fill(name);
  await page.getByTestId("join-submit").click();
  await expect(page.getByTestId("room")).toBeVisible();
}

test("the web app detects the extension, which joins as the same participant", async () => {
  const context = await launchWithExtension();
  try {
    const page = await context.newPage();
    await createRoom(page, "Alice");
    const me = page.locator('[data-testid="people-panel"] [data-participant-name="Alice"]');
    await expect(me.getByLabel("Extension connected")).toBeVisible({ timeout: 15_000 });

    await page.getByTestId("mode-netflix").click();
    await expect(page.getByTestId("step-extension")).toHaveAttribute("data-done", "true");
    await expect(page.getByTestId("step-connected")).toHaveAttribute("data-done", "true");
  } finally {
    await context.close();
  }
});

test("playback stays in sync between two browsers through the extension (simulated Netflix page)", async () => {
  const alice = await launchWithExtension();
  const bob = await launchWithExtension();
  try {
    const aliceRoom = await alice.newPage();
    const roomId = await createRoom(aliceRoom, "Alice");
    await aliceRoom.getByTestId("mode-netflix").click();
    await expect(aliceRoom.getByTestId("step-connected")).toHaveAttribute("data-done", "true", {
      timeout: 15_000,
    });

    const bobRoom = await bob.newPage();
    await joinRoom(bobRoom, roomId, "Bob");
    await expect(bobRoom.getByTestId("step-connected")).toHaveAttribute("data-done", "true", {
      timeout: 15_000,
    });

    // Alice opens a title: the room adopts it.
    const aliceNetflix = await alice.newPage();
    await aliceNetflix.goto("https://www.netflix.com/watch/80000001");
    await expect(aliceRoom.getByTestId("netflix-title")).toHaveText(/Simulated Show/, {
      timeout: 15_000,
    });
    await expect(aliceRoom.getByTestId("step-ready")).toHaveAttribute("data-done", "true", {
      timeout: 15_000,
    });

    // Bob opens a different title and is taken to the room's title.
    const bobNetflix = await bob.newPage();
    await bobNetflix.goto("https://www.netflix.com/watch/80000999");
    await bobNetflix.waitForURL("https://www.netflix.com/watch/80000001", { timeout: 15_000 });
    await expect(bobRoom.getByTestId("step-ready")).toHaveAttribute("data-done", "true", {
      timeout: 15_000,
    });
    await bobNetflix.waitForTimeout(SETTLE_MS);

    // Play on Alice's player reaches Bob's.
    await aliceNetflix.locator("#player").evaluate((v: HTMLVideoElement) => v.play());
    await expect.poll(() => playerPaused(bobNetflix), { timeout: 8_000 }).toBe(false);

    // Seek forward on Alice's player: Bob seeks through the page-world player interface.
    await aliceNetflix.waitForTimeout(1_000);
    await aliceNetflix.locator("#player").evaluate((v: HTMLVideoElement) => {
      v.currentTime = 300;
    });
    await expect.poll(() => playerTime(bobNetflix), { timeout: 8_000 }).toBeGreaterThan(299);
    expect(
      await bobNetflix.evaluate(() => (window as unknown as { __seeks: number[] }).__seeks.length),
    ).toBeGreaterThan(0);

    // Pause on Bob's side reaches Alice.
    await bobNetflix.locator("#player").evaluate((v: HTMLVideoElement) => v.pause());
    await expect.poll(() => playerPaused(aliceNetflix), { timeout: 8_000 }).toBe(true);
    await expect
      .poll(
        async () => Math.abs((await playerTime(aliceNetflix)) - (await playerTime(bobNetflix))),
        { timeout: 8_000 },
      )
      .toBeLessThan(0.5);

    // The web app reflects the shared state.
    await expect(aliceRoom.getByTestId("netflix-status")).toHaveText("Paused");
    await expect(bobRoom.getByTestId("netflix-ready-count")).toHaveText("2 of 2 ready");

    // The room's dock skips forward and plays for everyone.
    const before = await playerTime(bobNetflix);
    await aliceRoom.getByTestId("dock-forward").click();
    await expect.poll(() => playerTime(bobNetflix), { timeout: 8_000 }).toBeGreaterThan(before + 9);
    await aliceRoom.getByTestId("dock-play-pause").click();
    await expect.poll(() => playerPaused(bobNetflix), { timeout: 8_000 }).toBe(false);
    await expect(aliceRoom.getByTestId("netflix-status")).toHaveText("Playing");
  } finally {
    await alice.close();
    await bob.close();
  }
});

test("the popup shows the active room", async () => {
  const context = await launchWithExtension();
  try {
    const page = await context.newPage();
    await createRoom(page, "Alice");
    await expect(
      page.locator('[data-participant-name="Alice"]').first().getByLabel("Extension connected"),
    ).toBeVisible({ timeout: 15_000 });

    const popup = await openPopup(context);
    await expect(popup.getByText("Connected")).toBeVisible();
    await expect(popup.getByText("Alice’s room")).toBeVisible();
    await expect(popup.getByText("Screen sharing")).toBeVisible();
    await expect(popup.getByRole("button", { name: "Share this tab" })).toBeVisible();

    // Leaving from the popup removes the participant (the web app returns to an error/join state).
    await popup.getByRole("button", { name: "Leave" }).click();
    await expect(popup.getByText("Not in a room")).toBeVisible();
  } finally {
    await context.close();
  }
});

test("a room handed over while the extension is already connected syncs (no stuck “Connecting…”)", async () => {
  const context = await launchWithExtension();
  try {
    const page = await context.newPage();
    await createRoom(page, "Alice");
    await expect(
      page.locator('[data-participant-name="Alice"]').first().getByLabel("Extension connected"),
    ).toBeVisible({ timeout: 15_000 });

    const popup = await openPopup(context);
    await expect(popup.getByText("Connected", { exact: true })).toBeVisible();

    // Leaving ends the session but keeps the offscreen socket connected, as does a session lost
    // to a server restart. The next room then resumes on that open socket.
    await popup.getByRole("button", { name: "Leave" }).click();
    await expect(popup.getByText("Not in a room")).toBeVisible();

    await createRoom(page, "Alice");
    await page.getByTestId("mode-netflix").click();
    await expect(popup.getByText("Connected", { exact: true })).toBeVisible({ timeout: 15_000 });

    // Netflix sync only starts while the session is "connected".
    const netflix = await context.newPage();
    await netflix.goto("https://www.netflix.com/watch/80000001");
    await expect(page.getByTestId("step-ready")).toHaveAttribute("data-done", "true", {
      timeout: 15_000,
    });
  } finally {
    await context.close();
  }
});
