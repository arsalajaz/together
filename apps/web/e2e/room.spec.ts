import { expect } from "@playwright/test";
import {
  createRoom,
  joinCallFromLobby,
  joinRoom,
  newParticipantPage,
  openSettings,
  participants,
  test,
} from "./helpers";

test.describe("rooms", () => {
  test("a guest joins through the invitation link and both see each other", async ({
    page,
    browser,
  }) => {
    await createRoom(page, "Alice");
    await page.getByTestId("invite-button").click();
    const link = await page.getByTestId("invite-link").inputValue();
    expect(link).toMatch(/\/room\/[A-Za-z0-9_-]{22}$/);
    await page.keyboard.press("Escape");

    const guest = await newParticipantPage(browser);
    await guest.goto(link);
    // The invitation says whose room it is.
    await expect(guest.getByTestId("join-gate")).toContainText("Alice invited you");
    await expect(guest.getByTestId("join-activity")).toContainText("1 person here");
    await guest.getByTestId("join-name-input").fill("Bob");
    await guest.getByTestId("join-submit").click();

    await expect(participants(page)).toHaveCount(2);
    await expect(participants(guest)).toHaveCount(2);
    await expect(page.locator('[data-participant-name="Bob"]')).toBeVisible();
    await expect(guest.locator('[data-participant-name="Alice"]')).toBeVisible();
  });

  test("reloading resumes the same participant without asking for a name", async ({
    page,
    browser,
  }) => {
    const roomId = await createRoom(page, "Alice");
    const guest = await newParticipantPage(browser);
    await joinRoom(guest, roomId, "Bob");
    await expect(participants(page)).toHaveCount(2);

    await guest.reload();
    await expect(guest.getByTestId("room")).toBeVisible();
    await expect(guest.getByTestId("join-gate")).toHaveCount(0);
    await expect(participants(guest)).toHaveCount(2);
    await expect(participants(page)).toHaveCount(2);
    await expect(page.locator('[data-participant-name="Bob"]')).toHaveAttribute(
      "data-status",
      "connected",
    );
  });

  test("a participant who loses the connection is shown as reconnecting, then recovers", async ({
    page,
    browser,
  }) => {
    const roomId = await createRoom(page, "Alice");
    const guest = await newParticipantPage(browser);
    await joinRoom(guest, roomId, "Bob");

    // Navigating away closes the guest's socket, like a crashed or closed tab.
    await guest.goto("about:blank");
    await expect(page.locator('[data-participant-name="Bob"]')).toHaveAttribute(
      "data-status",
      "disconnected",
    );
    await expect(page.locator('[data-participant-name="Bob"]')).toContainText("Reconnecting");

    await guest.goto(`/room/${roomId}`);
    await expect(guest.getByTestId("room")).toBeVisible();
    await expect(page.locator('[data-participant-name="Bob"]')).toHaveAttribute(
      "data-status",
      "connected",
    );
    await expect(participants(page)).toHaveCount(2);
  });

  test("leaving removes the participant for everyone", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Alice");
    const guest = await newParticipantPage(browser);
    await joinRoom(guest, roomId, "Bob");
    await expect(participants(page)).toHaveCount(2);

    await guest.getByTestId("leave-room").click();
    await guest.waitForURL("/");
    await expect(participants(page)).toHaveCount(1);
  });

  test("the owner can remove a participant", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Alice");
    const guest = await newParticipantPage(browser);
    await joinRoom(guest, roomId, "Bob");

    await page.locator('[data-participant-name="Bob"]').getByTestId("participant-actions").click();
    await page.getByTestId("remove-participant").click();
    await expect(participants(page)).toHaveCount(1);
    await expect(guest.getByTestId("room-error")).toHaveAttribute("data-code", "REMOVED_FROM_ROOM");
  });

  test("a locked room rejects new participants", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Alice");
    await openSettings(page, "room");
    await page.getByTestId("setting-lock").click();
    await expect(page.getByTestId("setting-lock")).toHaveAttribute("data-state", "checked");
    await page.keyboard.press("Escape");

    // Turned away before typing a name, with a way to try again once it's unlocked.
    const guest = await newParticipantPage(browser);
    await guest.goto(`/room/${roomId}`);
    await expect(guest.getByTestId("room-error")).toHaveAttribute("data-code", "ROOM_LOCKED");
    await expect(guest.getByTestId("room-error")).toContainText("Alice");

    await openSettings(page, "room");
    await page.getByTestId("setting-lock").click();
    await expect(page.getByTestId("setting-lock")).toHaveAttribute("data-state", "unchecked");
    await guest.getByTestId("room-error-retry").click();
    await expect(guest.getByTestId("join-gate")).toBeVisible();
  });

  test("a full room rejects extra participants", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Alice");
    // ROOM_MAX_PARTICIPANTS is 4 in the e2e server; lower it to 2.
    await openSettings(page, "room");
    await page.getByTestId("setting-max").click();
    await page.getByRole("option", { name: "2", exact: true }).click();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("participant-count")).toHaveText("1 of 2");

    const bob = await newParticipantPage(browser);
    await joinRoom(bob, roomId, "Bob");
    const carol = await newParticipantPage(browser);
    await carol.goto(`/room/${roomId}`);
    await expect(carol.getByTestId("room-error")).toHaveAttribute("data-code", "ROOM_FULL");
  });

  test("the owner switches the room to Netflix mode for everyone", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Alice");
    const guest = await newParticipantPage(browser);
    await joinRoom(guest, roomId, "Bob");

    await page.getByTestId("mode-netflix").click();
    await expect(page.getByTestId("room")).toHaveAttribute("data-mode", "netflix");
    await expect(guest.getByTestId("room")).toHaveAttribute("data-mode", "netflix");
    await expect(guest.getByTestId("netflix-panel")).toBeVisible();
    await expect(guest.getByTestId("step-extension")).toHaveAttribute("data-done", "false");
  });
  test("an empty room leads with the invite, and arrivals are announced quietly", async ({
    page,
    browser,
  }) => {
    const roomId = await createRoom(page, "Alice");
    const welcome = page.getByTestId("welcome-invite");
    await expect(welcome).toBeVisible();
    await expect(page.getByTestId("welcome-link")).toHaveValue(new RegExp(`/room/${roomId}$`));

    const guest = await newParticipantPage(browser);
    await joinRoom(guest, roomId, "Bob");
    await expect(page.getByTestId("presence-ticker")).toContainText("Bob joined");
    await expect(welcome).toHaveCount(0);
    await expect(guest.getByTestId("welcome-invite")).toHaveCount(0);
  });

  test("leaving during a call asks first", async ({ page }) => {
    await createRoom(page, "Alice");
    await joinCallFromLobby(page);
    await expect(page.getByTestId("call-stage")).toBeVisible();

    await page.getByTestId("leave-room").click();
    await expect(page.getByTestId("leave-dialog")).toContainText("leave the call");
    await page.getByRole("button", { name: "Stay" }).click();
    await expect(page.getByTestId("leave-dialog")).toHaveCount(0);
    await expect(page.getByTestId("call-stage")).toBeVisible();

    await page.getByTestId("leave-room").click();
    await page.getByTestId("leave-confirm").click();
    await page.waitForURL("/");
  });

  test("the more menu opens settings, the appearance and keyboard shortcuts", async ({ page }) => {
    await createRoom(page, "Alice");
    await openSettings(page);
    await expect(page.getByTestId("settings-name")).toHaveValue("Alice");
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("settings-dialog")).toHaveCount(0);

    // The device is light here (Playwright's default), so the menu offers the dark appearance.
    const html = page.locator("html");
    await page.getByTestId("room-menu").click();
    await page.getByTestId("room-theme-toggle").click();
    await expect(html).toHaveClass(/dark/);

    await page.keyboard.press("?");
    await expect(page.getByTestId("shortcuts-dialog")).toBeVisible();
  });
});
