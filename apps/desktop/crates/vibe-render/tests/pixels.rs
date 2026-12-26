//! Draws known pictures on the real GPU and checks the pixels that come out.

use std::sync::mpsc;
use std::time::Duration;
use vibe_render::{
    Colour, Fit, Frame, Matrix, Output, OutputKind, Picture, Plane, Planes, Renderer, Rotation,
    Update, VideoStream, View,
};

fn picture(stream: &VideoStream) -> Output {
    match stream.take() {
        Some(Update::Picture(output)) => output,
        other => panic!("expected a picture, got {other:?}"),
    }
}

/// A picture whose four quarters have different colours.
struct Quarters {
    size: (u32, u32),
    /// Extra bytes at the end of every row, filled with a value that would be visible.
    padding: u32,
    nv12: bool,
    colour: Colour,
    rotation: Rotation,
}

const RED: [f32; 3] = [1.0, 0.0, 0.0];
const GREEN: [f32; 3] = [0.0, 1.0, 0.0];
const BLUE: [f32; 3] = [0.0, 0.0, 1.0];
const WHITE: [f32; 3] = [1.0, 1.0, 1.0];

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

fn quarters(size: (u32, u32)) -> Quarters {
    Quarters {
        size,
        padding: 0,
        nv12: false,
        colour: Colour::default(),
        rotation: Rotation::None,
    }
}

struct Drawn {
    size: (u32, u32),
    rgb: Vec<[u8; 3]>,
}

impl Drawn {
    /// The centre of each quarter: top left, top right, bottom left, bottom right.
    fn quarters(&self) -> [[u8; 3]; 4] {
        let (w, h) = self.size;
        [(1, 1), (3, 1), (1, 3), (3, 3)]
            .map(|(x, y)| self.rgb[(y * h / 4 * w + x * w / 4) as usize])
    }
}

#[track_caller]
fn assert_colours(drawn: &Drawn, expected: [[f32; 3]; 4]) {
    for (got, want) in drawn.quarters().iter().zip(expected) {
        for (got, want) in got.iter().zip(want) {
            let off = (f32::from(*got) - want * 255.0).abs();
            assert!(off <= 4.0, "{:?} instead of {expected:?}", drawn.quarters());
        }
    }
}

fn read(output: &Output) -> Drawn {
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

fn kinds() -> Vec<OutputKind> {
    let mut kinds = vec![OutputKind::Copied];
    if OutputKind::native() != OutputKind::Copied {
        kinds.push(OutputKind::native());
    }
    kinds
}

fn stream(renderer: &Renderer, kind: OutputKind) -> (VideoStream, mpsc::Receiver<()>) {
    let (tx, rx) = mpsc::channel();
    (
        renderer.stream(kind, move || {
            let _ = tx.send(());
        }),
        rx,
    )
}

fn draw(renderer: &Renderer, kind: OutputKind, frame: Quarters, view: View) -> Drawn {
    let (stream, ready) = stream(renderer, kind);
    stream.set_view(view);
    stream.push(Box::new(frame));
    ready
        .recv_timeout(Duration::from_secs(10))
        .expect("a picture");
    read(&picture(&stream))
}

fn view(width: u32, height: u32, fit: Fit) -> View {
    View {
        width,
        height,
        fit,
        mirror: false,
    }
}

#[test]
fn colours_survive_every_format_matrix_range_and_stride() {
    let renderer = Renderer::new().expect("a graphics device");
    for kind in kinds() {
        for nv12 in [false, true] {
            for matrix in [Matrix::Bt601, Matrix::Bt709] {
                for full_range in [false, true] {
                    let frame = Quarters {
                        padding: 22,
                        nv12,
                        colour: Colour { matrix, full_range },
                        ..quarters((128, 64))
                    };
                    let drawn = draw(&renderer, kind, frame, View::default());
                    assert_eq!(drawn.size, (128, 64));
                    assert_colours(&drawn, [RED, GREEN, BLUE, WHITE]);
                }
            }
        }
    }
}

#[test]
fn turning_mirroring_cropping_and_shrinking() {
    let renderer = Renderer::new().expect("a graphics device");
    for kind in kinds() {
        let turned = |rotation| Quarters {
            rotation,
            ..quarters((128, 64))
        };
        let any = View::default();
        let drawn = draw(&renderer, kind, turned(Rotation::Cw90), any);
        assert_eq!(drawn.size, (64, 128));
        assert_colours(&drawn, [BLUE, RED, WHITE, GREEN]);
        assert_colours(
            &draw(&renderer, kind, turned(Rotation::Cw180), any),
            [WHITE, BLUE, GREEN, RED],
        );
        assert_colours(
            &draw(&renderer, kind, turned(Rotation::Cw270), any),
            [GREEN, WHITE, RED, BLUE],
        );

        let mirrored = View {
            mirror: true,
            ..any
        };
        assert_colours(
            &draw(&renderer, kind, quarters((128, 64)), mirrored),
            [GREEN, RED, WHITE, BLUE],
        );

        let small = draw(
            &renderer,
            kind,
            quarters((1920, 1080)),
            view(300, 300, Fit::Contain),
        );
        assert_eq!(small.size, (300, 168));
        assert_colours(&small, [RED, GREEN, BLUE, WHITE]);
        let square = draw(
            &renderer,
            kind,
            quarters((1920, 1080)),
            view(100, 100, Fit::Cover),
        );
        assert_eq!(square.size, (100, 100));
        assert_colours(&square, [RED, GREEN, BLUE, WHITE]);
        // Odd sizes, as a shared window often has.
        assert_colours(
            &draw(&renderer, kind, quarters((321, 201)), any),
            [RED, GREEN, BLUE, WHITE],
        );
    }
}

#[test]
fn a_burst_draws_the_newest_frame_and_counts_the_rest() {
    let renderer = Renderer::new().expect("a graphics device");
    let (stream, ready) = stream(&renderer, OutputKind::native());
    for _ in 0..200 {
        stream.push(Box::new(quarters((640, 360))));
    }
    std::thread::sleep(Duration::from_millis(300));
    let stats = stream.stats();
    assert_eq!(stats.received, 200);
    assert_eq!(
        stats.drawn + stats.replaced + stats.failed,
        200,
        "{stats:?}"
    );
    assert!(stats.replaced > 0, "{stats:?}");
    assert_eq!(ready.try_iter().count() as u64, stats.drawn);
}

/// A picture that finishes just after another still gets its own repaint, but no third one waits.
#[test]
fn two_finished_pictures_wait_for_the_interface_and_no_more() {
    let renderer = Renderer::new().expect("a graphics device");
    let (stream, ready) = stream(&renderer, OutputKind::Copied);
    for width in [64, 128, 192] {
        stream.push(Box::new(quarters((width, 64))));
        ready
            .recv_timeout(Duration::from_secs(5))
            .expect("a picture");
    }
    assert!(stream.has_more());
    assert_eq!(read(&picture(&stream)).size, (128, 64));
    assert_eq!(read(&picture(&stream)).size, (192, 64));
    assert!(!stream.has_more() && stream.take().is_none());
    assert_eq!(stream.stats().skipped, 1);
}

#[test]
fn a_still_picture_is_drawn_again_for_a_new_size_and_can_be_cleared() {
    let renderer = Renderer::new().expect("a graphics device");
    let (stream, ready) = stream(&renderer, OutputKind::native());
    stream.set_view(view(200, 100, Fit::Contain));
    stream.push(Box::new(quarters((400, 200))));
    ready
        .recv_timeout(Duration::from_secs(5))
        .expect("a picture");
    assert_eq!(read(&picture(&stream)).size, (200, 100));
    // A resize goes through many sizes: only the last one is drawn.
    for width in (100..=400).step_by(20) {
        stream.set_view(view(width, width / 2, Fit::Contain));
        std::thread::sleep(Duration::from_millis(5));
    }
    ready
        .recv_timeout(Duration::from_secs(5))
        .expect("drawn again");
    assert_eq!(read(&picture(&stream)).size, (400, 200));
    assert_eq!(stream.stats().drawn, 2);
    stream.clear();
    assert!(matches!(stream.take(), Some(Update::Cleared)));
}

/// The interface may hold on to pictures. Memory stays bounded: frames are dropped instead.
#[test]
#[cfg(target_os = "macos")]
fn holding_every_buffer_drops_frames_until_one_is_returned() {
    let renderer = Renderer::new().expect("a graphics device");
    let (stream, ready) = stream(&renderer, OutputKind::Shared);
    let mut held = Vec::new();
    for _ in 0..8 {
        stream.push(Box::new(quarters((64, 64))));
        if ready.recv_timeout(Duration::from_millis(200)).is_ok() {
            held.push(picture(&stream));
        }
    }
    assert!(
        (4..8).contains(&held.len()) && stream.stats().failed > 0,
        "{:?}",
        stream.stats()
    );
    held.clear();
    stream.push(Box::new(quarters((64, 64))));
    ready
        .recv_timeout(Duration::from_secs(1))
        .expect("drawing resumes");
}
