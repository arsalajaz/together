import { describe, expect, it } from "vitest";
import { AutoQuality, needsUpscale } from "@/lib/video-enhancement/quality";

function feed(quality: AutoQuality, count: number, cost = 3, fps = 30, missed = false) {
  for (let i = 0; i < count; i++) quality.observe(cost, 1000 / fps, missed);
}

describe("automatic viewer enhancement", () => {
  it("only runs WebSR when the fitted picture would be enlarged and the output fits", () => {
    expect(needsUpscale(1280, 720, 1920, 1080, 8192)).toBe(true);
    expect(needsUpscale(1280, 720, 1920, 720, 8192)).toBe(false);
    expect(needsUpscale(1920, 1080, 3840, 2160, 2048)).toBe(false);
    expect(needsUpscale(2560, 1440, 3840, 2160, 8192)).toBe(false);
  });

  it("measures the cropped camera picture when Fill the screen is on", () => {
    expect(needsUpscale(1280, 720, 960, 1080, 8192, "cover")).toBe(true);
    expect(needsUpscale(1280, 720, 960, 1080, 8192, "contain")).toBe(false);
    expect(needsUpscale(1280, 720, 640, 360, 8192, "cover")).toBe(false);
  });

  it("starts with filters and raises quality one step at a time on fast hardware", () => {
    const quality = new AutoQuality(true);
    expect(quality.level).toBe("filters");
    for (const next of ["s", "m", "l", "l"]) {
      feed(quality, 26);
      expect(quality.level).toBe(next);
    }
    feed(quality, 6, 40);
    expect(quality.level).toBe("m");
    feed(quality, 100);
    expect(quality.level).toBe("m");
  });

  it("respects the incoming frame rate and ignores isolated stalls during warmup", () => {
    const quality = new AutoQuality(true);
    feed(quality, 2, 110);
    feed(quality, 24, 11);
    expect(quality.level).toBe("s");
    feed(quality, 26, 11, 60);
    expect(quality.level).toBe("s");
    feed(quality, 12, 15, 60);
    expect(quality.level).toBe("filters");
  });

  it("drops to filters and then native if the renderer keeps missing frames", () => {
    const quality = new AutoQuality(true);
    feed(quality, 26);
    feed(quality, 6, 8, 60, true);
    expect(quality.level).toBe("filters");
    feed(quality, 6, 80);
    expect(quality.level).toBe("native");
  });

  it("stays on filters for an unavailable model or an already full-size stream", () => {
    const quality = new AutoQuality(true);
    feed(quality, 26);
    quality.filtersOnly();
    for (const q of [quality, new AutoQuality(false)]) {
      feed(q, 100);
      expect(q.level).toBe("filters");
    }
  });
});
