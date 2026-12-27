//! A moving test picture that carries its own frame number, and a tone. They stand in for real
//! devices in development and tests, and let a receiver prove that it really got new frames.

use crate::frame::{I420, VideoFrame};
use crate::{CaptureError, Reshaping, Screen};
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use vibe_render::{Colour, Matrix, Picture, Planes};

/// Bits of the frame number, as black and white blocks along the bottom edge.
const BITS: u32 = 16;
const BLACK: u8 = 16;
const WHITE: u8 = 235;

/// The top left eighth of the picture always has this colour (red, green, blue), so that a
/// receiver can tell whether colours survive the trip.
pub const PATCH: [u8; 3] = [200, 60, 40];

/// Colour bars that scroll sideways. Each row is copied out of a wider picture made once, so
/// drawing costs about as much as copying a frame.
pub struct Pattern {
    width: u32,
    height: u32,
    /// Two periods of a luma row, and one that is brighter: a checkerboard needs both.
    rows: [Vec<u8>; 2],
    chroma: [Vec<u8>; 2],
    colour: Colour,
    /// Pictures that were handed out. Reused once nobody holds them any more.
    pool: Vec<Arc<I420>>,
}

impl Pattern {
    /// `hue` shifts the colours, to tell two people's pictures apart.
    pub fn new(width: u32, height: u32, hue: u32) -> Self {
        // Y, U, V of muted bars.
        const BARS: [(u8, u8, u8); 8] = [
            (170, 128, 128),
            (150, 90, 142),
            (130, 156, 92),
            (120, 100, 100),
            (110, 160, 160),
            (100, 108, 180),
            (80, 180, 120),
            (60, 128, 128),
        ];
        let bar = |x: u32| {
            let index = (x % width) * BARS.len() as u32 / width + hue;
            BARS[index as usize % BARS.len()]
        };
        let fine = |x: u32| if (x / 8).is_multiple_of(2) { 0 } else { 14 };
        let luma = |lift: u8| (0..width * 2).map(|x| bar(x).0 + fine(x) + lift).collect();
        let half = width.div_ceil(2);
        Self {
            width,
            height,
            rows: [luma(0), luma(24)],
            chroma: [
                (0..half * 2).map(|x| bar(x * 2).1).collect(),
                (0..half * 2).map(|x| bar(x * 2).2).collect(),
            ],
            colour: Colour {
                matrix: Matrix::Bt709,
                full_range: false,
            },
            pool: Vec::new(),
        }
    }

    pub fn draw(&mut self, number: u64) -> Arc<I420> {
        let free = self
            .pool
            .iter()
            .position(|picture| Arc::strong_count(picture) == 1);
        let mut picture = match free {
            Some(index) => self.pool.swap_remove(index),
            None => Arc::new(I420::new(self.width, self.height)),
        };
        if let Some(planes) = Arc::get_mut(&mut picture) {
            self.paint(planes, number);
        }
        self.pool.push(picture.clone());
        picture
    }

    fn paint(&self, picture: &mut I420, number: u64) {
        let (width, half) = (self.width as usize, self.width.div_ceil(2) as usize);
        // One bar's width in about two seconds, in even steps so that chroma keeps up.
        let shift = (number * 4) as usize % width;
        picture.colour = self.colour;
        for (y, row) in picture.y.chunks_exact_mut(width).enumerate() {
            let source = &self.rows[(y / 60) % 2];
            row.copy_from_slice(&source[shift..shift + width]);
        }
        for (plane, source) in [
            (&mut picture.u, &self.chroma[0]),
            (&mut picture.v, &self.chroma[1]),
        ] {
            for row in plane.chunks_exact_mut(half) {
                row.copy_from_slice(&source[shift / 2..shift / 2 + half]);
            }
        }
        let block = width / BITS as usize;
        let top = self.height as usize - self.height as usize / 12;
        for row in picture.y[top * width..].chunks_exact_mut(width) {
            for bit in 0..BITS as usize {
                let on = number >> bit & 1 == 1;
                row[bit * block..(bit + 1) * block].fill(if on { WHITE } else { BLACK });
            }
        }
        for plane in [&mut picture.u, &mut picture.v] {
            plane[top.div_ceil(2) * half..].fill(128);
        }
        let [luma, u, v] = limited_range(PATCH, self.colour.matrix);
        for (plane, stride, rows, value) in [
            (&mut picture.y, width, self.height / 8, luma),
            (&mut picture.u, half, self.height / 16, u),
            (&mut picture.v, half, self.height / 16, v),
        ] {
            for row in plane.chunks_exact_mut(stride).take(rows as usize) {
                row[..stride / 8].fill(value);
            }
        }
    }
}

fn limited_range(rgb: [u8; 3], matrix: Matrix) -> [u8; 3] {
    let (kr, kb) = match matrix {
        Matrix::Bt601 => (0.299, 0.114),
        Matrix::Bt709 => (0.2126, 0.0722),
    };
    let [red, green, blue] = rgb.map(|c| f32::from(c) / 255.0);
    let luma = kr * red + (1.0 - kr - kb) * green + kb * blue;
    let u = (blue - luma) / (2.0 * (1.0 - kb));
    let v = (red - luma) / (2.0 * (1.0 - kr));
    [16.0 + 219.0 * luma, 128.0 + 224.0 * u, 128.0 + 224.0 * v].map(|c| c.round() as u8)
}

/// The frame number a picture shows (modulo 65536), at any size. `None` when the blocks are not
/// clearly black or white: a different picture, or one that was damaged.
pub fn read_number(picture: &Picture) -> Option<u64> {
    let (Planes::I420 { y, .. } | Planes::Nv12 { y, .. }) = &picture.planes;
    let row = picture.height - picture.height / 24 - 1;
    let block = picture.width as f32 / BITS as f32;
    (0..BITS).try_fold(0, |number, bit| {
        let x = (block * (bit as f32 + 0.5)) as u32;
        match y.data.get((row * y.stride + x) as usize)? {
            0..=70 => Some(number),
            180.. => Some(number | 1 << bit),
            _ => None,
        }
    })
}

/// Hands out pictures at a steady rate on its own thread. Dropping it stops the thread.
pub struct SyntheticVideo {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl SyntheticVideo {
    pub fn start(
        (width, height, fps): (u32, u32, u32),
        hue: u32,
        mut on_frame: impl FnMut(u64, VideoFrame) + Send + 'static,
    ) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::Builder::new()
            .name("vibe-synthetic".into())
            .spawn({
                let stop = stop.clone();
                move || {
                    let mut pattern = Pattern::new(width, height, hue);
                    let started = Instant::now();
                    for number in 0u64.. {
                        // Counted from the start, so that small delays never add up.
                        let due = Duration::from_nanos(number * 1_000_000_000 / u64::from(fps));
                        std::thread::sleep(due.saturating_sub(started.elapsed()));
                        if stop.load(Ordering::Relaxed) {
                            return;
                        }
                        let picture = pattern.draw(number);
                        on_frame(number, VideoFrame::from_planes(picture, Instant::now()));
                    }
                }
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for SyntheticVideo {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A test picture that can be reshaped while it runs, like a real screen.
pub struct SyntheticScreen {
    hue: u32,
    on_frame: Arc<dyn Fn(VideoFrame) + Send + Sync>,
    running: Option<SyntheticVideo>,
}

impl SyntheticScreen {
    pub fn start(
        format: (u32, u32, u32),
        hue: u32,
        on_frame: impl Fn(VideoFrame) + Send + Sync + 'static,
    ) -> Result<Self, CaptureError> {
        let mut screen = Self {
            hue,
            on_frame: Arc::new(on_frame),
            running: None,
        };
        screen.run(format)?;
        Ok(screen)
    }

    fn run(&mut self, format: (u32, u32, u32)) -> Result<(), CaptureError> {
        let on_frame = self.on_frame.clone();
        let next = SyntheticVideo::start(format, self.hue, move |_, frame| on_frame(frame))
            .map_err(|error| CaptureError::System(error.kind().to_string()))?;
        self.running = Some(next);
        Ok(())
    }
}

impl Screen for SyntheticScreen {
    fn reshape(&mut self, max_size: (u32, u32), fps: u32) -> Reshaping {
        let result = self.run((max_size.0, max_size.1, fps));
        Box::pin(std::future::ready(result))
    }
}

/// A steady sine wave, 48 kHz.
pub struct Tone {
    frequency: f32,
    position: Mutex<u64>,
}

impl Tone {
    pub fn new(frequency: f32) -> Self {
        Self {
            frequency,
            position: Mutex::new(0),
        }
    }

    /// Fills interleaved samples with the next part of the wave, at a quarter of full volume.
    pub fn fill(&self, samples: &mut [i16], channels: usize) {
        let mut position = self.position.lock();
        for frame in samples.chunks_mut(channels) {
            let turns = *position as f64 * f64::from(self.frequency) / 48_000.0;
            let value = (turns.fract() * std::f64::consts::TAU).sin() * 8_192.0;
            frame.fill(value as i16);
            *position += 1;
        }
    }
}

/// How strong one frequency is in mono 48 kHz samples: 1.0 is a pure tone of full volume.
/// (The Goertzel algorithm: one bin of a Fourier transform.)
pub fn strength(samples: &[i16], frequency: f32) -> f32 {
    let step = std::f64::consts::TAU * f64::from(frequency) / 48_000.0;
    let (mut before, mut last) = (0.0, 0.0);
    for sample in samples {
        let next = f64::from(*sample) / 32_768.0 + 2.0 * step.cos() * last - before;
        before = last;
        last = next;
    }
    let power = last * last + before * before - 2.0 * step.cos() * last * before;
    (power.max(0.0).sqrt() * 2.0 / samples.len().max(1) as f64) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use vibe_render::Frame;

    fn number_of(frame: &VideoFrame) -> Option<u64> {
        let mut number = None;
        frame.with_picture(&mut |picture| number = read_number(&picture));
        number
    }

    #[test]
    fn a_picture_carries_its_number_at_any_size() {
        for (width, height) in [(1920, 1080), (1280, 720), (640, 360), (320, 180)] {
            let mut pattern = Pattern::new(width, height, 0);
            for number in [0, 1, 77, 4_242, 65_535] {
                let frame = VideoFrame::from_planes(pattern.draw(number), Instant::now());
                assert_eq!(number_of(&frame), Some(number), "{width}x{height}");
            }
        }
    }

    #[test]
    fn another_picture_has_no_number() {
        let mut planes = I420::new(320, 180);
        planes.y.fill(120);
        let frame = VideoFrame::from_planes(Arc::new(planes), Instant::now());
        assert_eq!(number_of(&frame), None);
    }

    #[test]
    fn pictures_are_reused_but_never_while_somebody_holds_them() {
        let mut pattern = Pattern::new(64, 48, 0);
        let first = pattern.draw(1);
        let held = pattern.draw(2);
        drop(first);
        for number in 3..50 {
            pattern.draw(number);
        }
        assert_eq!(pattern.pool.len(), 2);
        let frame = VideoFrame::from_planes(held, Instant::now());
        assert_eq!(number_of(&frame), Some(2));
    }

    #[test]
    fn a_tone_is_found_at_its_own_frequency_only() {
        let mut samples = vec![0; 9_600];
        Tone::new(440.0).fill(&mut samples, 1);
        assert!((strength(&samples, 440.0) - 0.25).abs() < 0.01);
        assert!(strength(&samples, 1_000.0) < 0.01);
    }
}
