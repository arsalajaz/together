//! The cases of `apps/web/test/photo-burst.test.ts`, with the same pictures.

use super::*;

const W: usize = 160;
const H: usize = 120;

/// The web's seeded random numbers (mulberry32), so the noise is the same on every run.
struct Random(u32);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let state = self.0;
        let mut t = (state ^ (state >> 15)).wrapping_mul(1 | state);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }

    fn gaussian(&mut self) -> f64 {
        let (a, b) = (self.next(), self.next());
        (-2.0 * (1.0 - a).ln()).sqrt() * (2.0 * std::f64::consts::PI * b).cos()
    }
}

struct Scene {
    width: usize,
    rgb: Vec<f64>,
}

/// A scene with detail at several scales and no repeating pattern: random values on coarse and
/// fine grids, smoothly interpolated. `margin` extra pixels on each side allow moved views.
fn texture(seed: u32, margin: usize) -> Scene {
    let (width, height) = (W + 2 * margin, H + 2 * margin);
    let mut random = Random(seed);
    let mut rgb = vec![128.0; width * height * 3];
    for (cell, amount) in [(24, 70.0), (8, 35.0), (3, 30.0)] {
        let cols = width.div_ceil(cell) + 2;
        let count = cols * (height.div_ceil(cell) + 2) * 3;
        let grid: Vec<f64> = (0..count).map(|_| random.next() - 0.5).collect();
        for y in 0..height {
            for x in 0..width {
                let (gx, gy) = (x as f64 / cell as f64, y as f64 / cell as f64);
                let (x0, y0) = (gx as usize, gy as usize);
                let (fx, fy) = (gx - x0 as f64, gy - y0 as f64);
                for c in 0..3 {
                    let at = |i: usize, j: usize| grid[((j * cols + i) * 3 + c) % grid.len()];
                    let v = (at(x0, y0) * (1.0 - fx) + at(x0 + 1, y0) * fx) * (1.0 - fy)
                        + (at(x0, y0 + 1) * (1.0 - fx) + at(x0 + 1, y0 + 1) * fx) * fy;
                    rgb[(y * width + x) * 3 + c] += amount * v;
                }
            }
        }
    }
    Scene { width, rgb }
}

type Paint<'a> = &'a dyn Fn(usize, usize) -> Option<[f64; 3]>;

/// A view of a scene, from (left, top), with camera noise of this strength.
fn frame(scene: &Scene, noise: f64, seed: u32, from: (usize, usize), paint: Paint) -> Still {
    let mut random = Random(seed);
    let mut rgba = Vec::with_capacity(W * H * 4);
    for y in 0..H {
        for x in 0..W {
            let painted = paint(x, y);
            for c in 0..3 {
                let there = ((y + from.1) * scene.width + x + from.0) * 3 + c;
                let clean = painted.map_or_else(|| scene.rgb[there], |colour| colour[c]);
                let value = clean + noise * random.gaussian();
                rgba.push(value.round().clamp(0.0, 255.0) as u8);
            }
            rgba.push(255);
        }
    }
    Still {
        width: W as u32,
        height: H as u32,
        rgba,
    }
}

fn plain(scene: &Scene, noise: f64, seed: u32) -> Still {
    frame(scene, noise, seed, (0, 0), &|_, _| None)
}

/// Mean squared error over the pixels that `inside` accepts.
fn error(a: &Still, b: &Still, inside: impl Fn(usize, usize) -> bool) -> f64 {
    let (mut sum, mut count) = (0.0, 0.0);
    for y in 0..H {
        for x in 0..W {
            if inside(x, y) {
                for c in 0..3 {
                    let i = (y * W + x) * 4 + c;
                    sum += (f64::from(a.rgba[i]) - f64::from(b.rgba[i])).powi(2);
                    count += 1.0;
                }
            }
        }
    }
    sum / count
}

fn into(reference: usize) -> Options {
    Options {
        reference: Some(reference),
        ..Default::default()
    }
}

#[test]
fn still_frames_give_much_less_noise_than_one() {
    let scene = texture(1, 0);
    let clean = plain(&scene, 0.0, 0);
    let frames: Vec<_> = (0..6).map(|k| plain(&scene, 8.0, 100 + k)).collect();
    let merged = merge(&frames, Options::default()).unwrap();
    let single = error(&frames[merged.reference], &clean, |_, _| true);
    assert!(single > 50.0, "{single}");
    // Six frames would cut the noise six times; most pixels merge every frame.
    let left = error(&merged.picture, &clean, |_, _| true);
    assert!(left < single / 4.0, "{left} of {single}");
    assert!(merged.frames > 5.0, "{}", merged.frames);
}

#[test]
fn what_moved_is_left_out_so_nothing_ghosts() {
    let scene = texture(2, 0);
    // A red square that crosses the picture, 8 pixels each frame.
    let square = |k: usize| {
        move |x: usize, y: usize| {
            let on = (20 + 8 * k..44 + 8 * k).contains(&x) && (40..64).contains(&y);
            on.then_some([230.0, 30.0, 40.0])
        }
    };
    let frames: Vec<_> = (0..6)
        .map(|k| frame(&scene, 6.0, 200 + k as u32, (0, 0), &square(k)))
        .collect();
    let clean = frame(&scene, 0.0, 0, (0, 0), &square(3));
    let merged = merge(&frames, into(3)).unwrap();
    // Everywhere the square ever was: the reference's picture, not a blend.
    let crossed = |x: usize, y: usize| (18..86).contains(&x) && (38..66).contains(&y);
    let single = error(&frames[3], &clean, crossed);
    assert!(error(&merged.picture, &clean, crossed) < single * 1.2);
    let mean = Still {
        rgba: (0..W * H * 4)
            .map(|i| (frames.iter().map(|f| u32::from(f.rgba[i])).sum::<u32>() / 6) as u8)
            .collect(),
        ..clean.clone()
    };
    assert!(error(&mean, &clean, crossed) > single * 20.0);
}

#[test]
fn frames_of_a_moving_camera_line_up_first() {
    let margin = 12;
    let scene = texture(3, margin);
    // Two pixels to the right and one down for each frame.
    let frames: Vec<_> = (0..6)
        .map(|k| {
            let from = (margin + 2 * k - 6, margin + k - 3);
            frame(&scene, 8.0, 300 + k as u32, from, &|_, _| None)
        })
        .collect();
    let clean = frame(&scene, 0.0, 0, (margin, margin), &|_, _| None);
    let interior = |x: usize, y: usize| (16..W - 16).contains(&x) && (16..H - 16).contains(&y);
    let single = error(&frames[3], &clean, interior);
    let aligned = merge(&frames, into(3)).unwrap();
    let options = Options {
        align: false,
        ..into(3)
    };
    let unaligned = merge(&frames, options).unwrap();
    let left = error(&aligned.picture, &clean, interior);
    assert!(left < single / 4.0, "{left} of {single}");
    // Otherwise the moved frames are left out, or blur the picture.
    assert!(left < error(&unaligned.picture, &clean, interior) / 2.5);
}

#[test]
fn the_sharpest_frame_is_kept_and_rather_one_of_the_middle() {
    let scene = texture(4, 0);
    let sharp: Vec<_> = (0..5).map(|k| plain(&scene, 3.0, 400 + k)).collect();
    // Blur of a movement: the average of five pixels of a row.
    let blurred: Vec<_> = sharp
        .iter()
        .map(|still| {
            let mut blurred = still.clone();
            for y in 0..H {
                for x in 0..W {
                    for c in 0..3 {
                        let sum: u32 = (x as i32 - 2..=x as i32 + 2)
                            .map(|x| x.clamp(0, W as i32 - 1) as usize)
                            .map(|x| u32::from(still.rgba[(y * W + x) * 4 + c]))
                            .sum();
                        blurred.rgba[(y * W + x) * 4 + c] = (sum / 5) as u8;
                    }
                }
            }
            blurred
        })
        .collect();
    let mut mixed = blurred;
    mixed[0] = sharp[0].clone();
    assert_eq!(merge(&mixed, Options::default()).unwrap().reference, 0);
    assert_eq!(merge(&sharp, Options::default()).unwrap().reference, 2);
}

#[test]
fn repeated_frames_and_a_single_one_come_back_as_they_are() {
    let one = plain(&texture(5, 0), 5.0, 500);
    for count in [1, 3] {
        let merged = merge(&vec![one.clone(); count], Options::default()).unwrap();
        assert_eq!(merged.frames, 1.0);
        assert_eq!(merged.picture, one);
    }
    let small = Still {
        width: 2,
        height: 2,
        rgba: vec![0; 16],
    };
    assert!(merge(&[one, small], Options::default()).is_err());
    assert!(merge(&[], Options::default()).is_err());
}
