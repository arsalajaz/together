import { AppError, DEFAULT_QUALITY_SETTINGS } from "@vibe/shared";
import { describe, expect, it } from "vitest";
import { liveKitConnectSources, readRuntimeConfig } from "@/lib/config";
import { errorMessage } from "@/lib/errors";
import {
  avatarHue,
  formatBitrate,
  formatDrift,
  formatTimecode,
  initials,
  joinNames,
  parseRoomInput,
  peopleCount,
  roomTitle,
} from "@/lib/format";
import { QUALITY_CHOICES, matchQualityChoice } from "@/lib/quality-choices";
import { createSilentWav } from "@/lib/wav";

const ROOM_ID = "AbCdEfGhIjKlMnOpQrSt_-";

describe("readRuntimeConfig", () => {
  it("reaches the socket through the web origin in production unless told otherwise", () => {
    const production = { NODE_ENV: "production", PUBLIC_WEB_URL: "https://watch.example.com/" };
    expect(readRuntimeConfig(production).socketUrl).toBe("https://watch.example.com");
    expect(readRuntimeConfig({ ...production, PUBLIC_SOCKET_URL: "" }).socketUrl).toBe(
      "https://watch.example.com",
    );
    expect(
      readRuntimeConfig({ ...production, PUBLIC_SOCKET_URL: "https://api.example.com" }).socketUrl,
    ).toBe("https://api.example.com");
  });

  it("uses the separate development server by default", () => {
    expect(readRuntimeConfig({ NODE_ENV: "development" }).socketUrl).toBe("http://localhost:4000");
  });
});

describe("liveKitConnectSources", () => {
  it("allows a LiveKit Cloud project's regional hosts", () => {
    expect(liveKitConnectSources("wss://my-project-abc123.livekit.cloud")).toEqual([
      "wss://*.livekit.cloud",
      "https://*.livekit.cloud",
    ]);
  });

  it("allows exactly a self-hosted server, and nothing without one", () => {
    expect(liveKitConnectSources("wss://sfu.example.com:7881/")).toEqual([
      "wss://sfu.example.com:7881",
      "https://sfu.example.com:7881",
    ]);
    expect(liveKitConnectSources("ws://localhost:7880")).toEqual([
      "ws://localhost:7880",
      "http://localhost:7880",
    ]);
    expect(liveKitConnectSources(undefined)).toEqual([]);
    expect(liveKitConnectSources("")).toEqual([]);
    expect(liveKitConnectSources("not a url")).toEqual([]);
    expect(liveKitConnectSources("https://example.com")).toEqual([]);
    // A look-alike domain is not LiveKit Cloud.
    expect(liveKitConnectSources("wss://evil-livekit.cloud.example.com")).toEqual([
      "wss://evil-livekit.cloud.example.com",
      "https://evil-livekit.cloud.example.com",
    ]);
  });
});

describe("parseRoomInput", () => {
  it("accepts bare room ids and invitation links", () => {
    expect(parseRoomInput(ROOM_ID)).toBe(ROOM_ID);
    expect(parseRoomInput(`  https://vibe.example.com/room/${ROOM_ID}  `)).toBe(ROOM_ID);
    expect(parseRoomInput(`http://localhost:3000/room/${ROOM_ID}?ref=x#top`)).toBe(ROOM_ID);
  });

  it("rejects anything that is not a 22-character room id", () => {
    expect(parseRoomInput("")).toBeNull();
    expect(parseRoomInput("short")).toBeNull();
    expect(parseRoomInput(`${ROOM_ID}x`)).toBeNull();
    expect(parseRoomInput("https://vibe.example.com/room/not a room id!!")).toBeNull();
  });
});

describe("formatting", () => {
  it("formats timecodes with optional hours", () => {
    expect(formatTimecode(0)).toBe("0:00");
    expect(formatTimecode(65.9)).toBe("1:05");
    expect(formatTimecode(3_725)).toBe("1:02:05");
    expect(formatTimecode(-5)).toBe("0:00");
  });

  it("formats drift with a sign", () => {
    expect(formatDrift(null)).toBe("—");
    expect(formatDrift(120.4)).toBe("+120 ms");
    expect(formatDrift(-80)).toBe("−80 ms");
    expect(formatDrift(0)).toBe("±0 ms");
  });

  it("formats bitrates in kbps or Mbps", () => {
    expect(formatBitrate(undefined)).toBe("—");
    expect(formatBitrate(640.4)).toBe("640 kbps");
    expect(formatBitrate(8_000)).toBe("8.0 Mbps");
  });

  it("derives avatar initials", () => {
    expect(initials("Ada Lovelace")).toBe("AL");
    expect(initials("  grace  brewster  hopper ")).toBe("GH");
    expect(initials("x")).toBe("X");
    expect(initials("Sarah")).toBe("S");
    expect(initials("   ")).toBe("?");
  });
});

describe("createSilentWav", () => {
  it("produces a valid 8-bit mono PCM WAV of the requested length", async () => {
    const blob = createSilentWav(2, 8_000);
    expect(blob.type).toBe("audio/wav");
    const bytes = new Uint8Array(await blob.arrayBuffer());
    const view = new DataView(bytes.buffer);
    const text = (offset: number) => String.fromCharCode(...bytes.slice(offset, offset + 4));
    expect(text(0)).toBe("RIFF");
    expect(text(8)).toBe("WAVE");
    expect(text(36)).toBe("data");
    expect(view.getUint16(22, true)).toBe(1); // mono
    expect(view.getUint32(24, true)).toBe(8_000); // sample rate
    expect(view.getUint32(40, true)).toBe(16_000); // 2 s of samples
    expect(bytes.length).toBe(44 + 16_000);
    expect(bytes.slice(44).every((b) => b === 128)).toBe(true); // silence
  });
});

describe("errorMessage", () => {
  it("explains capture failures and passes server errors through", () => {
    expect(errorMessage(new DOMException("x", "NotAllowedError"))).toMatch(/didn’t allow/);
    expect(errorMessage(new AppError("ROOM_FULL", "This room is full."))).toBe(
      "This room is full.",
    );
    expect(errorMessage("weird")).toBe("Something went wrong. Try again in a moment.");
  });
});

describe("avatars and counts", () => {
  it("gives a name the same hue every time, ignoring case and spacing", () => {
    expect(avatarHue("Sam")).toBe(avatarHue(" sam "));
    const hues = new Set(["Alice", "Bob", "Carol", "Dan", "Erin", "Frank"].map(avatarHue));
    expect(hues.size).toBeGreaterThan(2);
  });

  it("says person or people", () => {
    expect(peopleCount(1)).toBe("1 person");
    expect(peopleCount(3)).toBe("3 people");
  });
});

describe("names in sentences", () => {
  it("joins names with commas and “and”, then counts the rest", () => {
    expect(joinNames([])).toBe("");
    expect(joinNames(["Sarah"])).toBe("Sarah");
    expect(joinNames(["Sarah", "Sam"])).toBe("Sarah and Sam");
    expect(joinNames(["Sarah", "Sam", "Jo"])).toBe("Sarah, Sam and 1 other");
    expect(joinNames(["Sarah", "Sam", "Jo", "Kim"])).toBe("Sarah, Sam and 2 others");
    expect(joinNames(["Sarah", "Sam", "Jo"], 3)).toBe("Sarah, Sam and Jo");
  });

  it("names the room after the host, and the two of you when there are two", () => {
    expect(roomTitle(undefined, [])).toBe("Watch room");
    expect(roomTitle("Arsal", [])).toBe("Arsal’s room");
    expect(roomTitle("Arsal", ["Sarah"])).toBe("Arsal & Sarah’s room");
    expect(roomTitle("Arsal", ["Sarah", "Sam"])).toBe("Arsal’s room");
  });
});

describe("quality choices", () => {
  it("recognises each simple choice and treats anything else as custom", () => {
    for (const choice of QUALITY_CHOICES)
      expect(matchQualityChoice(choice.settings)).toBe(choice.id);
    expect(matchQualityChoice(DEFAULT_QUALITY_SETTINGS)).toBe("sharp");
    expect(matchQualityChoice({ ...DEFAULT_QUALITY_SETTINGS, codec: "vp9" })).toBeNull();
    expect(matchQualityChoice({ ...DEFAULT_QUALITY_SETTINGS, presetId: "2160p60" })).toBeNull();
  });
});
