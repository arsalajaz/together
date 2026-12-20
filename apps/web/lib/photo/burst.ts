/**
 * Merges a burst of camera frames into one cleaner photo, as phone cameras do in low light.
 *
 * Averaging N frames cuts the sensor's noise by the square root of N, as long as they line up.
 * Webcams stand still but people don't, so each frame is first lined up with the reference frame
 * in 16 px tiles, and wherever it still doesn't match, as it is or moved, it is left out: nothing
 * ghosts, and those parts keep the reference frame's own noise.
 *
 * 1. Reference: the sharpest frame (least motion blur), favouring the middle of the burst,
 *    which is closest in time to the others.
 * 2. Alignment: coarse to fine block matching of each frame against the reference, tile by tile.
 *    A frame that is the reference again (cameras repeat frames) is dropped.
 * 3. Noise level: for each other frame, the median over the picture of the 3x3 mean squared
 *    colour difference from the reference, where tiles moved after moving them back. Most of
 *    the picture lines up, so the median is what noise alone gives, even when a face fills the
 *    picture or the camera is held in the hand. The smallest median among the frames is used.
 * 4. Each pixel takes the frame as it is or moved back, whichever matches the reference better
 *    around it: still parts keep their exact match, and only what moved uses the motion.
 * 5. Weights: a frame counts fully where its 3x3 difference stays within 2.5 times the noise
 *    level, and fades out quickly above it, so what alignment can't fix (an eye blinking, a
 *    mouth moving) is left out. The weights are eroded, then blurred, by a pixel, so where a
 *    frame is left out its edges fade instead of ending in hard patches.
 *
 * Plain TypeScript on RGBA bytes, so it runs in a worker: about half a second for six 720p frames.
 */

export interface MergeOptions {
  /** Which frame the others are merged into. Default: the sharpest, favouring the middle. */
  reference?: number;
  /** Line the frames up with the reference first, so moving parts merge too. Default: true. */
  align?: boolean;
}

export interface MergedBurst {
  /** RGBA, the same size as the frames. */
  pixels: Uint8ClampedArray<ArrayBuffer>;
  /** The frame the others were merged into. */
  reference: number;
  /** Frames averaged per pixel, on average: 1 when nothing could be merged. */
  frames: number;
  /** Noise level: the 3x3 mean squared difference two still frames have. */
  level: number;
}

/** Differences up to this many times the noise level count as noise. */
const THRESHOLD = 2.5;
/** How fast a frame fades out above the threshold. */
const FALLOFF = 1.5;
/** Sharpness a frame further from the middle gives up, per frame of distance. */
const MIDDLE_BIAS = 0.03;
/** Below this, differences are rounding (and identical frames merge fully). */
const MIN_LEVEL = 2;
/** A frame this close to the reference is the same frame again. */
const SAME_FRAME = 0.5;
/** Radius of the window over which a pixel chooses its frame as it is or moved. */
const CHOICE_RADIUS = 3;

const TILE = 16;
const LEVELS = 3;
/** Search at the coarsest level, in its pixels (x4 at full size), then +-1 at each finer one. */
const COARSE_SEARCH = 4;
/**
 * A move must beat staying put by this many standard deviations of a still window's matching
 * cost, or noise would pick moves at random in flat and finely textured areas: more for the
 * coarse search, where the best of 80 random costs is often 2.5 deviations below their mean.
 */
const COARSE_MARGIN = 3.5;
const FINE_MARGIN = 2.5;

/** Energy of the Laplacian of the half-size luma: motion blur lowers it. */
function sharpness(frame: Uint8ClampedArray, width: number, height: number): number {
  const w = width >> 1;
  const h = height >> 1;
  const luma = new Float32Array(w * h);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const i = (y * 2 * width + x * 2) * 4;
      const j = i + width * 4;
      luma[y * w + x] =
        77 * (frame[i]! + frame[i + 4]! + frame[j]! + frame[j + 4]!) +
        150 * (frame[i + 1]! + frame[i + 5]! + frame[j + 1]! + frame[j + 5]!) +
        29 * (frame[i + 2]! + frame[i + 6]! + frame[j + 2]! + frame[j + 6]!);
    }
  }
  let sum = 0;
  for (let y = 1; y < h - 1; y++) {
    for (let x = 1; x < w - 1; x++) {
      const p = y * w + x;
      const lap = 4 * luma[p]! - luma[p - 1]! - luma[p + 1]! - luma[p - w]! - luma[p + w]!;
      sum += lap * lap;
    }
  }
  return sum / Math.max(1, (w - 2) * (h - 2));
}

function pickReference(frames: Uint8ClampedArray[], width: number, height: number): number {
  const middle = (frames.length - 1) / 2;
  let best = 0;
  let bestScore = -Infinity;
  frames.forEach((frame, k) => {
    const score = sharpness(frame, width, height) * (1 - MIDDLE_BIAS * Math.abs(k - middle));
    if (score > bestScore) {
      bestScore = score;
      best = k;
    }
  });
  return best;
}

function median(values: Float32Array): number {
  if (values.length === 0) return 0;
  values.sort();
  return values[values.length >> 1]!;
}

/** About this many samples give a median within a few percent. */
const SAMPLES = 8192;

/** Every how many pixels and rows to sample a picture of this size. */
function sampleStep(width: number, height: number) {
  return Math.max(1, Math.floor(Math.sqrt((width * height) / SAMPLES)));
}

/** Sums over the square of radius r around each pixel (edge pixels repeated), in place. */
function boxSum(values: Float32Array, width: number, height: number, r: number, tmp: Float32Array) {
  for (let y = 0; y < height; y++) {
    const row = y * width;
    const last = row + width - 1;
    let acc = values[row]! * (r + 1);
    for (let k = 1; k <= r; k++) acc += values[Math.min(last, row + k)]!;
    for (let x = 0; x < width; x++) {
      tmp[row + x] = acc;
      acc += values[Math.min(last, row + x + r + 1)]! - values[Math.max(row, row + x - r)]!;
    }
  }
  const acc = new Float64Array(width);
  for (let k = -r; k <= r; k++) {
    const row = Math.min(height - 1, Math.max(0, k)) * width;
    for (let x = 0; x < width; x++) acc[x] = acc[x]! + tmp[row + x]!;
  }
  for (let y = 0; y < height; y++) {
    const row = y * width;
    const add = Math.min(height - 1, y + r + 1) * width;
    const sub = Math.max(0, y - r) * width;
    for (let x = 0; x < width; x++) {
      values[row + x] = acc[x]!;
      acc[x] = acc[x]! + tmp[add + x]! - tmp[sub + x]!;
    }
  }
}

/** 3x3 mean of the per-pixel mean squared colour difference, into `out`. */
function difference(
  frame: Uint8ClampedArray,
  reference: Uint8ClampedArray,
  width: number,
  height: number,
  out: Float32Array,
  tmp: Float32Array,
) {
  for (let p = 0, i = 0; p < out.length; p++, i += 4) {
    const r = frame[i]! - reference[i]!;
    const g = frame[i + 1]! - reference[i + 1]!;
    const b = frame[i + 2]! - reference[i + 2]!;
    out[p] = (r * r + g * g + b * b) / 27;
  }
  boxSum(out, width, height, 1, tmp);
}

/**
 * Erodes, then blurs, by a pixel, in place. Eroding first means no pixel ends up with more
 * weight than it had: a frame left out somewhere stays out there, and its edges fade.
 */
function feather(weights: Float32Array, width: number, height: number, tmp: Float32Array) {
  for (let y = 0; y < height; y++) {
    const row = y * width;
    for (let x = 0; x < width; x++) {
      const p = row + x;
      tmp[p] = Math.min(
        weights[x > 0 ? p - 1 : p]!,
        weights[p]!,
        weights[x < width - 1 ? p + 1 : p]!,
      );
    }
  }
  for (let y = 0; y < height; y++) {
    const row = y * width;
    const up = y > 0 ? row - width : row;
    const down = y < height - 1 ? row + width : row;
    for (let x = 0; x < width; x++) {
      weights[row + x] = Math.min(tmp[up + x]!, tmp[row + x]!, tmp[down + x]!) / 9;
    }
  }
  boxSum(weights, width, height, 1, tmp);
}

interface Level {
  data: Float32Array;
  w: number;
  h: number;
}

/** Full-size luma, then 2x2 averages: `LEVELS` pictures, each half the size of the last. */
function pyramid(frame: Uint8ClampedArray, width: number, height: number): Level[] {
  const data = new Float32Array(width * height);
  for (let p = 0, i = 0; p < data.length; p++, i += 4) {
    data[p] = 0.299 * frame[i]! + 0.587 * frame[i + 1]! + 0.114 * frame[i + 2]!;
  }
  const out: Level[] = [{ data, w: width, h: height }];
  for (let l = 1; l < LEVELS; l++) {
    const prev = out[l - 1]!;
    const w = prev.w >> 1;
    const h = prev.h >> 1;
    const next = new Float32Array(w * h);
    for (let y = 0; y < h; y++) {
      for (let x = 0, i = y * 2 * prev.w; x < w; x++, i += 2) {
        next[y * w + x] =
          (prev.data[i]! +
            prev.data[i + 1]! +
            prev.data[i + prev.w]! +
            prev.data[i + prev.w + 1]!) /
          4;
      }
    }
    out.push({ data: next, w, h });
  }
  return out;
}

/** Spread of the luma difference between two frames where nothing moved (median based). */
function lumaNoise(a: Level, b: Level): number {
  const step = sampleStep(a.w, a.h);
  const samples = new Float32Array(Math.ceil(a.w / step) * Math.ceil(a.h / step));
  let count = 0;
  for (let y = 0; y < a.h; y += step) {
    for (let x = 0; x < a.w; x += step)
      samples[count++] = Math.abs(a.data[y * a.w + x]! - b.data[y * a.w + x]!);
  }
  return 1.4826 * median(samples.subarray(0, count));
}

/**
 * Sum of absolute differences between a window of `a` centred on (cx, cy) and the same window of
 * `b` moved by (dx, dy), edges repeated. Stops early once it reaches `limit`.
 */
function sad(
  a: Level,
  b: Level,
  cx: number,
  cy: number,
  half: number,
  dx: number,
  dy: number,
  limit: number,
) {
  const { w, h } = a;
  const A = a.data;
  const B = b.data;
  const x0 = cx - half;
  const y0 = cy - half;
  const x1 = cx + half;
  const y1 = cy + half;
  let sum = 0;
  if (
    x0 >= 0 &&
    y0 >= 0 &&
    x1 <= w &&
    y1 <= h &&
    x0 + dx >= 0 &&
    y0 + dy >= 0 &&
    x1 + dx <= w &&
    y1 + dy <= h
  ) {
    for (let y = y0; y < y1; y++) {
      let i = y * w + x0;
      let j = (y + dy) * w + x0 + dx;
      const end = i + 2 * half;
      while (i < end) sum += Math.abs(A[i++]! - B[j++]!);
      if (sum >= limit) return sum;
    }
    return sum;
  }
  for (let y = y0; y < y1; y++) {
    const ay = Math.min(h - 1, Math.max(0, y)) * w;
    const by = Math.min(h - 1, Math.max(0, y + dy)) * w;
    for (let x = x0; x < x1; x++) {
      sum += Math.abs(
        A[ay + Math.min(w - 1, Math.max(0, x))]! - B[by + Math.min(w - 1, Math.max(0, x + dx))]!,
      );
    }
    if (sum >= limit) return sum;
  }
  return sum;
}

/** Tiles of the full-size picture, and how far each one moved (in whole pixels). */
interface Motion {
  cols: number;
  rows: number;
  dx: Int16Array;
  dy: Int16Array;
}

/** Coarse to fine block matching of `frame` against `reference`, tile by tile. */
function estimateMotion(reference: Level[], frame: Level[], width: number, height: number): Motion {
  const cols = Math.ceil(width / TILE);
  const rows = Math.ceil(height / TILE);
  const dx = new Int16Array(cols * rows);
  const dy = new Int16Array(cols * rows);
  for (let l = LEVELS - 1; l >= 0; l--) {
    const a = reference[l]!;
    const b = frame[l]!;
    const scale = 1 << l;
    // Windows of at least 8x8 at the coarse levels, overlapping their neighbours.
    const half = Math.max(4, TILE / 2 / scale);
    const coarse = l === LEVELS - 1;
    const search = coarse ? COARSE_SEARCH : 1;
    // A sum of N absolute differences of still, noisy pixels varies by about 0.6 sigma sqrt(N).
    // Sigma is measured at each level: camera noise is spatially correlated, so halving the
    // picture doesn't halve it.
    const sigma = Math.max(0.25, lumaNoise(a, b));
    const margin = (coarse ? COARSE_MARGIN : FINE_MARGIN) * 0.6 * sigma * 2 * half;
    for (let t = 0; t < cols * rows; t++) {
      const cx = Math.round(((t % cols) * TILE + TILE / 2) / scale);
      const cy = Math.round((Math.floor(t / cols) * TILE + TILE / 2) / scale);
      // The coarser level's estimate, doubled; zero at the coarsest.
      const px = coarse ? 0 : dx[t]! * 2;
      const py = coarse ? 0 : dy[t]! * 2;
      const stay = sad(a, b, cx, cy, half, px, py, Infinity);
      let best = stay;
      let bestX = px;
      let bestY = py;
      for (let j = -search; j <= search; j++) {
        for (let i = -search; i <= search; i++) {
          if (i === 0 && j === 0) continue;
          const cost = sad(a, b, cx, cy, half, px + i, py + j, best);
          if (cost < best) {
            best = cost;
            bestX = px + i;
            bestY = py + j;
          }
        }
      }
      const moves = stay - best >= margin;
      dx[t] = moves ? bestX : px;
      dy[t] = moves ? bestY : py;
    }
  }
  return { cols, rows, dx, dy };
}

/**
 * `frame` moved back by its motion: each pixel's move is interpolated between tile centres, and
 * sampled bilinearly. Null when nothing moved.
 */
function warp(
  frame: Uint8ClampedArray,
  width: number,
  height: number,
  motion: Motion,
): Uint8ClampedArray | null {
  const { cols, rows, dx, dy } = motion;
  if (dx.every((v) => v === 0) && dy.every((v) => v === 0)) return null;
  const left = new Int32Array(width);
  const right = new Int32Array(width);
  const across = new Float32Array(width);
  for (let x = 0; x < width; x++) {
    const tx = Math.min(cols - 1, Math.max(0, (x - TILE / 2) / TILE));
    left[x] = Math.floor(tx);
    right[x] = Math.min(cols - 1, left[x]! + 1);
    across[x] = tx - left[x]!;
  }
  const out = new Uint8ClampedArray(frame.length);
  for (let y = 0; y < height; y++) {
    const ty = Math.min(rows - 1, Math.max(0, (y - TILE / 2) / TILE));
    const t0 = Math.floor(ty) * cols;
    const t1 = Math.min(rows - 1, Math.floor(ty) + 1) * cols;
    const fy = ty - Math.floor(ty);
    for (let x = 0, o = y * width * 4; x < width; x++, o += 4) {
      const a = t0 + left[x]!;
      const b = t0 + right[x]!;
      const c = t1 + left[x]!;
      const d = t1 + right[x]!;
      out[o + 3] = 255;
      if (
        dx[a] === dx[b] &&
        dx[a] === dx[c] &&
        dx[a] === dx[d] &&
        dy[a] === dy[b] &&
        dy[a] === dy[c] &&
        dy[a] === dy[d]
      ) {
        const sx = Math.min(width - 1, Math.max(0, x + dx[a]!));
        const sy = Math.min(height - 1, Math.max(0, y + dy[a]!));
        const i = (sy * width + sx) * 4;
        out[o] = frame[i]!;
        out[o + 1] = frame[i + 1]!;
        out[o + 2] = frame[i + 2]!;
        continue;
      }
      const fx = across[x]!;
      const mx =
        (dx[a]! * (1 - fx) + dx[b]! * fx) * (1 - fy) + (dx[c]! * (1 - fx) + dx[d]! * fx) * fy;
      const my =
        (dy[a]! * (1 - fx) + dy[b]! * fx) * (1 - fy) + (dy[c]! * (1 - fx) + dy[d]! * fx) * fy;
      const sx = Math.min(width - 1, Math.max(0, x + mx));
      const sy = Math.min(height - 1, Math.max(0, y + my));
      const x0 = Math.floor(sx);
      const y0 = Math.floor(sy);
      const x1 = Math.min(width - 1, x0 + 1);
      const y1 = Math.min(height - 1, y0 + 1);
      const ax = sx - x0;
      const ay = sy - y0;
      const i00 = (y0 * width + x0) * 4;
      const i10 = (y0 * width + x1) * 4;
      const i01 = (y1 * width + x0) * 4;
      const i11 = (y1 * width + x1) * 4;
      for (let ch = 0; ch < 3; ch++) {
        out[o + ch] =
          (frame[i00 + ch]! * (1 - ax) + frame[i10 + ch]! * ax) * (1 - ay) +
          (frame[i01 + ch]! * (1 - ax) + frame[i11 + ch]! * ax) * ay;
      }
    }
  }
  return out;
}

/** A tile's move at (x, y), interpolated between tile centres as `warp` does. */
function moveAt({ cols, rows, dx, dy }: Motion, x: number, y: number): [number, number] {
  const tx = Math.min(cols - 1, Math.max(0, (x - TILE / 2) / TILE));
  const ty = Math.min(rows - 1, Math.max(0, (y - TILE / 2) / TILE));
  const s0 = Math.floor(tx);
  const t0 = Math.floor(ty);
  const s1 = Math.min(cols - 1, s0 + 1);
  const t1 = Math.min(rows - 1, t0 + 1);
  const fx = tx - s0;
  const fy = ty - t0;
  const mix = (v: Int16Array) =>
    (v[t0 * cols + s0]! * (1 - fx) + v[t0 * cols + s1]! * fx) * (1 - fy) +
    (v[t1 * cols + s0]! * (1 - fx) + v[t1 * cols + s1]! * fx) * fy;
  return [mix(dx), mix(dy)];
}

/**
 * The median, over a grid of samples, of the 3x3 mean squared difference from the reference.
 * With the frame's motion, each sample takes the frame as it is or moved back, whichever matches
 * better: when the whole picture moved (a camera held in the hand), still pixels no longer line
 * up, and only the moved frame shows what noise alone gives.
 */
function noiseLevel(
  frame: Uint8ClampedArray,
  reference: Uint8ClampedArray,
  width: number,
  height: number,
  motion: Motion | null,
) {
  const step = sampleStep(width, height);
  const samples = new Float32Array(Math.ceil(height / step) * Math.ceil(width / step));
  let count = 0;
  for (let y = 1; y < height - 1; y += step) {
    for (let x = 1; x < width - 1; x += step) {
      let best = 0;
      for (let j = -1; j <= 1; j++) {
        for (let k = 0, i = ((y + j) * width + x - 1) * 4; k < 3; k++, i += 4) {
          const r = frame[i]! - reference[i]!;
          const g = frame[i + 1]! - reference[i + 1]!;
          const b = frame[i + 2]! - reference[i + 2]!;
          best += r * r + g * g + b * b;
        }
      }
      const [mx, my] = motion ? moveAt(motion, x, y) : [0, 0];
      if (mx !== 0 || my !== 0) {
        let moved = 0;
        for (let j = -1; j <= 1; j++) {
          for (let k = -1; k <= 1; k++) {
            const sx = Math.min(width - 1, Math.max(0, x + k + mx));
            const sy = Math.min(height - 1, Math.max(0, y + j + my));
            const x0 = Math.floor(sx);
            const y0 = Math.floor(sy);
            const x1 = Math.min(width - 1, x0 + 1);
            const y1 = Math.min(height - 1, y0 + 1);
            const ax = sx - x0;
            const ay = sy - y0;
            const o = ((y + j) * width + x + k) * 4;
            for (let c = 0; c < 3; c++) {
              const v =
                (frame[(y0 * width + x0) * 4 + c]! * (1 - ax) +
                  frame[(y0 * width + x1) * 4 + c]! * ax) *
                  (1 - ay) +
                (frame[(y1 * width + x0) * 4 + c]! * (1 - ax) +
                  frame[(y1 * width + x1) * 4 + c]! * ax) *
                  ay;
              moved += (v - reference[o + c]!) ** 2;
            }
          }
        }
        best = moved;
      }
      samples[count++] = best / 27;
    }
  }
  return median(samples.subarray(0, count));
}

/** Merges RGBA frames of the same size. One frame comes back as it is. */
export function mergeBurst(
  frames: Uint8ClampedArray[],
  width: number,
  height: number,
  options: MergeOptions = {},
): MergedBurst {
  const n = width * height;
  if (frames.length === 0) throw new Error("No frames to merge.");
  for (const frame of frames) {
    if (frame.length !== n * 4) throw new Error("The frames differ in size.");
  }
  const reference =
    options.reference ?? (frames.length > 1 ? pickReference(frames, width, height) : 0);
  const base = frames[reference];
  if (!base) throw new Error("No such reference frame.");

  // Motion first (the slow part), then the noise level from what lines up best.
  const target = options.align === false ? null : pyramid(base, width, height);
  const others: Array<{ frame: Uint8ClampedArray; motion: Motion | null }> = [];
  let level = Infinity;
  frames.forEach((frame, k) => {
    if (k === reference) return;
    const still = noiseLevel(frame, base, width, height, null);
    // The camera repeated the reference frame: nothing to average.
    if (still < SAME_FRAME) return;
    const found = target && estimateMotion(target, pyramid(frame, width, height), width, height);
    const motion =
      found && (found.dx.some((v) => v !== 0) || found.dy.some((v) => v !== 0)) ? found : null;
    others.push({ frame, motion });
    level = Math.min(level, motion ? noiseLevel(frame, base, width, height, motion) : still);
  });
  if (others.length === 0)
    return { pixels: new Uint8ClampedArray(base), reference, frames: 1, level: 0 };
  level = Math.max(level, MIN_LEVEL);

  const sums = new Float32Array(n * 3);
  const weights = new Float32Array(n).fill(1);
  for (let p = 0, i = 0, j = 0; p < n; p++, i += 4, j += 3) {
    sums[j] = base[i]!;
    sums[j + 1] = base[i + 1]!;
    sums[j + 2] = base[i + 2]!;
  }
  const d = new Float32Array(n);
  const tmp = new Float32Array(n);
  const movedD = new Float32Array(target ? n : 0);
  const gap = new Float32Array(target ? n : 0);
  const useMoved = new Uint8Array(target ? n : 0);
  const inverse = 1 / level;

  for (const { frame, motion } of others) {
    difference(frame, base, width, height, d, tmp);
    const moved = motion && warp(frame, width, height, motion);
    if (moved) {
      difference(moved, base, width, height, movedD, tmp);
      for (let p = 0; p < n; p++) gap[p] = movedD[p]! - d[p]!;
      boxSum(gap, width, height, CHOICE_RADIUS, tmp);
      for (let p = 0; p < n; p++) {
        const better = gap[p]! < 0;
        useMoved[p] = better ? 1 : 0;
        if (better) d[p] = movedD[p]!;
      }
    }
    // The differences become this frame's weights.
    for (let p = 0; p < n; p++) {
      const r = d[p]! * inverse;
      d[p] = r <= THRESHOLD ? 1 : Math.exp((THRESHOLD - r) * FALLOFF);
    }
    feather(d, width, height, tmp);
    for (let p = 0, i = 0, j = 0; p < n; p++, i += 4, j += 3) {
      const w = d[p]!;
      if (w < 0.01) continue;
      const source = moved && useMoved[p] ? moved : frame;
      sums[j] = sums[j]! + w * source[i]!;
      sums[j + 1] = sums[j + 1]! + w * source[i + 1]!;
      sums[j + 2] = sums[j + 2]! + w * source[i + 2]!;
      weights[p] = weights[p]! + w;
    }
  }

  const pixels = new Uint8ClampedArray(n * 4);
  let total = 0;
  for (let p = 0, i = 0, j = 0; p < n; p++, i += 4, j += 3) {
    const w = weights[p]!;
    total += w;
    // Uint8ClampedArray rounds to the nearest level.
    pixels[i] = sums[j]! / w;
    pixels[i + 1] = sums[j + 1]! / w;
    pixels[i + 2] = sums[j + 2]! / w;
    pixels[i + 3] = 255;
  }
  return { pixels, reference, frames: total / n, level };
}
