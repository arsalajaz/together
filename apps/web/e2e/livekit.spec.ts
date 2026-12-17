import { expect, type Page } from "@playwright/test";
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

// Needs a real LiveKit server: export LIVEKIT_URL, LIVEKIT_API_KEY and LIVEKIT_API_SECRET (and
// optionally LIVEKIT_E2EE=true) before running the tests. Skipped otherwise.

async function expectTransport(page: Page, transport: "mesh" | "livekit") {
  await expect(page.getByTestId("call-stage")).toHaveAttribute("data-transport", transport, {
    timeout: 30_000,
  });
}

/** `name`'s tile on `page` is fed through `via`, with their camera decoded. */
async function expectSeeingVia(page: Page, name: string, via: "mesh" | "livekit") {
  await expect(tile(page, name)).toHaveAttribute("data-via", via, { timeout: 30_000 });
  await expectSeeing(page, name);
}

test.describe("calls on LiveKit", () => {
  test.skip(
    !process.env.LIVEKIT_URL,
    "Needs LIVEKIT_URL, LIVEKIT_API_KEY and LIVEKIT_API_SECRET in the environment.",
  );
  test.setTimeout(150_000);

  test("a third person moves the call to LiveKit; it goes back to peer to peer when they leave", async ({
    page,
    browser,
  }) => {
    const roomId = await createRoom(page, "Alice");
    const bob = await newParticipantPage(browser);
    const carol = await newParticipantPage(browser);
    await joinRoom(bob, roomId, "Bob");
    await joinRoom(carol, roomId, "Carol");

    // Two people: peer to peer, as always.
    await joinCall(page);
    await joinCall(bob);
    await expectTransport(page, "mesh");
    await expectSeeingVia(page, "Bob", "mesh");
    await expectSeeingVia(bob, "Alice", "mesh");

    // A third: everyone moves to LiveKit, and sees and hears everyone else through it.
    await joinCall(carol);
    for (const p of [page, bob, carol]) await expectTransport(p, "livekit");
    const views: Array<[Page, string[]]> = [
      [page, ["Bob", "Carol"]],
      [bob, ["Alice", "Carol"]],
      [carol, ["Alice", "Bob"]],
    ];
    for (const [p, names] of views) {
      for (const name of names) await expectSeeingVia(p, name, "livekit");
      await expectHearingSomeone(p);
    }

    // Pausing Bob's subscriptions should leave Alice and Carol's conversation intact.
    await bob.getByTestId("call-devices").click();
    await bob.getByTestId("call-mode-audio").click();
    await expect(tile(bob, "Alice")).toHaveAttribute("data-video", "false");
    await expect(tile(bob, "Carol")).toHaveAttribute("data-video", "false");
    await expectHearingSomeone(bob);
    await expectSeeingVia(page, "Carol", "livekit");
    await bob.getByTestId("call-devices").click();
    await bob.getByTestId("call-mode-auto").click();
    await expectSeeingVia(bob, "Alice", "livekit");
    await bob.getByTestId("call-camera").click();
    await expectSeeingVia(page, "Bob", "livekit");

    // Carol leaves: after a short delay the two left go back to peer to peer.
    await carol.getByTestId("leave-call").click();
    await expect(tile(page, "Carol")).toHaveCount(0);
    await expectTransport(page, "mesh");
    await expectTransport(bob, "mesh");
    await expectSeeingVia(page, "Bob", "mesh");
    await expectSeeingVia(bob, "Alice", "mesh");
    await expectHearingSomeone(page);
  });
});
