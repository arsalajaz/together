//! Known pictures, and what came out of the graphics card.
#![allow(dead_code)] // Each test file uses its own part.

use std::io::Write as _;
use std::sync::mpsc;
use vibe_render::{
    Colour, Fit, Frame, Matrix, Output, OutputKind, Picture, Plane, Planes, Renderer, Rotation,
    Update, VideoStream, View,
};

/// For what only a real graphics card does. `None`, and why, on a computer without one, such as
/// those of GitHub with Windows.
pub fn real_renderer() -> Option<Renderer> {
    let renderer = Renderer::new().expect("a graphics device");
    if renderer.is_real() {
        return Some(renderer);
    }
    // Not with `eprintln!`: nobody sees what a test prints that passes.
    let name = renderer.description();
    let _ = writeln!(
        std::io::stderr(),
        "SKIPPED: only {name}, no real graphics card"
    );
    None
}

pub fn picture(stream: &VideoStream) -> Output {
    match stream.take() {
        Some(Update::Picture(output)) => output,
        other => panic!("expected a picture, got {other:?}"),
    }
}

/// A picture whose four quarters have different colours.
pub struct Quarters {
    pub size: (u32, u32),
    /// Extra bytes at the end of every row, filled with a value that would be visible.
    pub padding: u32,
    pub nv12: bool,
    pub colour: Colour,
    pub rotation: Rotation,
}

pub const RED: [f32; 3] = [1.0, 0.0, 0.0];
pub const GREEN: [f32; 3] = [0.0, 1.0, 0.0];
pub const BLUE: [f32; 3] = [0.0, 0.0, 1.0];
pub const WHITE: [f32; 3] = [1.0, 1.0, 1.0];

fn encode(rgb: [f32; 3], colour: Colour) -> [u8; 3] {
    let (kr, kb) = match colour.matrix {
        Matrix::Bt601 => (0.299, 0.114),
        Matrix::Bt709 => (0.2126, 0.0722),
    };
    let y = kr * rgb[0] + (1.0 - kr - kb) * rgb[1] + kb * rgb[2];
    let u = (rgb[2] - y) / (2.0 * (1.0 - kb));
    let v = (rgb[0] - y) / (2.0 * (1.0 - kr));
    let (ys, cs, yo) = if colour.full_range {
        (255.0, 255.0, 0.0)
    } else {
        (219.0, 224.0, 16.0)
    };
    [y * ys + yo, u * cs + 128.0, v * cs + 128.0].map(|x| x.round().clamp(0.0, 255.0) as u8)
}

impl Frame for Quarters {
    fn with_picture(&self, read: &mut dyn FnMut(Picture<'_>)) {
        let (width, height) = self.size;
        let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
        let at = |x: u32, y: u32, w: u32, h: u32| {
            let rgb = match (x < w / 2, y < h / 2) {
                (true, true) => RED,
                (false, true) => GREEN,
                (true, false) => BLUE,
                (false, false) => WHITE,
            };
            encode(rgb, self.colour)
        };
        let plane = |w: u32, h: u32, channels: &[usize]| {
            let mut data = Vec::new();
            for y in 0..h {
                for x in 0..w {
                    data.extend(channels.iter().map(|c| at(x, y, w, h)[*c]));
                }
                data.extend(std::iter::repeat_n(255u8, self.padding as usize));
            }
            (data, w * channels.len() as u32 + self.padding)
        };
        let y = plane(width, height, &[0]);
        let (u, v, uv) = (
            plane(cw, ch, &[1]),
            plane(cw, ch, &[2]),
            plane(cw, ch, &[1, 2]),
        );
        let lend = |(data, stride): &(Vec<u8>, u32)| -> (Vec<u8>, u32) { (data.clone(), *stride) };
        let (y, u, v, uv) = (lend(&y), lend(&u), lend(&v), lend(&uv));
        fn view(p: &(Vec<u8>, u32)) -> Plane<'_> {
            Plane {
                data: &p.0,
                stride: p.1,
            }
        }
        let planes = if self.nv12 {
            Planes::Nv12 {
                y: view(&y),
                uv: view(&uv),
            }
        } else {
            Planes::I420 {
                y: view(&y),
                u: view(&u),
                v: view(&v),
            }
        };
        let (colour, rotation) = (self.colour, self.rotation);
        read(Picture {
            width,
            height,
            planes,
            colour,
            rotation,
        });
    }

    fn rotation(&self) -> Rotation {
        self.rotation
    }
}

pub fn quarters(size: (u32, u32)) -> Quarters {
    Quarters {
        size,
        padding: 0,
        nv12: false,
        colour: Colour::default(),
        rotation: Rotation::None,
    }
}

pub struct Drawn {
    pub size: (u32, u32),
    pub rgb: Vec<[u8; 3]>,
}

impl Drawn {
    /// The centre of each quarter: top left, top right, bottom left, bottom right.
    pub fn quarters(&self) -> [[u8; 3]; 4] {
        let (w, h) = self.size;
        [(1, 1), (3, 1), (1, 3), (3, 3)]
            .map(|(x, y)| self.rgb[(y * h / 4 * w + x * w / 4) as usize])
    }
}

#[track_caller]
pub fn assert_colours(drawn: &Drawn, expected: [[f32; 3]; 4]) {
    for (got, want) in drawn.quarters().iter().zip(expected) {
        for (got, want) in got.iter().zip(want) {
            let off = (f32::from(*got) - want * 255.0).abs();
            assert!(off <= 4.0, "{:?} instead of {expected:?}", drawn.quarters());
        }
    }
}

pub fn read(output: &Output) -> Drawn {
    match output {
        Output::Copied(pixels) => Drawn {
            size: (pixels.width, pixels.height),
            rgb: pixels.bgra.chunks(4).map(|p| [p[2], p[1], p[0]]).collect(),
        },
        #[cfg(target_os = "macos")]
        Output::Shared(buffer) => read_shared(buffer),
    }
}

/// Reads the surface back exactly as GPUI's shader does.
#[cfg(target_os = "macos")]
fn read_shared(buffer: &vibe_render::PixelBuffer) -> Drawn {
    use objc2_core_video::{
        CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane,
        CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
    };
    let (w, h) = buffer.size();
    let raw = buffer.get();
    let flags = CVPixelBufferLockFlags::ReadOnly;
    let mut rgb = Vec::new();
    // SAFETY: the buffer is locked while its two planes are read within their bounds.
    unsafe {
        assert_eq!(CVPixelBufferLockBaseAddress(raw, flags), 0);
        let plane = |i| {
            let base = CVPixelBufferGetBaseAddressOfPlane(raw, i).cast::<u8>();
            (base, CVPixelBufferGetBytesPerRowOfPlane(raw, i))
        };
        let ((luma, luma_row), (chroma, chroma_row)) = (plane(0), plane(1));
        for y in 0..h as usize {
            for x in 0..w as usize {
                let get = |p: *mut u8, at| f32::from(*p.add(at)) / 255.0;
                let l = get(luma, y * luma_row + x);
                let cb = get(chroma, y / 2 * chroma_row + x / 2 * 2) - 0.5;
                let cr = get(chroma, y / 2 * chroma_row + x / 2 * 2 + 1) - 0.5;
                let out = [
                    l + 1.402 * cr,
                    l - 0.3441 * cb - 0.7141 * cr,
                    l + 1.772 * cb,
                ];
                rgb.push(out.map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8));
            }
        }
        CVPixelBufferUnlockBaseAddress(raw, flags);
    }
    Drawn { size: (w, h), rgb }
}

pub fn kinds() -> Vec<OutputKind> {
    let mut kinds = vec![OutputKind::Copied];
    if OutputKind::native() != OutputKind::Copied {
        kinds.push(OutputKind::native());
    }
    kinds
}

pub fn stream(renderer: &Renderer, kind: OutputKind) -> (VideoStream, mpsc::Receiver<()>) {
    let (tx, rx) = mpsc::channel();
    (
        renderer.stream(kind, move || {
            let _ = tx.send(());
        }),
        rx,
    )
}

pub fn view(width: u32, height: u32, fit: Fit) -> View {
    View {
        width,
        height,
        fit,
        mirror: false,
    }
}
