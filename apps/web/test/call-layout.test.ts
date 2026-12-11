import { describe, expect, it } from "vitest";
import {
  clampStripSize,
  fillGridSize,
  gridSize,
  moveCorner,
  nearestCorner,
  nextActiveSpeaker,
  pinFor,
  resolveCallLayout,
  SPEAKER_SWITCH_MS,
  stageContentOf,
  type LayoutInput,
  type StageItem,
} from "@/lib/call-layout";

const content: StageItem = { kind: "content" };
const person = (id: string): StageItem => ({ kind: "person", id });

function input(patch: Partial<LayoutInput> = {}): LayoutInput {
  return {
    me: "me",
    members: ["me", "ann"],
    contentLive: false,
    layout: "auto",
    pinned: null,
    selfView: "floating",
    activeSpeaker: null,
    ...patch,
  };
}

describe("resolveCallLayout", () => {
  it("shows the other person big and you floating in a call of two (FaceTime)", () => {
    expect(resolveCallLayout(input())).toEqual({
      main: person("ann"),
      strip: [],
      floating: "me",
    });
  });

  it("swaps: pinning yourself floats the other person", () => {
    expect(resolveCallLayout(input({ pinned: person("me") }))).toEqual({
      main: person("me"),
      strip: [],
      floating: "ann",
    });
  });

  it("shows yourself big while you wait alone", () => {
    expect(resolveCallLayout(input({ members: ["me"] }))).toEqual({
      main: person("me"),
      strip: [],
      floating: null,
    });
    expect(resolveCallLayout(input({ members: ["me"], selfView: "hidden" })).main).toEqual({
      kind: "empty",
    });
  });

  it("puts yourself in the strip or nowhere with the other self views", () => {
    expect(resolveCallLayout(input({ selfView: "tile" }))).toEqual({
      main: person("ann"),
      strip: [person("me")],
      floating: null,
    });
    expect(resolveCallLayout(input({ selfView: "hidden" }))).toEqual({
      main: person("ann"),
      strip: [],
      floating: null,
    });
  });

  it("uses a grid in auto from three people on", () => {
    const layout = resolveCallLayout(input({ members: ["ann", "me", "bob"] }));
    expect(layout.main).toEqual({
      kind: "grid",
      items: [person("ann"), person("bob"), person("me")],
    });
    expect(layout.floating).toBeNull();
  });

  it("follows the active speaker in spotlight, and the first member before anyone spoke", () => {
    const base = input({ members: ["me", "ann", "bob"], layout: "spotlight" });
    expect(resolveCallLayout(base)).toEqual({
      main: person("ann"),
      strip: [person("bob")],
      floating: "me",
    });
    expect(resolveCallLayout({ ...base, activeSpeaker: "bob" }).main).toEqual(person("bob"));
    // Someone who left the call is not followed.
    expect(resolveCallLayout({ ...base, activeSpeaker: "gone" }).main).toEqual(person("ann"));
  });

  it("puts content big with everyone in the strip, yourself last", () => {
    expect(resolveCallLayout(input({ members: ["ann", "me", "bob"], contentLive: true }))).toEqual({
      main: content,
      strip: [person("ann"), person("bob"), person("me")],
      floating: null,
    });
    expect(resolveCallLayout(input({ contentLive: true, layout: "spotlight" })).main).toEqual(
      content,
    );
  });

  it("makes content one tile among the others in grid", () => {
    expect(resolveCallLayout(input({ contentLive: true, layout: "grid" })).main).toEqual({
      kind: "grid",
      items: [content, person("ann"), person("me")],
    });
  });

  it("shows a pinned person big beside the content", () => {
    expect(resolveCallLayout(input({ contentLive: true, pinned: person("ann") }))).toEqual({
      main: person("ann"),
      strip: [content],
      floating: "me",
    });
    expect(
      resolveCallLayout(input({ contentLive: true, layout: "grid", pinned: person("ann") })).strip,
    ).toEqual([content]);
  });

  it("ignores pins to something that is gone", () => {
    expect(resolveCallLayout(input({ pinned: content })).main).toEqual(person("ann"));
    expect(resolveCallLayout(input({ pinned: person("left") })).main).toEqual(person("ann"));
  });

  it("does not float the other person when you are big in a larger call", () => {
    expect(
      resolveCallLayout(input({ members: ["me", "ann", "bob"], pinned: person("me") })),
    ).toEqual({
      main: person("me"),
      strip: [person("ann"), person("bob")],
      floating: null,
    });
  });
});

describe("pinFor", () => {
  it("pins only what would not be big anyway", () => {
    expect(pinFor(person("me"), input())).toEqual(person("me"));
    // Clicking the other person while yourself is big goes back to the automatic layout.
    expect(pinFor(person("ann"), input({ pinned: person("me") }))).toBeNull();
    expect(pinFor(content, input({ contentLive: true, pinned: person("ann") }))).toBeNull();
  });
});

describe("gridSize", () => {
  it("picks the columns that make tiles largest", () => {
    // Two tiles side by side in a wide area, stacked in a tall one.
    expect(gridSize(2, 1600, 600).columns).toBe(2);
    expect(gridSize(2, 400, 800).columns).toBe(1);
    expect(gridSize(4, 1600, 900).columns).toBe(2);
    expect(gridSize(1, 1600, 900)).toEqual({ columns: 1, tileWidth: 1600, tileHeight: 900 });
  });

  it("handles an unmeasured area", () => {
    expect(gridSize(3, 0, 0).tileWidth).toBe(0);
  });
});

describe("corners", () => {
  it("snaps to the nearest corner", () => {
    expect(nearestCorner(10, 10, 100, 100)).toBe("top-left");
    expect(nearestCorner(90, 80, 100, 100)).toBe("bottom-right");
  });

  it("moves with arrow keys", () => {
    expect(moveCorner("bottom-right", "ArrowUp")).toBe("top-right");
    expect(moveCorner("top-right", "ArrowLeft")).toBe("top-left");
    expect(moveCorner("top-left", "Enter")).toBe("top-left");
  });
});

describe("clampStripSize", () => {
  it("stays within the limits and half the stage", () => {
    expect(clampStripSize(10, "width", 1200)).toBe(120);
    expect(clampStripSize(900, "width", 1200)).toBe(480);
    expect(clampStripSize(400, "width", 600)).toBe(300);
    expect(clampStripSize(100, "height", 0)).toBe(100);
  });
});

describe("nextActiveSpeaker", () => {
  const none = { id: null, since: 0 };

  it("follows the first other voice, never yours", () => {
    expect(nextActiveSpeaker(none, ["me", "ann"], "me", 10)).toEqual({ id: "ann", since: 10 });
    expect(nextActiveSpeaker(none, ["me"], "me", 10)).toBe(none);
  });

  it("stays on the last speaker through silence", () => {
    const ann = { id: "ann", since: 0 };
    expect(nextActiveSpeaker(ann, [], "me", 60_000)).toBe(ann);
  });

  it("waits before moving to someone else", () => {
    const ann = { id: "ann", since: 1_000 };
    expect(nextActiveSpeaker(ann, ["bob"], "me", 1_000 + SPEAKER_SWITCH_MS - 1)).toBe(ann);
    expect(nextActiveSpeaker(ann, ["bob"], "me", 1_000 + SPEAKER_SWITCH_MS)).toEqual({
      id: "bob",
      since: 1_000 + SPEAKER_SWITCH_MS,
    });
    expect(nextActiveSpeaker(ann, ["ann", "bob"], "me", 99_999)).toBe(ann);
  });
});

describe("stageContentOf", () => {
  const idle = { status: "idle", presenterId: null, presenterClient: null } as const;
  const live = (presenterId: string, presenterClient: "web" | "extension" = "web") =>
    ({ status: "live", presenterId, presenterClient }) as const;
  const base = { mode: "screen", screen: idle, me: "me", presentingHere: false } as const;

  it("knows what the room shows besides the people", () => {
    expect(stageContentOf(base)).toBeNull();
    expect(stageContentOf({ ...base, mode: "netflix" })).toBe("netflix");
    expect(stageContentOf({ ...base, presentingHere: true })).toBe("presenting");
    expect(stageContentOf({ ...base, screen: live("me"), presentingHere: true })).toBe(
      "presenting",
    );
    expect(stageContentOf({ ...base, screen: live("ann") })).toBe("viewing");
    // Someone else's share wins over a share this tab is still starting.
    expect(stageContentOf({ ...base, screen: live("ann"), presentingHere: true })).toBe("viewing");
    expect(stageContentOf({ ...base, screen: live("me", "extension") })).toBe("extension");
  });
});

describe("fillGridSize", () => {
  it("covers the whole area with equal cells", () => {
    expect(fillGridSize(1, 1440, 900, 2)).toEqual({ columns: 1, tileWidth: 1440, tileHeight: 900 });
    expect(fillGridSize(2, 1280, 720, 2)).toEqual({ columns: 2, tileWidth: 639, tileHeight: 720 });
    // Three: two rows of two cells, the last row centered.
    expect(fillGridSize(3, 1440, 900, 2)).toEqual({ columns: 2, tileWidth: 719, tileHeight: 449 });
  });

  it("has nothing to size without tiles or space", () => {
    expect(fillGridSize(0, 1440, 900)).toMatchObject({ tileWidth: 0, tileHeight: 0 });
    expect(fillGridSize(2, 0, 0)).toMatchObject({ tileWidth: 0, tileHeight: 0 });
  });
});
