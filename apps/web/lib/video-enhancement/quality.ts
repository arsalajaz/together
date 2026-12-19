const levels = ["native", "filters", "s", "m", "l"] as const;
export type Level = (typeof levels)[number];
export type Model = Exclude<Level, "native" | "filters">;
export type Profile = "share" | "camera" | "secondary-camera";
export type VideoFit = "contain" | "cover";

/** A cropped camera fills both axes. A contained picture fits the smaller scale. */
export function needsUpscale(
  width: number,
  height: number,
  displayWidth: number,
  displayHeight: number,
  maxTextureSize: number,
  fit: VideoFit = "contain",
): boolean {
  const scale = fit === "cover" ? Math.max : Math.min;
  return (
    width * height <= 1920 * 1080 &&
    2 * Math.max(width, height) <= maxTextureSize &&
    scale(displayWidth / width, displayHeight / height) >= 1.1
  );
}

/**
 * Measure the actual device on the incoming stream. Start with the single shader pass and
 * try one larger network at a time. Keep a failed tier out of rotation until the source or
 * display requirements change, so a marginal device doesn't oscillate between networks.
 */
export class AutoQuality {
  private index = 1;
  private ceiling: number;
  private frames = 0;
  private late = 0;
  private load = 0;

  constructor(readonly upscale: boolean) {
    this.ceiling = upscale ? levels.length - 1 : 1;
  }

  get level(): Level {
    return levels[this.index]!;
  }

  private select(index: number) {
    this.index = index;
    this.frames = this.late = this.load = 0;
  }

  /** An unavailable model shouldn't take away working GPU filters. */
  filtersOnly() {
    this.ceiling = 1;
    this.select(1);
  }

  observe(renderMs: number, frameMs: number, missed: boolean) {
    if (this.index === 0) return;
    // Ignore the first two frames after a switch (pipeline compilation and allocation).
    if (++this.frames <= 2) return;
    const budget = Math.max(1000 / 60, Math.min(1000 / 24, frameMs));
    this.load += renderMs / budget;
    if (missed || renderMs >= budget) this.late++;

    const samples = this.frames - 2;
    if (this.late >= 4 || (samples >= 12 && this.load > samples * 0.8)) {
      this.ceiling = this.index - 1;
      this.select(this.ceiling);
    } else if (samples >= 24) {
      const headroom = this.late <= 1 && this.load < samples * 0.45;
      if (headroom && this.index < this.ceiling) this.select(this.index + 1);
      else {
        this.frames = 2;
        this.late = this.load = 0;
      }
    }
  }
}
