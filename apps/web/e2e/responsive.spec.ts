import { expect, test } from "@playwright/test";
import { createRoom } from "./helpers";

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

  test("the landing page fits without horizontal scrolling", async ({ page }) => {
    await page.goto("/");
    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    );
    expect(overflow).toBeLessThanOrEqual(0);
  });
});
