import { SnapError } from "@vibe/webrtc";

/**
 * The versions of a photo someone took: as it came from the other person's camera, and with
 * either look applied on their own computer (lib/photo/look.ts).
 */
export type PhotoLook = "original" | "enhanced" | "smooth";

export const PHOTO_LOOK_NAMES: Record<PhotoLook, string> = {
  original: "Original",
  enhanced: "Enhanced",
  smooth: "Smooth skin",
};

/** Characters that file systems refuse in names, and control characters. */
const UNSAFE = /[\\/:*?"<>|\u0000-\u001f\u007f]+/g;

function pad(value: number): string {
  return String(value).padStart(2, "0");
}

/**
 * "Photo of Bob 2026-12-19 at 14.05.09.jpg", in local time, as screenshots are named. A version
 * other than the one shown first gets its name added: "… (original).jpg".
 */
export function photoFileName(name: string, takenAt: number, version?: string): string {
  const safe = name.replace(UNSAFE, " ").replace(/\s+/g, " ").trim().slice(0, 40) || "someone";
  const date = new Date(takenAt);
  const day = `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
  const time = `${pad(date.getHours())}.${pad(date.getMinutes())}.${pad(date.getSeconds())}`;
  return `Photo of ${safe} ${day} at ${time}${version ? ` (${version})` : ""}.jpg`;
}

/** Why there is no photo of `name`, for the person who tried to take it. */
export function photoErrorMessage(error: unknown, name: string): string {
  switch (error instanceof SnapError ? error.reason : "failed") {
    case "not-allowed":
      return `${name} turned off photos of themselves.`;
    case "camera-off":
      return `${name}’s camera is off.`;
    case "unavailable":
      return `Can’t take a photo of ${name} right now. You need a direct connection to them.`;
    default:
      return `Couldn’t take a photo of ${name}. Try again.`;
  }
}
