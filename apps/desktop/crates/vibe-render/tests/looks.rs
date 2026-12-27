//! The looks of photos, on the real graphics card.

mod common;

use common::real_renderer;
use vibe_render::apply_looks;

const SIZE: (u32, u32) = (640, 360);
/// Small pictures are cleaned only a little: every pixel of them holds more detail.
const LARGE: (u32, u32) = (1280, 720);
/// The Monk Skin Tone scale, from light to dark.
const SKIN: [u32; 10] = [
    0xf6ede4, 0xf3e7db, 0xf7ead0, 0xeadaba, 0xd7bd96, 0xa07e56, 0x825c43, 0x604134, 0x3a312a,
    0x292420,
];
const OTHER: [u32; 3] = [0x2850c8, 0x3ca050, 0xc82832];
const PATCH: usize = 50;

fn colour(hex: u32, light: f32) -> [f32; 3] {
    [16, 8, 0].map(|shift| ((hex >> shift) & 0xff) as f32 * light)
}

fn corner(index: usize, row: usize) -> (usize, usize) {
    (20 + 60 * index, 40 + 90 * row)
}

/// Patches on grey: skin in the light, skin in the shade, and other colours.
fn picture(size: (u32, u32), noise: f32) -> Vec<u8> {
    let (width, height) = (size.0 as usize, size.1 as usize);
    let mut random = 1u32;
    let mut pixels = vec![[128.0_f32; 3]; width * height];
    let rows = [
        SKIN.map(|c| colour(c, 1.0)).to_vec(),
        SKIN.map(|c| colour(c, 0.6)).to_vec(),
        OTHER.map(|c| colour(c, 1.0)).to_vec(),
    ];
    for (row, patches) in rows.iter().enumerate() {
        for (index, patch) in patches.iter().enumerate() {
            let (left, top) = corner(index, row);
            for y in top..top + PATCH {
                pixels[y * width + left..][..PATCH].fill(*patch);
            }
        }
    }
    let grain = pixels.iter().flat_map(|pixel| {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let grain = ((random >> 16) as f32 / 65_535.0 - 0.5) * noise;
        let [r, g, b] = pixel.map(|c| (c + grain).round().clamp(0.0, 255.0) as u8);
        [r, g, b, 255]
    });
    grain.collect()
}

/// The average colour in the middle of a patch.
fn seen(pixels: &[u8], (left, top): (usize, usize)) -> [f32; 3] {
    let mut sum = [0.0; 3];
    let inside = 10..PATCH - 10;
    for y in inside.clone() {
        for x in inside.clone() {
            let at = ((top + y) * SIZE.0 as usize + left + x) * 4;
            for (sum, value) in sum.iter_mut().zip(&pixels[at..at + 3]) {
                *sum += f32::from(*value);
            }
        }
    }
    sum.map(|sum| sum / inside.len().pow(2) as f32)
}

/// Brightness, and how far a colour is from grey in two directions.
fn parts([r, g, b]: [f32; 3]) -> [f32; 3] {
    let y = 0.299 * r + 0.587 * g + 0.114 * b;
    [y, (b - y) * 0.564, (r - y) * 0.713]
}

fn strength(colour: [f32; 3]) -> f32 {
    let [_, cb, cr] = parts(colour);
    cb.hypot(cr)
}

#[test]
fn skin_of_every_tone_stays_as_it_is_and_other_colours_get_livelier() {
    if real_renderer().is_none() {
        return;
    }
    let photo = picture(SIZE, 0.0);
    let looks = apply_looks(SIZE, &photo).expect("a graphics card");
    for (name, look) in [("enhanced", &looks.enhanced), ("smooth", &looks.smooth)] {
        assert_eq!(look.len(), photo.len());
        for row in 0..2 {
            for index in 0..SKIN.len() {
                let at = corner(index, row);
                let (before, after) = (parts(seen(&photo, at)), parts(seen(look, at)));
                let most = before.iter().zip(after).map(|(a, b)| (a - b).abs());
                let most = most.fold(0.0, f32::max);
                assert!(
                    most <= 1.0,
                    "{name}: tone {index} in row {row} moved by {most}"
                );
            }
        }
        for index in 0..OTHER.len() {
            let at = corner(index, 2);
            let (before, after) = (strength(seen(&photo, at)), strength(seen(look, at)));
            assert!(after > before * 1.05, "{name}: {before} became {after}");
        }
    }
}

#[test]
fn noise_goes_and_edges_stay() {
    if real_renderer().is_none() {
        return;
    }
    let photo = picture(LARGE, 14.0);
    let looks = apply_looks(LARGE, &photo).expect("a graphics card");
    let (left, top) = corner(5, 0);
    let brightness = |pixels: &[u8], x: usize, y: usize| {
        let at = (y * LARGE.0 as usize + x) * 4;
        parts([0, 1, 2].map(|c| f32::from(pixels[at + c])))[0]
    };
    // How much neighbours differ within a patch, which is one colour.
    let grain = |pixels: &[u8]| {
        let mut sum = 0.0;
        for y in top + 10..top + 40 {
            for x in left + 10..left + 40 {
                sum += (brightness(pixels, x, y) - brightness(pixels, x + 1, y)).abs();
            }
        }
        sum / 900.0
    };
    let edge = |pixels: &[u8]| {
        let rows = top + 10..top + 40;
        let step = |y| brightness(pixels, left - 3, y) - brightness(pixels, left + 3, y);
        rows.map(step).sum::<f32>().abs() / 30.0
    };
    let (before, after) = (grain(&photo), grain(&looks.enhanced));
    assert!(after < before * 0.6, "grain of {before} became {after}");
    let smooth = grain(&looks.smooth);
    assert!(
        smooth < after * 0.8,
        "softer skin has {smooth} instead of {after}"
    );
    for look in [&looks.enhanced, &looks.smooth] {
        let (before, after) = (edge(&photo), edge(look));
        assert!(after > before * 0.85, "an edge of {before} became {after}");
    }
}

#[test]
fn a_dim_picture_gets_brighter_and_a_bright_one_does_not() {
    if real_renderer().is_none() {
        return;
    }
    let grey = |level: u8| [level, level, level, 255].repeat((SIZE.0 * SIZE.1) as usize);
    let middle = |pixels: &[u8]| seen(pixels, (300, 150))[1];
    let dim = apply_looks(SIZE, &grey(40)).expect("a graphics card");
    assert!(middle(&dim.enhanced) > 50.0, "{}", middle(&dim.enhanced));
    let bright = apply_looks(SIZE, &grey(128)).expect("a graphics card");
    assert!((middle(&bright.enhanced) - 128.0).abs() < 1.5);
}

#[test]
fn what_is_no_picture_is_refused() {
    assert!(apply_looks(SIZE, &[0; 40]).is_err());
    assert!(apply_looks((0, 10), &[]).is_err());
}
