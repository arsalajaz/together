import { expect, test } from "@playwright/test";
import { createRoom } from "./helpers";

test("landing page renders the start panel", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await expect(page.getByTestId("create-room")).toBeEnabled();
  await expect(page.getByTestId("join-input")).toBeVisible();
});

test("theme toggle switches between dark and light", async ({ page }) => {
  await page.goto("/");
  const html = page.locator("html");
  await expect(html).toHaveClass(/dark/);
  await page.getByTestId("theme-toggle").click();
  await expect(html).not.toHaveClass(/dark/);
  await page.reload();
  await expect(html).not.toHaveClass(/dark/);
  await page.getByTestId("theme-toggle").click();
  await expect(html).toHaveClass(/dark/);
});

test("creating a room opens it with the creator as owner", async ({ page }) => {
  await createRoom(page, "Alice");
  const me = page.getByTestId("sidebar").getByTestId("participant");
  await expect(me).toHaveCount(1);
  await expect(me.first()).toHaveAttribute("data-participant-name", "Alice");
  await expect(me.first().getByLabel("Room owner")).toBeVisible();
  await expect(page.getByTestId("room-title")).toContainText("Alice");
});

test("an invalid invitation shows an error instead of navigating", async ({ page }) => {
  await page.goto("/");
  await page.getByTestId("join-input").fill("not a link");
  await page.getByTestId("join-room").click();
  await expect(page.getByText("doesn’t look like a Together invitation link")).toBeVisible();
  await expect(page).toHaveURL("/");
});

test("a room that does not exist shows a clear error", async ({ page }) => {
  await page.goto("/room/AAAAAAAAAAAAAAAAAAAAAA");
  await expect(page.getByTestId("join-gate")).toBeVisible();
  await page.getByTestId("join-name-input").fill("Bob");
  await page.getByTestId("join-submit").click();
  await expect(page.getByTestId("room-error")).toHaveAttribute("data-code", "ROOM_NOT_FOUND");
});

test("a malformed room URL is a 404", async ({ page }) => {
  const response = await page.goto("/room/short");
  expect(response?.status()).toBe(404);
});
