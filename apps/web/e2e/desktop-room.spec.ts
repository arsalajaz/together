import { expect } from "@playwright/test";
import { Desktop, PEER, WEB_URL, type Report } from "./desktop";
import {
  createRoom,
  expectHearingSomeone,
  expectSeeing,
  joinCall,
  joinRoom,
  newParticipantPage,
  openPeople,
  openSettings,
  participants,
  test,
  tile,
} from "./helpers";

// What a room is and who decides in it, between the web app and the desktop app. See desktop.ts
// for how to run it. The desktop app's own window is tested by its walkthrough.
test.describe("a room with the desktop app", () => {
  test.skip(!PEER, "Set VIBE_DESKTOP_PEER to the built desktop peer");
  let desktop: Desktop;
  test.beforeEach(() => {
    desktop = new Desktop();
  });
  test.afterEach(() => desktop.close());

  const alice = (r: Report) => r.members[0]?.eye;

  test("a call goes on while either side switches what the room watches", async ({ page }) => {
    const roomId = await createRoom(page, "Alice");
    await desktop.do(`join ${WEB_URL}/room/${roomId} Dora`);
    await joinCall(page);
    await desktop.do("call");
    await desktop.do("camera on");
    await expectSeeing(page, "Dora");
    await expectHearingSomeone(page);
    await desktop.seesMotion("Alice's camera", alice, "frames");

    await page.getByTestId("room-menu").click();
    await page.getByTestId("menu-mode-netflix").click();
    await desktop.until("the room watches Netflix", (r) => r.mode === "netflix");
    await desktop.seesMotion("Alice's camera goes on", alice, "frames");
    await desktop.until("Alice's voice too", (r) => r.members[0]!.loudness > 0.02);
    await expectSeeing(page, "Dora");
    await expect(tile(page, "Dora")).toHaveAttribute("data-video", "true");
    // Nothing can be shared now, and the server agrees.
    await expect(desktop.do("share 1280 720 30")).rejects.toThrow();
    expect((await desktop.report()).devices, "voice and camera, no capture").toBe(2);

    // The desktop app returns, which starts nothing by itself.
    await desktop.ask("room:mode:change", { mode: "screen" });
    await expect(page.getByTestId("menu-mode-screen")).toHaveCount(0);
    const report = await desktop.until("screens again", (r) => r.mode === "screen");
    expect(report.sharing).toBe(false);
    await desktop.seesMotion("still talking", alice, "frames");
    await expectSeeing(page, "Dora");
  });

  test("the host changes from one app to the other and back", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Alice");
    await desktop.do(`join ${WEB_URL}/room/${roomId} Dora`);
    await openPeople(page);
    const dora = participants(page).filter({ hasText: "Dora" });
    await dora.getByTestId("participant-actions").click();
    await page.getByRole("menuitem", { name: "Make them the host" }).click();
    const { ids } = await desktop.until("Dora is the host", (r) => r.host === "Dora");
    await expect(dora.getByTestId("host-label")).toBeVisible();
    await expect(page.getByTestId("room-title")).toHaveText("Dora & Alice’s room");

    // What the desktop's settings do reaches everyone, and holds for newcomers.
    await desktop.ask("room:lock", { locked: true });
    await expect(page.getByTestId("room-title").getByLabel("Locked")).toBeVisible();
    const third = await newParticipantPage(browser);
    await third.goto(`/room/${roomId}`);
    await expect(third.getByTestId("room-error")).toHaveAttribute("data-code", "ROOM_LOCKED");
    await page.reload();
    await expect(page.getByTestId("room"), "whoever is in comes back").toBeVisible();
    await desktop.ask("room:lock", { locked: false });
    await desktop.ask("room:settings:update", { settings: { hostOnlyControls: true } });
    await page.getByTestId("room-menu").click();
    await expect(page.getByTestId("menu-mode-netflix")).toBeDisabled();
    await page.keyboard.press("Escape");

    await joinRoom(third, roomId, "Theo");
    await desktop.until("three people", (r) => r.people.length === 3);
    await desktop.ask("room:owner:transfer", { participantId: ids.Alice });
    await desktop.until("Alice is the host again", (r) => r.host === "Alice");
    await expect(desktop.ask("room:lock", { locked: true })).rejects.toThrow();
    await openPeople(page);
    await expect(
      participants(page).filter({ hasText: "Alice" }).getByTestId("host-label"),
    ).toBeVisible();
  });

  test("names, invitations to share and removals reach the other app", async ({ page }) => {
    const roomId = await createRoom(page, "Alice");
    await desktop.do(`join ${WEB_URL}/room/${roomId} Dora`);
    await openPeople(page);
    await desktop.ask("participant:update", { displayName: "Éva" });
    await expect(participants(page).filter({ hasText: "Éva" })).toHaveCount(1);
    await openSettings(page, "you");
    await page.getByTestId("settings-name").fill("李");
    await page.keyboard.press("Enter");
    const { ids } = await desktop.until("the web's new name", (r) => r.people.includes("李"));
    await page.keyboard.press("Escape");

    // Both ways: nothing is captured until the invited person chooses to.
    await desktop.ask("screen:presenter:change", { participantId: ids["李"] });
    await openPeople(page);
    await expect(participants(page).filter({ hasText: "李" })).toContainText("invited to share");
    const eva = participants(page).filter({ hasText: "Éva" });
    await eva.getByTestId("participant-actions").click();
    await page.getByRole("menuitem", { name: "Ask to share their screen" }).click();
    await expect(eva).toContainText("Invited to share");
    expect((await desktop.report()).devices).toBe(0);

    // Removed in the middle of a share.
    await desktop.do("share 1280 720 30");
    await expect(page.getByTestId("stream-viewer")).toBeVisible();
    await openPeople(page);
    await eva.getByTestId("participant-actions").click();
    await page.getByTestId("remove-participant").click();
    await expect(page.getByTestId("stream-viewer")).toHaveCount(0);
    await desktop.until("nothing runs any more", (r) => r.devices === 0 && r.people.length === 0);
  });
});
