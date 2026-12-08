import { test as base, expect, type Browser, type Page } from "@playwright/test";

/**
 * Playwright's `test`, plus closing every browser context a test opened (each extra
 * participant from `newParticipantPage`) when it ends. Left open, those pages keep their rooms,
 * calls and cameras running for the rest of the worker's tests and slow everything down.
 */
export const test = base.extend<{ closeOpenedContexts: void }>({
  closeOpenedContexts: [
    async ({ browser }, use) => {
      const before = new Set(browser.contexts());
      await use();
      await Promise.all(
        browser
          .contexts()
          .filter((context) => !before.has(context))
          .map((context) => context.close()),
      );
    },
    { auto: true },
  ],
});

/** Creates a room from the landing page and returns its id. */
export async function createRoom(page: Page, name: string): Promise<string> {
  await page.goto("/");
  await page.getByTestId("display-name-input").fill(name);
  await page.getByTestId("create-room").click();
  await page.waitForURL(/\/room\/[A-Za-z0-9_-]{22}$/);
  await expect(page.getByTestId("room")).toBeVisible();
  const roomId = new URL(page.url()).pathname.split("/").pop();
  if (!roomId) throw new Error("No room id in URL");
  return roomId;
}

/** Opens an invitation link and joins with a display name. */
export async function joinRoom(page: Page, roomId: string, name: string): Promise<void> {
  await page.goto(`/room/${roomId}`);
  await expect(page.getByTestId("join-gate")).toBeVisible();
  await page.getByTestId("join-name-input").fill(name);
  await page.getByTestId("join-submit").click();
  await expect(page.getByTestId("room")).toBeVisible();
}

/** A page in its own browser context (separate storage = separate participant). */
export async function newParticipantPage(browser: Browser): Promise<Page> {
  const context = await browser.newContext();
  return context.newPage();
}

/**
 * People in the room, as the people panel lists them. On a wide screen the panel is open while
 * nothing is on; elsewhere call `openPeople` first.
 */
export function participants(page: Page) {
  return page.getByTestId("people-panel").getByTestId("participant");
}

/** Opens the people panel from the header's faces, if it isn't open already. */
export async function openPeople(page: Page): Promise<void> {
  const toggle = page.getByTestId("people-toggle");
  if ((await toggle.getAttribute("aria-expanded")) !== "true") await toggle.click();
  await expect(page.getByTestId("people-panel")).toBeVisible();
}

/** Opens Settings from the room's "more" menu, on a tab ("you", "room" or "advanced"). */
export async function openSettings(page: Page, tab?: "you" | "room" | "advanced"): Promise<void> {
  await page.getByTestId("room-menu").click();
  await page.getByTestId("settings-button").click();
  await expect(page.getByTestId("settings-dialog")).toBeVisible();
  if (tab) await page.getByTestId(`settings-tab-${tab}`).click();
}

/** Opens the call lobby, turns the camera on (it starts off) and joins. */
export async function joinCallFromLobby(page: Page): Promise<void> {
  await page.getByTestId("join-call").click();
  const camera = page.getByTestId("call-lobby-camera");
  await expect(page.getByTestId("call-lobby-mic")).toHaveAttribute("data-on", "true");
  if ((await camera.getAttribute("data-on")) !== "true") await camera.click();
  await expect(camera).toHaveAttribute("data-on", "true");
  await page.getByTestId("call-lobby-join").click();
}
