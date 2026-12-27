//! Merges a burst of camera frames into one cleaner photo, as phone cameras do in low light.
//! The same steps and numbers as `apps/web/lib/photo/burst.ts`.
//!
//! Averaging N frames cuts the sensor's noise by the square root of N, as long as they line up.
//! Webcams stand still but people don't, so each frame is first lined up with the reference
//! frame in tiles, and wherever it still does not match, as it is or moved, it is left out:
//! nothing ghosts, and those parts keep the reference frame's own noise.
//!
//! 1. Reference: the sharpest frame (least motion blur), favouring the middle of the burst.
//! 2. Alignment: coarse to fine block matching of each frame against it, tile by tile. A frame
//!    that is the reference again (cameras repeat frames) is dropped.
//! 3. Noise level: for each other frame, the median over the picture of the 3x3 mean squared
//!    colour difference from the reference, where tiles moved after moving them back. Most of
//!    the picture lines up, so the median is what noise alone gives. The smallest one is used.
//! 4. Each pixel takes the frame as it is or moved back, whichever matches the reference better
//!    around it: still parts keep their exact match, and only what moved uses the motion.
//! 5. Weights: a frame counts fully where its difference stays within 2.5 times the noise level,
//!    and fades out quickly above it. The weights are eroded, then blurred, by a pixel, so where
//!    a frame is left out its edges fade instead of ending in hard patches.

use crate::{PhotoError, Still};

/// Differences up to this many times the noise level count as noise.
const THRESHOLD: f32 = 2.5;
/// How fast a frame fades out above the threshold.
const FALLOFF: f32 = 1.5;
/// Sharpness a frame further from the middle gives up, per frame of distance.
const MIDDLE_BIAS: f64 = 0.03;
/// Below this, differences are rounding (and identical frames merge fully).
const MIN_LEVEL: f32 = 2.0;
/// A frame this close to the reference is the same frame again.
const SAME_FRAME: f32 = 0.5;
/// Radius of the window over which a pixel chooses its frame as it is or moved.
const CHOICE_RADIUS: usize = 3;

const TILE: usize = 16;
const LEVELS: usize = 3;
/// Search at the coarsest level, in its pixels (x4 at full size), then one at each finer one.
const COARSE_SEARCH: i32 = 4;
/// A move must beat staying put by this many standard deviations of a still window's matching
/// cost, or noise would pick moves at random in flat and finely textured areas: more for the
/// coarse search, where the best of 80 random costs is often 2.5 deviations below their mean.
const COARSE_MARGIN: f32 = 3.5;
const FINE_MARGIN: f32 = 2.5;

/// About this many samples give a median within a few percent.
const SAMPLES: usize = 8192;

#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Which frame the others are merged into. By default the sharpest, favouring the middle.
    pub reference: Option<usize>,
    /// Line the frames up with the reference first, so moving parts merge too.
    pub align: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            reference: None,
            align: true,
        }
    }
}

#[derive(Debug)]
pub struct Merged {
    pub picture: Still,
    /// The frame that the others were merged into.
    pub reference: usize,
    /// Frames averaged per pixel, on average: 1 when nothing could be merged.
    pub frames: f32,
}

/// Width and height of the frames.
#[derive(Clone, Copy)]
struct Size {
    w: usize,
    h: usize,
}

impl Size {
    fn pixels(self) -> usize {
        self.w * self.h
    }

    /// Every how many pixels and rows to sample a picture of this size.
    fn sample_step(self) -> usize {
        ((self.pixels() as f64 / SAMPLES as f64).sqrt() as usize).max(1)
    }
}

/// Merges frames of the same size. One frame comes back as it is.
pub fn merge(frames: &[Still], options: Options) -> Result<Merged, PhotoError> {
    let first = frames.first().ok_or(PhotoError::NoFrames)?;
    let size = Size {
        w: first.width as usize,
        h: first.height as usize,
    };
    let same = |frame: &Still| {
        (frame.width, frame.height) == (first.width, first.height)
            && frame.rgba.len() == size.pixels() * 4
    };
    if size.pixels() == 0 || !frames.iter().all(same) {
        return Err(PhotoError::DifferentSizes);
    }
    let frames: Vec<&[u8]> = frames.iter().map(|frame| frame.rgba.as_slice()).collect();
    let reference = options
        .reference
        .filter(|k| *k < frames.len())
        .unwrap_or_else(|| pick_reference(&frames, size));
    let base = frames[reference];

    // Motion first (the slow part), then the noise level from what lines up best.
    let target = options.align.then(|| pyramid(base, size));
    let mut others = Vec::new();
    let mut level = f32::INFINITY;
    for (k, frame) in frames.iter().enumerate() {
        if k == reference {
            continue;
        }
        let still = noise_level(frame, base, size, None);
        if still < SAME_FRAME {
            continue; // The camera repeated the reference: nothing to average.
        }
        let motion = target
            .as_ref()
            .map(|target| estimate_motion(target, &pyramid(frame, size), size))
            .filter(Motion::is_any);
        let noise = motion
            .as_ref()
            .map_or(still, |motion| noise_level(frame, base, size, Some(motion)));
        level = level.min(noise);
        others.push((*frame, motion));
    }
    if others.is_empty() {
        return Ok(Merged {
            picture: Still {
                width: first.width,
                height: first.height,
                rgba: base.to_vec(),
            },
            reference,
            frames: 1.0,
        });
    }
    let (rgba, frames) = blend(base, &others, level.max(MIN_LEVEL), size);
    Ok(Merged {
        picture: Still {
            width: first.width,
            height: first.height,
            rgba,
        },
        reference,
        frames,
    })
}

fn blend(
    base: &[u8],
    others: &[(&[u8], Option<Motion>)],
    level: f32,
    size: Size,
) -> (Vec<u8>, f32) {
    let n = size.pixels();
    let mut sums: Vec<[f32; 3]> = base.as_chunks::<4>().0.iter().map(colour).collect();
    let mut weights = vec![1.0_f32; n];
    let mut tmp = vec![0.0_f32; n];
    for (frame, motion) in others {
        let mut d = difference(frame, base, size, &mut tmp);
        let moved = motion.as_ref().map(|motion| warp(frame, size, motion));
        let mut use_moved = Vec::new();
        if let Some(moved) = &moved {
            let moved_d = difference(moved, base, size, &mut tmp);
            let mut gap: Vec<f32> = moved_d.iter().zip(&d).map(|(a, b)| a - b).collect();
            box_sum(&mut gap, size, CHOICE_RADIUS, &mut tmp);
            use_moved = gap.iter().map(|gap| *gap < 0.0).collect();
            for ((d, moved_d), better) in d.iter_mut().zip(moved_d).zip(&use_moved) {
                if *better {
                    *d = moved_d;
                }
            }
        }
        // The differences become this frame's weights.
        for d in &mut d {
            let r = *d / level;
            *d = if r <= THRESHOLD {
                1.0
            } else {
                ((THRESHOLD - r) * FALLOFF).exp()
            };
        }
        feather(&mut d, size, &mut tmp);
        for (p, w) in d.into_iter().enumerate() {
            if w < 0.01 {
                continue;
            }
            let source = match &moved {
                Some(moved) if use_moved[p] => moved.as_slice(),
                _ => frame,
            };
            let c = at(source, p);
            for (sum, c) in sums[p].iter_mut().zip(c) {
                *sum += w * c;
            }
            weights[p] += w;
        }
    }
    let mut rgba = Vec::with_capacity(n * 4);
    for (sum, w) in sums.iter().zip(&weights) {
        rgba.extend(sum.map(|c| to_byte(c / w)));
        rgba.push(255);
    }
    let total: f64 = weights.iter().map(|w| f64::from(*w)).sum();
    (rgba, (total / n as f64) as f32)
}

fn colour([r, g, b, _]: &[u8; 4]) -> [f32; 3] {
    [*r, *g, *b].map(f32::from)
}

fn at(frame: &[u8], p: usize) -> [f32; 3] {
    [frame[p * 4], frame[p * 4 + 1], frame[p * 4 + 2]].map(f32::from)
}

fn to_byte(value: f32) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

/// Energy of the Laplacian of the half-size luma: motion blur lowers it.
fn sharpness(frame: &[u8], size: Size) -> f64 {
    let (w, h) = (size.w / 2, size.h / 2);
    if w < 3 || h < 3 {
        return 0.0;
    }
    let mut luma = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let i = y * 2 * size.w + x * 2;
            let mut sum = [0.0; 3];
            for p in [i, i + 1, i + size.w, i + size.w + 1] {
                for (sum, c) in sum.iter_mut().zip(at(frame, p)) {
                    *sum += c;
                }
            }
            luma.push(77.0 * sum[0] + 150.0 * sum[1] + 29.0 * sum[2]);
        }
    }
    let mut sum = 0.0;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let p = y * w + x;
            let lap = 4.0 * luma[p] - luma[p - 1] - luma[p + 1] - luma[p - w] - luma[p + w];
            sum += f64::from(lap) * f64::from(lap);
        }
    }
    sum / ((w - 2) * (h - 2)) as f64
}

fn pick_reference(frames: &[&[u8]], size: Size) -> usize {
    if frames.len() < 2 {
        return 0;
    }
    let middle = (frames.len() - 1) as f64 / 2.0;
    let mut best = (0, f64::NEG_INFINITY);
    for (k, frame) in frames.iter().enumerate() {
        let score = sharpness(frame, size) * (1.0 - MIDDLE_BIAS * (k as f64 - middle).abs());
        if score > best.1 {
            best = (k, score);
        }
    }
    best.0
}

fn median(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let middle = values.len() / 2;
    *values.select_nth_unstable_by(middle, f32::total_cmp).1
}

/// Sums over the square of radius r around each pixel (edge pixels repeated), in place.
fn box_sum(values: &mut [f32], size: Size, r: usize, tmp: &mut [f32]) {
    let Size { w, h } = size;
    for (row, out) in values.chunks_exact(w).zip(tmp.chunks_exact_mut(w)) {
        let mut acc = f64::from(row[0]) * (r + 1) as f64;
        for k in 1..=r {
            acc += f64::from(row[k.min(w - 1)]);
        }
        for (x, out) in out.iter_mut().enumerate() {
            *out = acc as f32;
            acc += f64::from(row[(x + r + 1).min(w - 1)]) - f64::from(row[x.saturating_sub(r)]);
        }
    }
    let row = |y: usize| y.min(h - 1) * w;
    let mut acc: Vec<f64> = tmp[..w]
        .iter()
        .map(|v| f64::from(*v) * (r + 1) as f64)
        .collect();
    for k in 1..=r {
        for (acc, v) in acc.iter_mut().zip(&tmp[row(k)..]) {
            *acc += f64::from(*v);
        }
    }
    for y in 0..h {
        let (add, sub) = (row(y + r + 1), row(y.saturating_sub(r)));
        let out = &mut values[y * w..(y + 1) * w];
        for (((out, acc), add), sub) in out
            .iter_mut()
            .zip(&mut acc)
            .zip(&tmp[add..])
            .zip(&tmp[sub..])
        {
            *out = *acc as f32;
            *acc += f64::from(*add) - f64::from(*sub);
        }
    }
}

/// The 3x3 mean of the per-pixel mean squared colour difference.
fn difference(frame: &[u8], reference: &[u8], size: Size, tmp: &mut [f32]) -> Vec<f32> {
    let pairs = frame
        .as_chunks::<4>()
        .0
        .iter()
        .zip(reference.as_chunks::<4>().0);
    let mut out: Vec<f32> = pairs
        .map(|(a, b)| {
            let squared = |c: usize| (i32::from(a[c]) - i32::from(b[c])).pow(2);
            (squared(0) + squared(1) + squared(2)) as f32 / 27.0
        })
        .collect();
    box_sum(&mut out, size, 1, tmp);
    out
}

/// Erodes, then blurs, by a pixel, in place. Eroding first means that no pixel ends up with more
/// weight than it had: a frame left out somewhere stays out there, and its edges fade.
fn feather(weights: &mut [f32], size: Size, tmp: &mut [f32]) {
    let Size { w, h } = size;
    for (row, out) in weights.chunks_exact(w).zip(tmp.chunks_exact_mut(w)) {
        for (x, out) in out.iter_mut().enumerate() {
            *out = row[x.saturating_sub(1)]
                .min(row[x])
                .min(row[(x + 1).min(w - 1)]);
        }
    }
    for (y, out) in weights.chunks_exact_mut(w).enumerate() {
        let (up, down) = (y.saturating_sub(1) * w, (y + 1).min(h - 1) * w);
        for (x, out) in out.iter_mut().enumerate() {
            *out = tmp[up + x].min(tmp[y * w + x]).min(tmp[down + x]) / 9.0;
        }
    }
    box_sum(weights, size, 1, tmp);
}

struct Level {
    data: Vec<f32>,
    size: Size,
}

/// Full-size luma, then 2x2 averages: `LEVELS` pictures, each half the size of the last.
fn pyramid(frame: &[u8], size: Size) -> Vec<Level> {
    let data = frame.as_chunks::<4>().0.iter().map(colour);
    let mut levels = vec![Level {
        data: data
            .map(|[r, g, b]| 0.299 * r + 0.587 * g + 0.114 * b)
            .collect(),
        size,
    }];
    for l in 1..LEVELS {
        let last = &levels[l - 1];
        let size = Size {
            w: last.size.w / 2,
            h: last.size.h / 2,
        };
        let mut data = Vec::with_capacity(size.pixels());
        for y in 0..size.h {
            for x in 0..size.w {
                let i = y * 2 * last.size.w + x * 2;
                let below = i + last.size.w;
                let sum = last.data[i] + last.data[i + 1] + last.data[below] + last.data[below + 1];
                data.push(sum / 4.0);
            }
        }
        levels.push(Level { data, size });
    }
    levels
}

/// Spread of the luma difference between two frames where nothing moved (median based).
fn luma_noise(a: &Level, b: &Level) -> f32 {
    let step = a.size.sample_step();
    let mut samples = Vec::with_capacity(SAMPLES * 2);
    for y in (0..a.size.h).step_by(step) {
        for x in (0..a.size.w).step_by(step) {
            let p = y * a.size.w + x;
            samples.push((a.data[p] - b.data[p]).abs());
        }
    }
    1.4826 * median(&mut samples)
}

/// A square window: its centre, and half its side.
#[derive(Clone, Copy)]
struct Window {
    x: i32,
    y: i32,
    half: i32,
}

/// Sum of absolute differences between a window of `a` and the same window of `b` moved by
/// (dx, dy), edges repeated. Stops early once it reaches `limit`.
fn sad(a: &Level, b: &Level, window: Window, (dx, dy): (i32, i32), limit: f32) -> f32 {
    let (w, h) = (a.size.w as i32, a.size.h as i32);
    let (x0, x1) = (window.x - window.half, window.x + window.half);
    let (y0, y1) = (window.y - window.half, window.y + window.half);
    let mut sum = 0.0;
    let inside = |x0: i32, y0: i32, x1: i32, y1: i32| x0 >= 0 && y0 >= 0 && x1 <= w && y1 <= h;
    if inside(x0, y0, x1, y1) && inside(x0 + dx, y0 + dy, x1 + dx, y1 + dy) {
        let side = (2 * window.half) as usize;
        for y in y0..y1 {
            let i = (y * w + x0) as usize;
            let j = ((y + dy) * w + x0 + dx) as usize;
            let rows = a.data[i..i + side].iter().zip(&b.data[j..j + side]);
            sum += rows.map(|(a, b)| (a - b).abs()).sum::<f32>();
            if sum >= limit {
                return sum;
            }
        }
        return sum;
    }
    let pixel = |level: &Level, x: i32, y: i32| {
        level.data[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize]
    };
    for y in y0..y1 {
        for x in x0..x1 {
            sum += (pixel(a, x, y) - pixel(b, x + dx, y + dy)).abs();
        }
        if sum >= limit {
            return sum;
        }
    }
    sum
}

/// Tiles of the full-size picture, and how far each one moved (in whole pixels).
struct Motion {
    cols: usize,
    rows: usize,
    moves: Vec<(i32, i32)>,
}

impl Motion {
    fn is_any(&self) -> bool {
        self.moves.iter().any(|step| *step != (0, 0))
    }

    /// A pixel's move, interpolated between the centres of the tiles around it.
    fn at(&self, x: usize, y: usize) -> (f32, f32) {
        let place = |v: usize, count: usize| {
            let t = ((v as f32 - TILE as f32 / 2.0) / TILE as f32).clamp(0.0, (count - 1) as f32);
            let first = t as usize;
            (first, (first + 1).min(count - 1), t - first as f32)
        };
        let (s0, s1, fx) = place(x, self.cols);
        let (t0, t1, fy) = place(y, self.rows);
        let tile = |s: usize, t: usize| self.moves[t * self.cols + s];
        let corners = [tile(s0, t0), tile(s1, t0), tile(s0, t1), tile(s1, t1)];
        if corners.iter().all(|corner| *corner == corners[0]) {
            return (corners[0].0 as f32, corners[0].1 as f32);
        }
        let mix = |v: [i32; 4]| {
            let [a, b, c, d] = v.map(|v| v as f32);
            (a * (1.0 - fx) + b * fx) * (1.0 - fy) + (c * (1.0 - fx) + d * fx) * fy
        };
        (mix(corners.map(|c| c.0)), mix(corners.map(|c| c.1)))
    }
}

/// Coarse to fine block matching of `frame` against `reference`, tile by tile.
fn estimate_motion(reference: &[Level], frame: &[Level], size: Size) -> Motion {
    let (cols, rows) = (size.w.div_ceil(TILE), size.h.div_ceil(TILE));
    let mut moves = vec![(0, 0); cols * rows];
    for l in (0..LEVELS).rev() {
        let (a, b) = (&reference[l], &frame[l]);
        if a.size.pixels() == 0 {
            continue;
        }
        let scale = 1 << l;
        // Windows of at least 8x8 at the coarse levels, overlapping their neighbours.
        let half = (TILE as i32 / 2 / scale).max(4);
        let coarse = l == LEVELS - 1;
        let search = if coarse { COARSE_SEARCH } else { 1 };
        // A sum of N absolute differences of still, noisy pixels varies by about 0.6 sigma
        // sqrt(N). Sigma is measured at each level: camera noise is spatially correlated, so
        // halving the picture does not halve it.
        let sigma = luma_noise(a, b).max(0.25);
        let margin = if coarse { COARSE_MARGIN } else { FINE_MARGIN };
        let margin = margin * 0.6 * sigma * (2 * half) as f32;
        for (t, step) in moves.iter_mut().enumerate() {
            let centre = |tile: usize| {
                let middle = (tile * TILE + TILE / 2) as f32 / scale as f32;
                middle.round() as i32
            };
            let window = Window {
                x: centre(t % cols),
                y: centre(t / cols),
                half,
            };
            // The coarser level's estimate, doubled; zero at the coarsest.
            let (px, py) = if coarse {
                (0, 0)
            } else {
                (step.0 * 2, step.1 * 2)
            };
            let stay = sad(a, b, window, (px, py), f32::INFINITY);
            let mut best = (stay, (px, py));
            for j in -search..=search {
                for i in -search..=search {
                    let to = (px + i, py + j);
                    if (i, j) != (0, 0) {
                        let cost = sad(a, b, window, to, best.0);
                        if cost < best.0 {
                            best = (cost, to);
                        }
                    }
                }
            }
            *step = if stay - best.0 >= margin {
                best.1
            } else {
                (px, py)
            };
        }
    }
    Motion { cols, rows, moves }
}

/// One colour from between four pixels, edges repeated.
fn between(frame: &[u8], size: Size, x: f32, y: f32) -> [f32; 3] {
    let x = x.clamp(0.0, (size.w - 1) as f32);
    let y = y.clamp(0.0, (size.h - 1) as f32);
    let (x0, y0) = (x as usize, y as usize);
    let (ax, ay) = (x - x0 as f32, y - y0 as f32);
    if ax == 0.0 && ay == 0.0 {
        return at(frame, y0 * size.w + x0);
    }
    let (x1, y1) = ((x0 + 1).min(size.w - 1), (y0 + 1).min(size.h - 1));
    let [a, b, c, d] =
        [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| at(frame, y * size.w + x));
    std::array::from_fn(|k| {
        (a[k] * (1.0 - ax) + b[k] * ax) * (1.0 - ay) + (c[k] * (1.0 - ax) + d[k] * ax) * ay
    })
}

/// `frame` moved back by its motion.
fn warp(frame: &[u8], size: Size, motion: &Motion) -> Vec<u8> {
    let mut out = Vec::with_capacity(size.pixels() * 4);
    for y in 0..size.h {
        for x in 0..size.w {
            let (dx, dy) = motion.at(x, y);
            let c = between(frame, size, x as f32 + dx, y as f32 + dy);
            out.extend(c.map(to_byte));
            out.push(255);
        }
    }
    out
}

/// The median, over a grid of samples, of the 3x3 mean squared difference from the reference.
/// With the frame's motion, each sample that moved is compared where it came from: when the
/// whole picture moved (a camera held in the hand), only that shows what noise alone gives.
fn noise_level(frame: &[u8], reference: &[u8], size: Size, motion: Option<&Motion>) -> f32 {
    let step = size.sample_step();
    let mut samples = Vec::with_capacity(SAMPLES * 2);
    for y in (1..size.h.saturating_sub(1)).step_by(step) {
        for x in (1..size.w.saturating_sub(1)).step_by(step) {
            let (mx, my) = motion.map_or((0.0, 0.0), |motion| motion.at(x, y));
            let mut sum = 0.0;
            for j in 0..3 {
                for i in 0..3 {
                    let (px, py) = (x + i - 1, y + j - 1);
                    let there = at(reference, py * size.w + px);
                    let here = between(frame, size, px as f32 + mx, py as f32 + my);
                    for (a, b) in here.into_iter().zip(there) {
                        sum += (a - b) * (a - b);
                    }
                }
            }
            samples.push(sum / 27.0);
        }
    }
    median(&mut samples)
}

#[cfg(test)]
#[path = "burst_tests.rs"]
mod tests;
