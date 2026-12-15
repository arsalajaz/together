import { expect, type Page } from "@playwright/test";
import { createRoom, joinRoom, newParticipantPage, test } from "./helpers";

async function openChat(page: Page) {
  const toggle = page.getByTestId("chat-toggle");
  if ((await toggle.getAttribute("aria-expanded")) !== "true") await toggle.click();
  await expect(page.getByTestId("chat-panel")).toBeVisible();
}

async function send(page: Page, text: string) {
  const input = page.getByTestId("chat-input");
  await input.fill(text);
  await input.press("Enter");
  await expect(input).toHaveValue("");
}

function messages(page: Page) {
  return page.getByTestId("chat-message-text");
}

test.describe("chat", () => {
  test("people in a room chat, and messages that arrive while it is closed are counted", async ({
    page,
    browser,
  }) => {
    const roomId = await createRoom(page, "Alice");
    const bob = await newParticipantPage(browser);
    await joinRoom(bob, roomId, "Bob");

    await openChat(page);
    await expect(page.getByTestId("chat-panel")).toContainText("No messages yet");
    await send(page, "Popcorn’s ready 🍿");
    await expect(messages(page)).toHaveText(["Popcorn’s ready 🍿"]);
    await expect(page.getByTestId("chat-message")).toHaveAttribute("data-mine", "true");

    // Bob's chat is closed: the button counts the message, and a toast shows it.
    await expect(bob.getByTestId("chat-toggle")).toHaveAttribute("data-unread", "1");
    await expect(bob.getByText("Popcorn’s ready 🍿")).toBeVisible();
    await openChat(bob);
    await expect(bob.getByTestId("chat-toggle")).toHaveAttribute("data-unread", "0");
    await expect(bob.getByTestId("chat-panel").getByText("Alice")).toBeVisible();

    await send(bob, "Coming!");
    await expect(messages(page)).toHaveText(["Popcorn’s ready 🍿", "Coming!"]);
    await expect(messages(bob)).toHaveText(["Popcorn’s ready 🍿", "Coming!"]);
    // Alice had the chat open: nothing unread.
    await expect(page.getByTestId("chat-toggle")).toHaveAttribute("data-unread", "0");
  });

  test("the chat is still there after a reload, and for someone who joins later", async ({
    page,
    browser,
  }) => {
    const roomId = await createRoom(page, "Alice");
    await openChat(page);
    await send(page, "First!");
    await page.reload();
    await expect(page.getByTestId("room")).toBeVisible();
    await openChat(page);
    await expect(messages(page)).toHaveText(["First!"]);

    const bob = await newParticipantPage(browser);
    await joinRoom(bob, roomId, "Bob");
    // What was said before Bob arrived is history, not unread.
    await expect(bob.getByTestId("chat-toggle")).toHaveAttribute("data-unread", "0");
    await openChat(bob);
    await expect(messages(bob)).toHaveText(["First!"]);
  });

  test("the chat takes the people panel's place", async ({ page }) => {
    await createRoom(page, "Alice");
    // On a wide screen the people panel starts open while nothing is on.
    await expect(page.getByTestId("people-panel")).toBeVisible();
    await openChat(page);
    await expect(page.getByTestId("people-panel")).toHaveCount(0);
    await page.getByTestId("people-toggle").click();
    await expect(page.getByTestId("people-panel")).toBeVisible();
    await expect(page.getByTestId("chat-panel")).toHaveCount(0);
    // Escape closes the chat while typing in it.
    await openChat(page);
    await page.getByTestId("chat-input").press("Escape");
    await expect(page.getByTestId("chat-panel")).toHaveCount(0);
  });
});
