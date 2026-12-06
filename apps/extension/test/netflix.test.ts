import { describe, expect, it } from "vitest";
import { isNetflixUrl, mediaIdFromUrl, safeWatchUrl } from "@/lib/netflix";
import { parsePageRequest, parsePageResponse } from "@/lib/netflix-page";

describe("Netflix URLs", () => {
  it("extracts media ids from watch URLs only", () => {
    expect(mediaIdFromUrl("https://www.netflix.com/watch/81234567")).toBe("netflix:81234567");
    expect(mediaIdFromUrl("https://www.netflix.com/watch/81234567?trackId=1&t=30")).toBe(
      "netflix:81234567",
    );
    expect(mediaIdFromUrl("https://www.netflix.com/browse")).toBeNull();
    expect(mediaIdFromUrl("https://www.netflix.com/title/81234567")).toBeNull();
    expect(mediaIdFromUrl("https://evil.example.com/watch/81234567")).toBeNull();
    expect(mediaIdFromUrl("not a url")).toBeNull();
  });

  it("only allows navigation to Netflix watch URLs", () => {
    expect(safeWatchUrl("https://www.netflix.com/watch/1")).toBe("https://www.netflix.com/watch/1");
    expect(safeWatchUrl("javascript:alert(1)")).toBeNull();
    expect(safeWatchUrl("https://www.netflix.com.evil.com/watch/1")).toBeNull();
    expect(safeWatchUrl(null)).toBeNull();
  });

  it("recognizes the Netflix origin", () => {
    expect(isNetflixUrl("https://www.netflix.com/browse")).toBe(true);
    expect(isNetflixUrl("http://www.netflix.com/browse")).toBe(false);
    expect(isNetflixUrl(undefined)).toBe(false);
  });
});

describe("page-world protocol", () => {
  it("validates requests", () => {
    expect(parsePageRequest(JSON.stringify({ id: "1", action: "seek", timeMs: 1000 }))).toEqual({
      id: "1",
      action: "seek",
      timeMs: 1000,
    });
    expect(parsePageRequest(JSON.stringify({ id: "1", action: "probe" }))).toMatchObject({
      action: "probe",
    });
    expect(parsePageRequest(JSON.stringify({ id: "1", action: "seek", timeMs: -5 }))).toBeNull();
    expect(parsePageRequest(JSON.stringify({ id: "1", action: "eval" }))).toBeNull();
    expect(parsePageRequest({ id: "1", action: "probe" })).toBeNull();
    expect(parsePageRequest("{")).toBeNull();
  });

  it("validates responses", () => {
    expect(parsePageResponse(JSON.stringify({ id: "1", ok: false, error: "x" }))).toEqual({
      id: "1",
      ok: false,
      error: "x",
    });
    expect(parsePageResponse(JSON.stringify({ id: 1, ok: true }))).toBeNull();
  });
});
