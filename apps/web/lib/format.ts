export function formatTimecode(totalSeconds: number): string {
  const s = Math.max(0, Math.floor(totalSeconds));
  const hours = Math.floor(s / 3600);
  const minutes = Math.floor((s % 3600) / 60);
  const seconds = s % 60;
  const mm = String(minutes).padStart(hours > 0 ? 2 : 1, "0");
  const ss = String(seconds).padStart(2, "0");
  return hours > 0 ? `${hours}:${mm}:${ss}` : `${mm}:${ss}`;
}

export function formatDrift(ms: number | null): string {
  if (ms === null) return "—";
  const sign = ms > 0 ? "+" : ms < 0 ? "−" : "±";
  return `${sign}${Math.abs(Math.round(ms))} ms`;
}

export function formatBitrate(kbps: number | null | undefined): string {
  if (kbps == null) return "—";
  return kbps >= 1000 ? `${(kbps / 1000).toFixed(1)} Mbps` : `${Math.round(kbps)} kbps`;
}

/** "AL" for "Ada Lovelace", "S" for "Sarah": one letter per name, first and last at most. */
export function initials(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean);
  const letters =
    parts.length > 1
      ? `${[...parts[0]!][0]}${[...parts[parts.length - 1]!][0]}`
      : ([...(parts[0] ?? "?")][0] ?? "?");
  return letters.toUpperCase();
}

/** Extracts a room id from a pasted invitation link or a bare id. */
export function parseRoomInput(input: string): string | null {
  const trimmed = input.trim();
  // Either the whole input is an id, or the id follows "/room/" in a link.
  const match = /^(?:.*\/room\/)?([A-Za-z0-9_-]{22})(?:[/?#].*)?$/.exec(trimmed);
  return match ? match[1]! : null;
}

/** Soft, distinct hues for avatars (oklch degrees): blue, pink, green, purple, amber, teal... */
const AVATAR_HUES = [250, 350, 150, 300, 70, 200, 25, 275] as const;

/** A stable avatar hue for a name, so each person keeps their colour everywhere. */
export function avatarHue(name: string): number {
  let hash = 0;
  for (const char of name.trim().toLowerCase()) hash = (hash * 31 + char.codePointAt(0)!) >>> 0;
  return AVATAR_HUES[hash % AVATAR_HUES.length]!;
}

/** "1 person", "3 people". */
export function peopleCount(count: number): string {
  return `${count} ${count === 1 ? "person" : "people"}`;
}

/** "Sarah", "Sarah and Sam", "Sarah, Sam and 2 others" (at most `max` names). */
export function joinNames(names: string[], max = 2): string {
  if (names.length <= 1) return names[0] ?? "";
  if (names.length <= max) return `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
  const rest = names.length - max;
  return `${names.slice(0, max).join(", ")} and ${rest} ${rest === 1 ? "other" : "others"}`;
}

/** The room's name, from who is in it: "Arsal’s room", "Arsal & Sarah’s room". */
export function roomTitle(ownerName: string | undefined, otherNames: string[]): string {
  if (!ownerName) return "Watch room";
  return otherNames.length === 1 ? `${ownerName} & ${otherNames[0]}’s room` : `${ownerName}’s room`;
}
