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

/** How long a network that fell behind stays out of rotation at that picture size. */
const RETRY_MS = 60_000;

/**
 * Measure the actual device on the incoming stream. Start with the single shader pass and
 * try one larger network at a time. A network's cost grows with the picture it upscales, so
 * remember, per network, the largest picture it kept up with and the smallest it fell behind
 * on. A call changes resolution often; the next size starts from what is known to work there
 * and never retries what is known to fail, until a minute has passed.
 */
export class AutoQuality {
  private index = 1;
  private ceiling: number;
  private frames = 0;
  private late = 0;
  private load = 0;
  private pixels = 0;
  private elapsed = 0;
  private unavailable = false;
  private readonly kept = new Map<number, number>();
  private readonly fell = new Map<number, { pixels: number; at: number }>();

  constructor(public upscale: boolean) {
    this.ceiling = upscale ? levels.length - 1 : 1;
  }

  get level(): Level {
    return levels[this.index]!;
  }

  private select(index: number) {
    this.index = index;
    this.frames = this.late = this.load = 0;
  }

  private fails(index: number, pixels: number) {
    const fell = this.fell.get(index);
    return !!fell && fell.pixels <= pixels && this.elapsed - fell.at < RETRY_MS;
  }

  /** A new picture size or display size. Native stays native; the renderer has stopped. */
  resize(pixels: number, upscale: boolean) {
    this.pixels = pixels;
    this.upscale = upscale;
    if (this.index === 0) return;
    let ceiling = upscale && !this.unavailable ? levels.length - 1 : 1;
    while (ceiling > 1 && this.fails(ceiling, pixels)) ceiling--;
    let start = 1;
    for (let i = ceiling; i > 1; i--) {
      if ((this.kept.get(i) ?? 0) >= pixels) {
        start = i;
        break;
      }
    }
    this.ceiling = ceiling;
    this.select(start);
  }

  /** An unavailable model shouldn't take away working GPU filters. */
  filtersOnly() {
    this.unavailable = true;
    this.ceiling = 1;
    this.select(1);
  }

  observe(renderMs: number, frameMs: number, missed: boolean) {
    if (this.index === 0) return;
    this.elapsed += Math.min(frameMs, 1000);
    // Ignore the first two frames after a switch (pipeline compilation and allocation).
    if (++this.frames <= 2) return;
    const budget = Math.max(1000 / 60, Math.min(1000 / 24, frameMs));
    this.load += renderMs / budget;
    if (missed || renderMs >= budget) this.late++;

    const samples = this.frames - 2;
    if (this.late >= 4 || (samples >= 12 && this.load > samples * 0.8)) {
      const fell = this.fell.get(this.index);
      if (!fell || this.elapsed - fell.at >= RETRY_MS || this.pixels < fell.pixels) {
        this.fell.set(this.index, { pixels: this.pixels, at: this.elapsed });
      }
      if ((this.kept.get(this.index) ?? 0) >= this.pixels) this.kept.delete(this.index);
      this.ceiling = this.index - 1;
      this.select(this.ceiling);
    } else if (samples >= 24) {
      const headroom = this.late <= 1 && this.load < samples * 0.45;
      if (this.index > 1 && this.late <= 1) {
        this.kept.set(this.index, Math.max(this.kept.get(this.index) ?? 0, this.pixels));
      }
      if (headroom && this.index < this.ceiling) this.select(this.index + 1);
      else {
        this.frames = 2;
        this.late = this.load = 0;
        // Retry a network that fell behind here once its minute is up.
        if (headroom && this.index === this.ceiling && this.upscale && !this.unavailable) {
          const next = this.index + 1;
          if (next < levels.length && !this.fails(next, this.pixels)) this.ceiling = next;
        }
      }
    }
  }
}
