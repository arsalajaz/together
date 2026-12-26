//! Pixel formats of Windows' capture APIs to the planes that the encoder takes. On the
//! processor, for now: 1.5 ms for 1080p and 5 ms for 1440p scaled to it, in a release build on
//! an Apple M4.

use crate::I420;
use vibe_render::{Colour, Matrix};

/// Rows of blue, green, red and unused bytes.
#[derive(Clone, Copy)]
pub struct Bgra<'a> {
    pub data: &'a [u8],
    pub stride: usize,
    pub width: usize,
    pub height: usize,
}

/// Where a target pixel lies between two source pixels, in 256ths.
struct Step {
    index: usize,
    next: usize,
    weight: u32,
}

fn steps(source: usize, target: usize) -> Vec<Step> {
    let scale = source as f64 / target as f64;
    (0..target)
        .map(|i| {
            // Centre on centre, so that nothing shifts.
            let at = ((i as f64 + 0.5) * scale - 0.5).clamp(0.0, (source - 1) as f64);
            Step {
                index: at as usize,
                next: (at as usize + 1).min(source - 1),
                weight: (at.fract() * 256.0) as u32,
            }
        })
        .collect()
}

/// Scales with linear interpolation and converts to BT.709, limited range. The target's sides
/// must be even. Nothing is returned when the source has less data than it claims.
pub fn bgra_to_i420(source: Bgra<'_>, (width, height): (u32, u32)) -> Option<I420> {
    let (w, h) = (width as usize, height as usize);
    let enough = source.stride * source.height.checked_sub(1)? + source.width * 4;
    if source.width == 0 || w < 2 || h < 2 || source.data.len() < enough {
        return None;
    }
    let mut out = I420::new(width, height);
    out.colour = Colour {
        matrix: Matrix::Bt709,
        full_range: false,
    };
    let (columns, rows) = (steps(source.width, w), steps(source.height, h));
    let same_size = (source.width, source.height) == (w, h);
    let mut lines = [vec![0; w * 4], vec![0; w * 4]];
    for pair in 0..h / 2 {
        for (line, row) in lines.iter_mut().zip(&rows[pair * 2..]) {
            let of = |y: usize| &source.data[y * source.stride..][..source.width * 4];
            if same_size {
                line.copy_from_slice(of(row.index));
                continue;
            }
            let (above, below) = (of(row.index), of(row.next));
            for (pixel, column) in line.as_chunks_mut::<4>().0.iter_mut().zip(&columns) {
                for (channel, value) in pixel.iter_mut().enumerate().take(3) {
                    let mix = |row: &[u8]| {
                        u32::from(row[column.index * 4 + channel]) * (256 - column.weight)
                            + u32::from(row[column.next * 4 + channel]) * column.weight
                    };
                    let both = mix(above) * (256 - row.weight) + mix(below) * row.weight;
                    *value = (both >> 16) as u8;
                }
            }
        }
        for (i, line) in lines.iter().enumerate() {
            let luma = &mut out.y[(pair * 2 + i) * w..][..w];
            for (y, pixel) in luma.iter_mut().zip(line.as_chunks::<4>().0) {
                let [b, g, r] = [pixel[0], pixel[1], pixel[2]].map(i32::from);
                // 0.2126, 0.7152 and 0.0722 of 219/255, in 65536ths.
                *y = ((11_966 * r + 40_254 * g + 4_064 * b + (16 << 16) + 32_768) >> 16) as u8;
            }
        }
        let (u, v) = (
            &mut out.u[pair * (w / 2)..][..w / 2],
            &mut out.v[pair * (w / 2)..][..w / 2],
        );
        let squares = lines[0]
            .as_chunks::<8>()
            .0
            .iter()
            .zip(lines[1].as_chunks::<8>().0);
        for ((u, v), (above, below)) in u.iter_mut().zip(v).zip(squares) {
            let sum = |channel: usize| {
                let of = |line: &[u8]| i32::from(line[channel]) + i32::from(line[channel + 4]);
                of(above) + of(below)
            };
            let (b, g, r) = (sum(0), sum(1), sum(2));
            // Four pixels at once, so in 262144ths.
            let half = (128 << 18) + (1 << 17);
            *u = ((-6_596 * r - 22_189 * g + 28_785 * b + half) >> 18).clamp(0, 255) as u8;
            *v = ((28_785 * r - 26_145 * g - 2_640 * b + half) >> 18).clamp(0, 255) as u8;
        }
    }
    Some(out)
}

/// Luma, then chroma pairs, both with rows of `stride` bytes: what cameras deliver.
pub fn nv12_to_i420(data: &[u8], stride: usize, (width, height): (u32, u32)) -> Option<I420> {
    let (w, h) = (width as usize, height as usize);
    let half = (w.div_ceil(2), h.div_ceil(2));
    if stride < w || w == 0 || h == 0 || data.len() < stride * (h + half.1 - 1) + half.0 * 2 {
        return None;
    }
    let mut out = I420::new(width, height);
    for (target, source) in out.y.chunks_exact_mut(w).zip(data.chunks(stride)) {
        target.copy_from_slice(&source[..w]);
    }
    let rows = out
        .u
        .chunks_exact_mut(half.0)
        .zip(out.v.chunks_exact_mut(half.0));
    for ((u, v), source) in rows.zip(data[stride * h..].chunks(stride)) {
        for ((u, v), pair) in u.iter_mut().zip(v).zip(source.as_chunks::<2>().0) {
            (*u, *v) = (pair[0], pair[1]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(width: usize, height: usize, bgra: [u8; 4], padding: usize) -> Vec<u8> {
        let mut row: Vec<u8> = bgra.repeat(width);
        row.resize(width * 4 + padding, 77); // Never part of the picture.
        row.repeat(height)
    }

    #[test]
    fn known_colours_come_out_right() {
        // BT.709 limited range, from the standard's formula.
        for (bgra, yuv) in [
            ([0, 0, 0, 0], [16, 128, 128]),
            ([255, 255, 255, 0], [235, 128, 128]),
            ([0, 0, 255, 0], [63, 102, 240]),
            ([0, 255, 0, 0], [173, 42, 26]),
            ([255, 0, 0, 0], [32, 240, 118]),
        ] {
            let data = plain(6, 4, bgra, 12);
            let source = Bgra {
                data: &data,
                stride: 36,
                width: 6,
                height: 4,
            };
            for size in [(6, 4), (4, 2)] {
                let out = bgra_to_i420(source, size).expect("converts");
                for (plane, value) in [&out.y, &out.u, &out.v].into_iter().zip(yuv) {
                    assert!(
                        plane.iter().all(|got| got.abs_diff(value) <= 1),
                        "{bgra:?} at {size:?}: {plane:?}, not {value}"
                    );
                }
            }
        }
    }

    #[test]
    fn scaling_keeps_edges_in_place() {
        // The left half black, the right half white.
        let row: Vec<u8> = (0..16)
            .flat_map(|x| [if x < 8 { 0 } else { 255 }; 4])
            .collect();
        let data = row.repeat(8);
        let source = Bgra {
            data: &data,
            stride: 64,
            width: 16,
            height: 8,
        };
        let out = bgra_to_i420(source, (8, 4)).expect("converts");
        for row in out.y.chunks(8) {
            assert_eq!(row, [16, 16, 16, 16, 235, 235, 235, 235]);
        }
    }

    #[test]
    fn too_little_data_is_refused() {
        let data = vec![0; 100];
        let source = Bgra {
            data: &data,
            stride: 64,
            width: 16,
            height: 8,
        };
        assert!(bgra_to_i420(source, (16, 8)).is_none());
        assert!(nv12_to_i420(&data, 16, (16, 8)).is_none());
        assert!(nv12_to_i420(&data, 8, (16, 2)).is_none());
    }

    #[test]
    fn camera_frames_lose_their_padding() {
        // 4x2 with rows of 6 bytes.
        let data = [
            1, 2, 3, 4, 0, 0, //
            5, 6, 7, 8, 0, 0, //
            10, 20, 11, 21,
        ];
        let out = nv12_to_i420(&data, 6, (4, 2)).expect("converts");
        assert_eq!(out.y, [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!((out.u, out.v), (vec![10, 11], vec![20, 21]));
    }

    #[test]
    #[ignore = "a measurement, for release builds"]
    #[allow(clippy::print_stdout)]
    fn how_long_a_frame_takes() {
        for (width, height, target) in [(1920, 1080, (1920, 1080)), (2560, 1440, (1920, 1080))] {
            let data = plain(width, height, [10, 100, 200, 0], 0);
            let source = Bgra {
                data: &data,
                stride: width * 4,
                width,
                height,
            };
            let started = std::time::Instant::now();
            for _ in 0..60 {
                std::hint::black_box(bgra_to_i420(source, target));
            }
            println!("{width}x{height}: {:?} per frame", started.elapsed() / 60);
        }
    }
}
