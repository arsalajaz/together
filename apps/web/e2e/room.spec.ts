import { expect, test } from "@playwright/test";
import { createRoom, joinRoom, newParticipantPage, participants } from "./helpers";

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
    await page.getByTestId("settings-button").click();
    await page.getByTestId("setting-lock").click();
    await expect(page.getByTestId("setting-lock")).toHaveAttribute("data-state", "checked");
    await page.keyboard.press("Escape");

    const guest = await newParticipantPage(browser);
    await guest.goto(`/room/${roomId}`);
    await guest.getByTestId("join-name-input").fill("Mallory");
    await guest.getByTestId("join-submit").click();
    await expect(guest.getByTestId("room-error")).toHaveAttribute("data-code", "ROOM_LOCKED");
  });

  test("a full room rejects extra participants", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Alice");
    // ROOM_MAX_PARTICIPANTS is 4 in the e2e server; lower it to 2.
    await page.getByTestId("settings-button").click();
    await page.getByTestId("setting-max").click();
    await page.getByRole("option", { name: "2", exact: true }).click();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("participant-count")).toHaveText("1/2");

    const bob = await newParticipantPage(browser);
    await joinRoom(bob, roomId, "Bob");
    const carol = await newParticipantPage(browser);
    await carol.goto(`/room/${roomId}`);
    await carol.getByTestId("join-name-input").fill("Carol");
    await carol.getByTestId("join-submit").click();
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
});
