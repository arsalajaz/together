import { expect } from "@playwright/test";
import { createRoom, joinCallFromLobby, test } from "./helpers";

test.describe("mobile layout", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

  test("the side panel becomes a sheet on small screens", async ({ page }) => {
    await createRoom(page, "Alice");
    await expect(page.getByTestId("sidebar")).toBeHidden();
    await page.getByTestId("sidebar-toggle").click();
    const sheet = page.getByTestId("sidebar-sheet");
    await expect(sheet).toBeVisible();
    await expect(sheet.getByTestId("participant")).toHaveCount(1);
  });

  test("the room header keeps every control on screen", async ({ page, browser }) => {
    await page.setViewportSize({ width: 360, height: 740 });
    const roomId = await createRoom(page, "Alice");
    const bob = await browser.newContext().then((context) => context.newPage());
    await bob.goto(`/room/${roomId}`);
    await bob.getByTestId("join-name-input").fill("Bob");
    await bob.getByTestId("join-submit").click();
    // A call in progress gives the header's call button its widest form.
    await joinCallFromLobby(bob);
    await expect(page.getByTestId("join-call")).toHaveAttribute("data-active", "true");
    const leave = await page.getByTestId("leave-room").boundingBox();
    expect(leave).not.toBeNull();
    expect(leave!.x + leave!.width).toBeLessThanOrEqual(360);
  });

  test("the landing page fits without horizontal scrolling", async ({ page }) => {
    await page.goto("/");
    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    );
    expect(overflow).toBeLessThanOrEqual(0);
  });
});
