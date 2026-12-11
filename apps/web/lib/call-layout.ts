/**
 * Call layouts: decides what goes where on the call stage. Pure functions, so every rule is
 * unit tested (test/call-layout.test.ts); the components only render the result.
 *
 * The stage has a main area, an optional strip of smaller tiles beside it, and an optional
 * floating tile over the main area (FaceTime's picture-in-picture self view).
 */

export const CALL_LAYOUTS = ["auto", "spotlight", "grid"] as const;
/** auto: picks for you · spotlight: one person or the shared content big · grid: equal tiles. */
export type CallLayoutMode = (typeof CALL_LAYOUTS)[number];

export const STRIP_PLACEMENTS = ["right", "left", "top", "bottom", "hidden"] as const;
/** Where the smaller tiles go, relative to the main area. */
export type StripPlacement = (typeof STRIP_PLACEMENTS)[number];

export const SELF_VIEWS = ["floating", "tile", "hidden"] as const;
/** How you see yourself. Others always see you. */
export type SelfView = (typeof SELF_VIEWS)[number];

export const CORNERS = ["top-left", "top-right", "bottom-left", "bottom-right"] as const;
export type Corner = (typeof CORNERS)[number];

/** Something that can be shown on the stage: the room's content (a shared screen or the watch party) or a person. */
export type StageItem = { kind: "content" } | { kind: "person"; id: string };

export type StageMain = StageItem | { kind: "grid"; items: StageItem[] } | { kind: "empty" };

export interface LayoutInput {
  /** This participant. */
  me: string;
  /** The call's members in the order they joined, this participant included. */
  members: readonly string[];
  /** There is content to show: a live or starting screen share, or the watch party panel. */
  contentLive: boolean;
  layout: CallLayoutMode;
  /** Chosen by the user: always shown big while it exists. */
  pinned: StageItem | null;
  selfView: SelfView;
  /** The last person (not this participant) who spoke. */
  activeSpeaker: string | null;
}

export interface ResolvedLayout {
  main: StageMain;
  /** Smaller tiles, in this order: content, the others in join order, yourself. */
  strip: StageItem[];
  /** Participant id shown floating over the main area. */
  floating: string | null;
}

const CONTENT: StageItem = { kind: "content" };

function person(id: string): StageItem {
  return { kind: "person", id };
}

export function sameItem(
  a: StageItem | StageMain | null,
  b: StageItem | StageMain | null,
): boolean {
  if (!a || !b || a.kind !== b.kind) return false;
  if (a.kind === "person" && b.kind === "person") return a.id === b.id;
  return a.kind === "content";
}

export function itemKey(item: StageItem): string {
  return item.kind === "content" ? "content" : `person:${item.id}`;
}

/** A pin only counts while what it points at is on the stage. */
export function isPinValid(
  input: Pick<LayoutInput, "pinned" | "members" | "contentLive">,
): boolean {
  const { pinned } = input;
  if (!pinned) return false;
  return pinned.kind === "content" ? input.contentLive : input.members.includes(pinned.id);
}

/**
 * The stage for the given state:
 *
 * 1. A pinned item is the main item.
 * 2. Otherwise a grid of equal tiles in Grid, and in Auto when 3 or more people share no content.
 * 3. Otherwise the content while there is some.
 * 4. Otherwise the last person who spoke (or the first other member), or yourself when alone.
 *
 * With the floating self view, you float over the main person; when you are the main person
 * in a call of two, the other person floats instead (FaceTime's swap). Beside content and in
 * a grid you are a tile like everyone else.
 */
export function resolveCallLayout(input: LayoutInput): ResolvedLayout {
  const { me, contentLive, layout, selfView } = input;
  const others = input.members.filter((id) => id !== me);
  const showSelf = selfView !== "hidden" && input.members.includes(me);
  const everything: StageItem[] = [
    ...(contentLive ? [CONTENT] : []),
    ...others.map(person),
    ...(showSelf ? [person(me)] : []),
  ];

  let main: StageItem | null = isPinValid(input) ? input.pinned : null;
  if (!main) {
    if (layout === "grid" || (layout === "auto" && !contentLive && others.length >= 2)) {
      return {
        main: everything.length > 0 ? { kind: "grid", items: everything } : { kind: "empty" },
        strip: [],
        floating: null,
      };
    }
    if (contentLive) main = CONTENT;
    else if (others.length > 0) {
      const speaker = input.activeSpeaker;
      main = person(speaker && others.includes(speaker) ? speaker : others[0]!);
    } else if (showSelf) main = person(me);
  }
  if (!main) return { main: { kind: "empty" }, strip: [], floating: null };

  let floating: string | null = null;
  if (main.kind === "person" && selfView === "floating") {
    if (main.id !== me) floating = me;
    else if (others.length === 1) floating = others[0]!;
  }
  const strip = everything.filter(
    (item) => !sameItem(item, main) && !(item.kind === "person" && item.id === floating),
  );
  return { main, strip, floating };
}

/**
 * What clicking a tile should pin to show it big: nothing when it would be shown big without
 * a pin, so the stage goes back to choosing for itself.
 */
export function pinFor(item: StageItem, input: LayoutInput): StageItem | null {
  const unpinned = resolveCallLayout({ ...input, pinned: null });
  return sameItem(unpinned.main, item) ? null : item;
}

export interface GridSize {
  columns: number;
  tileWidth: number;
  tileHeight: number;
}

/** The column count that makes `count` tiles of the given aspect ratio as large as possible. */
export function gridSize(
  count: number,
  width: number,
  height: number,
  gap = 8,
  aspect = 16 / 9,
): GridSize {
  let best: GridSize = { columns: 1, tileWidth: 0, tileHeight: 0 };
  if (count <= 0 || width <= 0 || height <= 0) return best;
  for (let columns = 1; columns <= count; columns++) {
    const rows = Math.ceil(count / columns);
    const maxWidth = (width - gap * (columns - 1)) / columns;
    const maxHeight = (height - gap * (rows - 1)) / rows;
    const tileWidth = Math.floor(Math.min(maxWidth, maxHeight * aspect));
    if (tileWidth > best.tileWidth)
      best = { columns, tileWidth, tileHeight: Math.floor(tileWidth / aspect) };
  }
  return best;
}

/**
 * "Fill the screen" for a grid of cameras: equal cells covering the whole area, in the column
 * count `gridSize` picks (so the cells stay close to the cameras' shape, which are cropped to
 * fit). The last row is centered when it isn't full.
 */
export function fillGridSize(count: number, width: number, height: number, gap = 8): GridSize {
  const { columns } = gridSize(count, width, height, gap);
  if (count <= 0 || width <= 0 || height <= 0) return { columns, tileWidth: 0, tileHeight: 0 };
  const rows = Math.ceil(count / columns);
  return {
    columns,
    tileWidth: Math.floor((width - gap * (columns - 1)) / columns),
    tileHeight: Math.floor((height - gap * (rows - 1)) / rows),
  };
}

/** The corner nearest to a point inside a box of the given size. */
export function nearestCorner(x: number, y: number, width: number, height: number): Corner {
  return `${y < height / 2 ? "top" : "bottom"}-${x < width / 2 ? "left" : "right"}`;
}

/** Moves a corner one step in an arrow key's direction. */
export function moveCorner(corner: Corner, key: string): Corner {
  const [vertical, horizontal] = corner.split("-") as ["top" | "bottom", "left" | "right"];
  if (key === "ArrowUp") return `top-${horizontal}`;
  if (key === "ArrowDown") return `bottom-${horizontal}`;
  if (key === "ArrowLeft") return `${vertical}-left`;
  if (key === "ArrowRight") return `${vertical}-right`;
  return corner;
}

/** Strip size limits in CSS pixels: width beside the main area, height above or below it. */
export const STRIP_SIZE = {
  width: { min: 120, max: 480, default: 224 },
  height: { min: 72, max: 320, default: 120 },
} as const;

/** Keeps the strip within its limits and at most half of the stage. */
export function clampStripSize(size: number, axis: "width" | "height", stage: number): number {
  const { min, max } = STRIP_SIZE[axis];
  const limit = stage > 0 ? Math.max(min, Math.min(max, Math.floor(stage / 2))) : max;
  return Math.round(Math.min(limit, Math.max(min, size)));
}

/** Minimum time the spotlight stays on someone before it follows another voice. */
export const SPEAKER_SWITCH_MS = 1_500;

export interface ActiveSpeaker {
  id: string | null;
  since: number;
}

/**
 * The person the spotlight follows. It stays on the last person who spoke (silence changes
 * nothing), never follows your own voice, and waits {@link SPEAKER_SWITCH_MS} before moving
 * so that two people talking at once don't make it flicker.
 */
export function nextActiveSpeaker(
  current: ActiveSpeaker,
  speaking: readonly string[],
  me: string | null,
  now: number,
): ActiveSpeaker {
  const candidates = speaking.filter((id) => id !== me);
  if (candidates.length === 0) return current;
  if (current.id !== null && candidates.includes(current.id)) return current;
  if (current.id !== null && now - current.since < SPEAKER_SWITCH_MS) return current;
  return { id: candidates[0]!, since: now };
}

/**
 * The room's content next to the call: the watch party panel, this tab's own share (or the
 * share it is starting), someone else's share, or this participant's share from the
 * extension. `null` when there is nothing to show besides the people.
 */
export type StageContent = "netflix" | "presenting" | "viewing" | "extension" | null;

export interface StageContentState {
  mode: "screen" | "netflix";
  screen: {
    status: "idle" | "live";
    presenterId: string | null;
    presenterClient: "web" | "extension" | null;
  } | null;
  me: string | null;
  /** This tab is presenting or starting to present. */
  presentingHere: boolean;
}

/** Mirrors what ScreenStage shows, so the stage knows when it has content. */
export function stageContentOf(state: StageContentState): StageContent {
  if (state.mode === "netflix") return "netflix";
  const live = state.screen?.status === "live";
  const mine = live && state.screen?.presenterId === state.me;
  if (state.presentingHere && (!live || mine)) return "presenting";
  if (mine && state.screen?.presenterClient === "extension") return "extension";
  if (live && !mine) return "viewing";
  return null;
}
