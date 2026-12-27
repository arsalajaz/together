import { expect, type Page } from "@playwright/test";
import { Desktop, PEER, WEB_URL } from "./desktop";
import {
  createRoom,
  expectHearingSomeone,
  expectSeeing,
  joinCall,
  joinRoom,
  newParticipantPage,
  test,
  tile,
} from "./helpers";

// Two browsers and the desktop app in one call. With LIVEKIT_URL, LIVEKIT_API_KEY and
// LIVEKIT_API_SECRET in the environment (and optionally LIVEKIT_E2EE=true), three people meet over
// that call server, as in livekit.spec.ts; without them, everybody connects to everybody.
const SERVED = !!process.env.LIVEKIT_URL;
const LARGE = SERVED ? "livekit" : "mesh";

/** Where the call runs, and that `name` is seen that way, with new pictures. */
async function expectSeeingVia(page: Page, name: string, via: "livekit" | "mesh") {
  await expect(page.getByTestId("call-stage")).toHaveAttribute("data-transport", via, {
    timeout: 40_000,
  });
  await expect(tile(page, name)).toHaveAttribute("data-via", via, { timeout: 30_000 });
  await expectSeeing(page, name);
}

test.describe(`the desktop app in a call of three (${LARGE})`, () => {
  test.skip(!PEER, "Set VIBE_DESKTOP_PEER to the built desktop peer");
  test.setTimeout(150_000);
  let desktop: Desktop;
  test.beforeEach(() => {
    desktop = new Desktop();
  });
  test.afterEach(() => desktop.close());

  /** The desktop app gets pictures and sound from these people, and from nobody else. */
  async function desktopMeets(names: string[], byServer: boolean) {
    const those = (report: Awaited<ReturnType<Desktop["report"]>>) =>
      report.members.map((member) => member.name).sort();
    await desktop.until(
      `it reaches ${names.join(" and ")}, ${byServer ? "over the server" : "directly"}`,
      (r) =>
        JSON.stringify(those(r)) === JSON.stringify([...names].sort()) &&
        r.members.every((m) => m.phase === "Connected" && m.by_server === byServer),
      60_000,
    );
    for (const name of names) {
      const eye = (r: Awaited<ReturnType<Desktop["report"]>>) =>
        r.members.find((m) => m.name === name)?.eye;
      await desktop.seesMotion(`${name}'s pictures arrive`, eye, "frames");
      await desktop.until(
        `${name} is heard`,
        (r) => (r.members.find((m) => m.name === name)?.loudness ?? 0) > 0.01,
      );
    }
  }

  test("meets two browsers, and goes on with one", async ({ page, browser }) => {
    const roomId = await createRoom(page, "Bob");
    await desktop.do(`join ${WEB_URL}/room/${roomId} Dora`);
    const carol = await newParticipantPage(browser);
    await joinRoom(carol, roomId, "Carol");

    await joinCall(page);
    await desktop.do("call");
    await desktop.do("camera on");
    await expectSeeingVia(page, "Dora", "mesh");
    await desktopMeets(["Bob"], false);
    // Muted while the call moves, and still afterwards.
    await desktop.do("microphone off");
    await expect(tile(page, "Dora")).toHaveAttribute("data-muted", "true");

    await joinCall(carol);
    await expectSeeingVia(page, "Dora", LARGE);
    await expectSeeingVia(page, "Carol", LARGE);
    await expectSeeingVia(carol, "Dora", LARGE);
    await expectSeeingVia(carol, "Bob", LARGE);
    await desktopMeets(["Bob", "Carol"], SERVED);
    await expect(tile(carol, "Dora")).toHaveAttribute("data-muted", "true");
    await expect(tile(carol, "Dora")).toHaveAttribute("data-speaking", "false");
    await desktop.do("microphone on");
    await expect(tile(carol, "Dora")).toHaveAttribute("data-speaking", "true");
    await expectHearingSomeone(carol);

    // Another camera, and none for a while.
    await desktop.do("camera off");
    await expect(tile(carol, "Dora")).toHaveAttribute("data-video", "false");
    await desktop.do("camera hd");
    await expectSeeingVia(carol, "Dora", LARGE);
    await expectSeeingVia(page, "Dora", LARGE);

    await carol.getByTestId("leave-call").click();
    await expect(tile(page, "Carol")).toHaveCount(0);
    await expectSeeingVia(page, "Dora", "mesh");
    await desktopMeets(["Bob"], false);
    await expect(tile(page, "Dora")).toHaveAttribute("data-speaking", "true");
    await desktop.do("hang-up");
    await expect(tile(page, "Dora")).toHaveCount(0);
    await desktop.until("its devices are released", (r) => r.devices === 0);
  });
});
