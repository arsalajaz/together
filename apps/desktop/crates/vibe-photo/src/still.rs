//! One picture in memory, as red, green, blue and alpha.

use crate::{MAX_SIDE, PhotoError};
use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::{DynamicImage, ExtendedColorType, ImageDecoder, Limits, RgbImage};
use std::io::Cursor;
use vibe_render::{Colour, Frame, Matrix, Picture, Planes};

/// Visually lossless: about 0.2 to 0.5 MB for a 720p camera.
const QUALITY: u8 = 92;

/// Tightly packed, four bytes for each pixel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Still {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Still {
    /// A frame as the camera gave it: at its own size, and not mirrored.
    pub fn from_frame(frame: &dyn Frame) -> Option<Self> {
        let mut still = None;
        frame.with_picture(&mut |picture| still = convert(&picture));
        still
    }

    /// The whole picture, not larger than this. Every new pixel is the average of those that it
    /// stands for. A picture that fits already stays as it is.
    pub fn fit_within(&self, (width, height): (u32, u32)) -> Self {
        let scale = f64::from(width) / f64::from(self.width);
        let scale = scale.min(f64::from(height) / f64::from(self.height));
        if scale >= 1.0 {
            return self.clone();
        }
        let side = |length: u32| ((f64::from(length) * scale).round() as u32).max(1);
        let (width, height) = (side(self.width), side(self.height));
        let row = self.width as usize * 4;
        // From where to where in the old picture, of `count` pixels, never nothing.
        let part = |index: u32, count: u32, of: u32| {
            let at = |index: u32| (u64::from(index) * u64::from(of) / u64::from(count)) as usize;
            at(index)..at(index + 1).max(at(index) + 1)
        };
        let columns: Vec<_> = (0..width).map(|x| part(x, width, self.width)).collect();
        let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height {
            let rows = part(y, height, self.height);
            for columns in &columns {
                let mut sum = [0_u32; 4];
                for y in rows.clone() {
                    let line = &self.rgba[y * row..][columns.start * 4..columns.end * 4];
                    for pixel in line.as_chunks::<4>().0 {
                        for (sum, value) in sum.iter_mut().zip(pixel) {
                            *sum += u32::from(*value);
                        }
                    }
                }
                let count = (rows.len() * columns.len()) as u32;
                rgba.extend(sum.map(|sum| ((sum + count / 2) / count) as u8));
            }
        }
        Self {
            width,
            height,
            rgba,
        }
    }

    pub fn to_jpeg(&self) -> Result<Vec<u8>, PhotoError> {
        let rgb: Vec<u8> = self
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|[r, g, b, _]| [*r, *g, *b])
            .collect();
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, QUALITY)
            .encode(&rgb, self.width, self.height, ExtendedColorType::Rgb8)
            .map_err(|_| PhotoError::Encoding)?;
        Ok(jpeg)
    }

    /// Reads a photo that somebody else sent. Larger ones than anybody may send are refused
    /// before any memory is spent on them.
    pub fn from_jpeg(jpeg: &[u8]) -> Result<Self, PhotoError> {
        let refuse = |_| PhotoError::Decoding;
        let mut decoder = JpegDecoder::new(Cursor::new(jpeg)).map_err(refuse)?;
        let mut limits = Limits::default();
        limits.max_image_width = Some(MAX_SIDE);
        limits.max_image_height = Some(MAX_SIDE);
        decoder.set_limits(limits).map_err(refuse)?;
        let image = DynamicImage::from_decoder(decoder).map_err(refuse)?;
        let (width, height) = (image.width(), image.height());
        if width == 0 || height == 0 {
            return Err(PhotoError::Decoding);
        }
        let rgb: RgbImage = image.into_rgb8();
        let pixels = rgb.as_raw().as_chunks::<3>().0.iter();
        Ok(Self {
            width,
            height,
            rgba: pixels.flat_map(|[r, g, b]| [*r, *g, *b, 255]).collect(),
        })
    }
}

/// What the parts of a pixel add up to, in 0 to 255.
struct ToRgb {
    luma: f32,
    dark: f32,
    red: f32,
    green: [f32; 2],
    blue: f32,
}

impl ToRgb {
    fn new(colour: Colour) -> Self {
        let (kr, kb) = match colour.matrix {
            Matrix::Bt601 => (0.299, 0.114),
            Matrix::Bt709 => (0.2126, 0.0722),
        };
        let kg = 1.0 - kr - kb;
        let (luma, chroma, dark) = if colour.full_range {
            (1.0, 1.0, 0.0)
        } else {
            (255.0 / 219.0, 255.0 / 224.0, 16.0)
        };
        Self {
            luma,
            dark,
            red: chroma * 2.0 * (1.0 - kr),
            green: [
                chroma * -2.0 * kb * (1.0 - kb) / kg,
                chroma * -2.0 * kr * (1.0 - kr) / kg,
            ],
            blue: chroma * 2.0 * (1.0 - kb),
        }
    }
}

fn convert(picture: &Picture) -> Option<Still> {
    if !picture.is_complete() {
        return None;
    }
    let (width, height) = (picture.width as usize, picture.height as usize);
    let (half_width, half_height) = (width.div_ceil(2), height.div_ceil(2));
    let to_rgb = ToRgb::new(picture.colour);
    // One row of a colour plane: where it is, and how far one value is from the next.
    let row = |second: bool, y: usize| -> (&[u8], usize) {
        match &picture.planes {
            Planes::I420 { u, v, .. } => {
                let plane = if second { v } else { u };
                (&plane.data[y * plane.stride as usize..], 1)
            }
            Planes::Nv12 { uv, .. } => {
                let start = y * uv.stride as usize + usize::from(second);
                (&uv.data[start..], 2)
            }
        }
    };
    let (Planes::I420 { y: luma, .. } | Planes::Nv12 { y: luma, .. }) = &picture.planes;
    let mut rgba = Vec::with_capacity(width * height * 4);
    let mut chroma = [vec![0.0_f32; half_width], vec![0.0_f32; half_width]];
    for y in 0..height {
        // Colour has half the size, with its values between two rows and columns: three parts of
        // the nearer one and one of the other.
        let near = y / 2;
        let far = if y % 2 == 0 {
            near.saturating_sub(1)
        } else {
            (near + 1).min(half_height - 1)
        };
        for (second, line) in chroma.iter_mut().enumerate() {
            let (near, step) = row(second == 1, near);
            let (far, _) = row(second == 1, far);
            for (x, value) in line.iter_mut().enumerate() {
                let (near, far) = (near[x * step], far[x * step]);
                *value = 0.75 * f32::from(near) + 0.25 * f32::from(far) - 128.0;
            }
        }
        let line = &luma.data[y * luma.stride as usize..][..width];
        for (x, luma) in line.iter().enumerate() {
            let near = x / 2;
            let far = if x % 2 == 0 {
                near.saturating_sub(1)
            } else {
                (near + 1).min(half_width - 1)
            };
            let [u, v] = [0, 1].map(|k| 0.75 * chroma[k][near] + 0.25 * chroma[k][far]);
            let luma = (f32::from(*luma) - to_rgb.dark) * to_rgb.luma;
            let colour = [
                luma + to_rgb.red * v,
                luma + to_rgb.green[0] * u + to_rgb.green[1] * v,
                luma + to_rgb.blue * u,
            ];
            rgba.extend(colour.map(|c| c.round().clamp(0.0, 255.0) as u8));
            rgba.push(255);
        }
    }
    Some(Still {
        width: picture.width,
        height: picture.height,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use vibe_render::{Plane, Rotation};

    /// One colour all over, as planes of either kind.
    struct Flat {
        yuv: [u8; 3],
        colour: Colour,
        interleaved: bool,
        size: (u32, u32),
    }

    impl Frame for Flat {
        fn with_picture(&self, read: &mut dyn FnMut(Picture<'_>)) {
            let (width, height) = self.size;
            let (w, h) = (width.div_ceil(2), height.div_ceil(2));
            // Rows are longer than the picture, with something else at their ends.
            let plane = |values: &[u8], w: u32, h: u32| {
                let row = std::iter::repeat_n(values, w as usize).flatten().copied();
                let row: Vec<u8> = row.chain([0; 5]).collect();
                row.repeat(h as usize)
            };
            let [y, u, v] = self.yuv;
            let luma = plane(&[y], width, height);
            let (first, second, both) =
                (plane(&[u], w, h), plane(&[v], w, h), plane(&[u, v], w, h));
            let borrow = |data, stride| Plane { data, stride };
            let y = borrow(&luma, width + 5);
            read(Picture {
                width,
                height,
                planes: if self.interleaved {
                    Planes::Nv12 {
                        y,
                        uv: borrow(&both, w * 2 + 5),
                    }
                } else {
                    Planes::I420 {
                        y,
                        u: borrow(&first, w + 5),
                        v: borrow(&second, w + 5),
                    }
                },
                colour: self.colour,
                rotation: Rotation::None,
            });
        }
    }

    #[test]
    fn a_frame_keeps_its_colours_whatever_its_kind() {
        let expected = [200, 60, 40];
        let kinds = [
            (Matrix::Bt709, false, [92, 105, 190]),
            (Matrix::Bt601, true, [100, 94, 200]),
        ];
        for (matrix, full_range, yuv) in kinds {
            for interleaved in [false, true] {
                let frame = Flat {
                    yuv,
                    colour: Colour { matrix, full_range },
                    interleaved,
                    size: (7, 5),
                };
                let still = Still::from_frame(&frame).unwrap();
                assert_eq!((still.width, still.height), (7, 5));
                for [r, g, b, a] in still.rgba.as_chunks::<4>().0 {
                    let near = |a: u8, b: u8| a.abs_diff(b) <= 3;
                    assert!(
                        near(*r, expected[0]) && near(*g, expected[1]) && near(*b, expected[2]),
                        "{matrix:?} {interleaved}: {r},{g},{b}"
                    );
                    assert_eq!(*a, 255);
                }
            }
        }
    }

    #[test]
    fn a_smaller_one_is_whole_and_keeps_its_brightness() {
        // Thin lines, which a single look per pixel would lose or keep by chance.
        let line = [[255, 255, 255, 255], [0, 0, 0, 255]].concat();
        let still = Still {
            width: 640,
            height: 360,
            rgba: line.repeat(320 * 360),
        };
        let small = still.fit_within((200, 200));
        assert_eq!((small.width, small.height), (200, 113));
        assert_eq!(small.rgba.len(), 200 * 113 * 4);
        let sum: u64 = small
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| u64::from(p[0]))
            .sum();
        assert!((120..=135).contains(&(sum / (200 * 113))));
        assert_eq!(still.fit_within((640, 360)), still);
        assert_eq!(still.fit_within((2000, 2000)), still);
    }

    #[test]
    fn a_photo_survives_its_trip_as_a_jpeg() {
        let mut still = Still {
            width: 64,
            height: 48,
            rgba: Vec::new(),
        };
        for y in 0..48u8 {
            for x in 0..64u8 {
                still.rgba.extend([x * 3, y * 4, 90, 255]);
            }
        }
        let jpeg = still.to_jpeg().unwrap();
        assert!(jpeg.starts_with(&[0xff, 0xd8, 0xff]));
        let back = Still::from_jpeg(&jpeg).unwrap();
        assert_eq!((back.width, back.height), (64, 48));
        let worst = still
            .rgba
            .iter()
            .zip(&back.rgba)
            .map(|(a, b)| a.abs_diff(*b));
        assert!(worst.max().unwrap() <= 6);
    }

    #[test]
    fn what_is_no_photo_is_refused() {
        let still = Still {
            width: 32,
            height: 32,
            rgba: vec![120; 32 * 32 * 4],
        };
        let jpeg = still.to_jpeg().unwrap();
        assert!(Still::from_jpeg(b"<html>").is_err());
        assert!(Still::from_jpeg(&[]).is_err());
        assert!(Still::from_jpeg(&jpeg[..40]).is_err());
        // The same picture, claiming to be 65,535 pixels wide.
        let mut huge = jpeg.clone();
        let frame = huge.windows(2).position(|w| w == [0xff, 0xc0]).unwrap();
        huge[frame + 7..frame + 9].copy_from_slice(&[0xff, 0xff]);
        assert!(Still::from_jpeg(&huge).is_err());
    }
}
