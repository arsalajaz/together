import { expect } from "@playwright/test";
import { createRoom, joinCallFromLobby, test } from "./helpers";

test.describe("mobile layout", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

  test("the people panel stays closed on small screens until opened", async ({ page }) => {
    await createRoom(page, "Alice");
    await expect(page.getByTestId("people-panel")).toHaveCount(0);
    await page.getByTestId("dock-people").click();
    const panel = page.getByTestId("people-panel");
    await expect(panel).toBeVisible();
    await expect(panel.getByTestId("participant")).toHaveCount(1);
    // It fits on the screen.
    const box = await panel.boundingBox();
    expect(box!.x + box!.width).toBeLessThanOrEqual(390);
  });

  test("the room header keeps every control on screen", async ({ page, browser }) => {
    await page.setViewportSize({ width: 360, height: 740 });
    const roomId = await createRoom(page, "Alice");
    const bob = await browser.newContext().then((context) => context.newPage());
    await bob.goto(`/room/${roomId}`);
    await bob.getByTestId("join-name-input").fill("Bob");
    await bob.getByTestId("join-submit").click();
    // A call in progress gives the dock's call button its widest form ("Join Bob").
    await joinCallFromLobby(bob);
    await expect(page.getByTestId("join-call")).toHaveAttribute("data-active", "true");
    const leave = await page.getByTestId("leave-room").boundingBox();
    expect(leave).not.toBeNull();
    expect(leave!.x + leave!.width).toBeLessThanOrEqual(360);
    const dock = await page.getByTestId("room-dock").boundingBox();
    expect(dock).not.toBeNull();
    expect(dock!.x).toBeGreaterThanOrEqual(0);
    expect(dock!.x + dock!.width).toBeLessThanOrEqual(360);
  });

  test("the landing page fits without horizontal scrolling", async ({ page }) => {
    await page.goto("/");
    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    );
    expect(overflow).toBeLessThanOrEqual(0);
  });
});
