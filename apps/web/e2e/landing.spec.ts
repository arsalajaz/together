import { expect } from "@playwright/test";
import { createRoom, participants, test } from "./helpers";

test("landing page renders the start panel", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await expect(page.getByTestId("create-room")).toBeEnabled();
  await expect(page.getByTestId("join-input")).toBeVisible();
});

test("the theme follows the device until toggled, and the choice is kept", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "dark" });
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

test("with no choice made, a light device gets the light theme", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "light" });
  await page.goto("/");
  await expect(page.locator("html")).not.toHaveClass(/dark/);
});

test("creating a room opens it with the creator as owner", async ({ page }) => {
  await createRoom(page, "Alice");
  const me = participants(page);
  await expect(me).toHaveCount(1);
  await expect(me.first()).toHaveAttribute("data-participant-name", "Alice");
  await expect(me.first().getByTestId("host-label")).toHaveText("Host");
  await expect(page.getByTestId("room-title")).toContainText("Alice");
});

test("an invalid invitation shows an error instead of navigating", async ({ page }) => {
  await page.goto("/");
  await page.getByTestId("join-input").fill("not a link");
  await page.getByTestId("join-room").click();
  await expect(page.getByText("doesn’t look like a Vibe invitation link")).toBeVisible();
  await expect(page).toHaveURL("/");
});

test("a room that does not exist says so before asking for a name", async ({ page }) => {
  await page.goto("/room/AAAAAAAAAAAAAAAAAAAAAA");
  await expect(page.getByTestId("room-error")).toHaveAttribute("data-code", "ROOM_NOT_FOUND");
  await expect(page.getByTestId("join-gate")).toHaveCount(0);
});

test("starting without a name asks for one, without leaving the page", async ({ page }) => {
  await page.goto("/");
  await page.getByTestId("display-name-input").fill("");
  await page.getByTestId("create-room").click();
  await expect(page.getByText("Add your name first")).toBeVisible();
  await expect(page.getByTestId("display-name-input")).toBeFocused();
  await expect(page).toHaveURL("/");
});

test("the extension page explains who needs it", async ({ page }) => {
  await page.goto("/");
  await page.getByTestId("extension-learn-more").click();
  await expect(page).toHaveURL("/extension");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("The Vibe extension");
});

test("a malformed room URL is a 404", async ({ page }) => {
  const response = await page.goto("/room/short");
  expect(response?.status()).toBe(404);
});
