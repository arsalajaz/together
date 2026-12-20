import { describe, expect, it } from "vitest";
import { mergeBurst } from "@/lib/photo/burst";

const W = 160;
const H = 120;

/** A seeded random generator (mulberry32), so the noise is the same on every run. */
function random(seed: number) {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function gaussian(next: () => number) {
  return Math.sqrt(-2 * Math.log(1 - next())) * Math.cos(2 * Math.PI * next());
}

/** RGB values for every pixel of a scene, 0 to 255. */
type Scene = Float32Array;

/**
 * A scene with detail at several scales and no repeating pattern: random values on coarse and
 * fine grids, smoothly interpolated. `margin` extra pixels on each side allow moved views of it.
 */
function texture(seed: number, margin = 0): { scene: Scene; width: number; height: number } {
  const width = W + 2 * margin;
  const height = H + 2 * margin;
  const next = random(seed);
  const scene = new Float32Array(width * height * 3);
  for (const [cell, amount] of [
    [24, 70],
    [8, 35],
    [3, 30],
  ] as const) {
    const cols = Math.ceil(width / cell) + 2;
    const grid = Array.from(
      { length: cols * (Math.ceil(height / cell) + 2) * 3 },
      () => next() - 0.5,
    );
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        const gx = x / cell;
        const gy = y / cell;
        const x0 = Math.floor(gx);
        const y0 = Math.floor(gy);
        const fx = gx - x0;
        const fy = gy - y0;
        for (let c = 0; c < 3; c++) {
          const at = (i: number, j: number) => grid[((j * cols + i) * 3 + c) % grid.length]!;
          const v =
            (at(x0, y0) * (1 - fx) + at(x0 + 1, y0) * fx) * (1 - fy) +
            (at(x0, y0 + 1) * (1 - fx) + at(x0 + 1, y0 + 1) * fx) * fy;
          const i = (y * width + x) * 3 + c;
          scene[i] = scene[i]! + amount * v;
        }
      }
    }
  }
  for (let i = 0; i < scene.length; i++) scene[i] = scene[i]! + 128;
  return { scene, width, height };
}

/** A W x H view of a scene, from (left, top), with camera noise of this strength. */
function frame(
  { scene, width }: { scene: Scene; width: number },
  noise: number,
  seed: number,
  left = 0,
  top = 0,
  paint?: (x: number, y: number) => [number, number, number] | null,
): Uint8ClampedArray {
  const next = random(seed);
  const out = new Uint8ClampedArray(W * H * 4);
  for (let y = 0; y < H; y++) {
    for (let x = 0; x < W; x++) {
      const painted = paint?.(x, y);
      const o = (y * W + x) * 4;
      for (let c = 0; c < 3; c++) {
        const clean = painted ? painted[c]! : scene[((y + top) * width + x + left) * 3 + c]!;
        out[o + c] = clean + noise * gaussian(next);
      }
      out[o + 3] = 255;
    }
  }
  return out;
}

/** Mean squared error over the pixels `inside` accepts. */
function mse(
  a: Uint8ClampedArray,
  b: Uint8ClampedArray,
  inside: (x: number, y: number) => boolean = () => true,
) {
  let sum = 0;
  let count = 0;
  for (let y = 0; y < H; y++) {
    for (let x = 0; x < W; x++) {
      if (!inside(x, y)) continue;
      const i = (y * W + x) * 4;
      for (let c = 0; c < 3; c++) sum += (a[i + c]! - b[i + c]!) ** 2;
      count += 3;
    }
  }
  return sum / count;
}

describe("burst merge", () => {
  it("averages still frames: much less noise than one frame", () => {
    const scene = texture(1);
    const clean = frame(scene, 0, 0);
    const frames = Array.from({ length: 6 }, (_, k) => frame(scene, 8, 100 + k));
    const merged = mergeBurst(frames, W, H);
    const single = mse(frames[merged.reference]!, clean);
    expect(single).toBeGreaterThan(50);
    // Six frames would cut the noise power six times; most pixels merge every frame.
    expect(mse(merged.pixels, clean)).toBeLessThan(single / 4);
    expect(merged.frames).toBeGreaterThan(5);
  });

  it("leaves out what moved, so nothing ghosts", () => {
    const scene = texture(2);
    // A red square crossing the picture, 8 px per frame.
    const squareAt = (k: number) => (x: number, y: number) =>
      x >= 20 + 8 * k && x < 44 + 8 * k && y >= 40 && y < 64
        ? ([230, 30, 40] as [number, number, number])
        : null;
    const frames = Array.from({ length: 6 }, (_, k) => frame(scene, 6, 200 + k, 0, 0, squareAt(k)));
    const reference = 3;
    const clean = frame(scene, 0, 0, 0, 0, squareAt(reference));
    const merged = mergeBurst(frames, W, H, { reference });
    // Everywhere the square ever was: the reference's picture, not a blend of red and background.
    const crossed = (x: number, y: number) => x >= 18 && x < 86 && y >= 38 && y < 66;
    const single = mse(frames[reference]!, clean, crossed);
    expect(mse(merged.pixels, clean, crossed)).toBeLessThan(single * 1.2);
    const mean = new Uint8ClampedArray(W * H * 4).map(
      (_, i) => frames.reduce((sum, f) => sum + f[i]!, 0) / 6,
    );
    expect(mse(mean, clean, crossed)).toBeGreaterThan(single * 20);
  });

  it("lines up frames of a moving camera before merging them", () => {
    const margin = 12;
    const scene = texture(3, margin);
    // Panning 2 px right and 1 px down per frame.
    const frames = Array.from({ length: 6 }, (_, k) =>
      frame(scene, 8, 300 + k, margin + 2 * k - 6, margin + k - 3),
    );
    const reference = 3;
    const clean = frame(scene, 0, 0, margin, margin);
    const interior = (x: number, y: number) => x >= 16 && x < W - 16 && y >= 16 && y < H - 16;
    const single = mse(frames[reference]!, clean, interior);
    const aligned = mergeBurst(frames, W, H, { reference });
    const unaligned = mergeBurst(frames, W, H, { reference, align: false });
    const error = mse(aligned.pixels, clean, interior);
    expect(error).toBeLessThan(single / 4);
    // Unaligned, the moved frames are left out or blur the picture.
    expect(error).toBeLessThan(mse(unaligned.pixels, clean, interior) / 2.5);
  });

  it("merges into the sharpest frame, favouring the middle of the burst", () => {
    const scene = texture(4);
    const sharp = Array.from({ length: 5 }, (_, k) => frame(scene, 3, 400 + k));
    // Motion blur: a horizontal 5 px average.
    const blurred = sharp.map((f) =>
      f.map((v, i) => {
        if (i % 4 === 3) return v;
        const x = (i >> 2) % W;
        let sum = 0;
        for (let d = -2; d <= 2; d++) sum += f[i + 4 * Math.min(W - 1 - x, Math.max(-x, d))]!;
        return sum / 5;
      }),
    );
    expect(
      mergeBurst([sharp[0]!, blurred[1]!, blurred[2]!, blurred[3]!, blurred[4]!], W, H).reference,
    ).toBe(0);
    expect(mergeBurst(sharp, W, H).reference).toBe(2);
  });

  it("drops repeated frames, and gives a single frame back as it is", () => {
    const one = frame(texture(5), 5, 500);
    const repeated = mergeBurst(
      [one, new Uint8ClampedArray(one), new Uint8ClampedArray(one)],
      W,
      H,
    );
    expect(repeated.frames).toBe(1);
    expect(repeated.pixels).toEqual(one);
    const single = mergeBurst([one], W, H);
    expect(single.pixels).toEqual(one);
    expect(single.pixels).not.toBe(one);
    expect(() => mergeBurst([one, new Uint8ClampedArray(16)], W, H)).toThrow(/size/);
    expect(() => mergeBurst([], W, H)).toThrow();
  });
});
