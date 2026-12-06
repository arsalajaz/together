import { expect, type Browser, type Page } from "@playwright/test";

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

export function participants(page: Page) {
  return page.getByTestId("sidebar").getByTestId("participant");
}
