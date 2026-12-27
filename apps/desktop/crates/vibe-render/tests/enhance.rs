//! Makes moving pictures better on the real GPU, and takes that away again.

mod common;

use common::*;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use vibe_render::{
    Colour, Fit, Frame, Mode, OutputKind, Picture, Plane, Planes, Purpose, Renderer, Rotation,
    Trouble, Update, VideoStream, View,
};

/// A grey picture.
#[derive(Clone)]
struct Grey {
    size: (u32, u32),
    luma: Vec<u8>,
}

impl Grey {
    fn new(size: (u32, u32), at: impl Fn(u32, u32) -> f32) -> Self {
        let luma = (0..size.1)
            .flat_map(|y| (0..size.0).map(move |x| (x, y)))
            .map(|(x, y)| (16.0 + 219.0 * at(x, y).clamp(0.0, 1.0)).round() as u8)
            .collect();
        Self { size, luma }
    }
}

impl Frame for Grey {
    fn with_picture(&self, read: &mut dyn FnMut(Picture<'_>)) {
        let (width, height) = self.size;
        let chroma = vec![128; (width.div_ceil(2) * height.div_ceil(2)) as usize];
        let half = Plane {
            data: &chroma,
            stride: width.div_ceil(2),
        };
        read(Picture {
            width,
            height,
            planes: Planes::I420 {
                y: Plane {
                    data: &self.luma,
                    stride: width,
                },
                u: half,
                v: half,
            },
            colour: Colour::default(),
            rotation: Rotation::None,
        });
    }
}

/// The same for the same numbers, and with no pattern in it. From -1 to 1.
fn chance(x: u32, y: u32, number: u32) -> f32 {
    let mut value = x
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(y.wrapping_mul(0x85EB_CA77))
        .wrapping_add(number.wrapping_mul(0xC2B2_AE3D));
    value = (value ^ (value >> 15)).wrapping_mul(0x2C1B_3C6D);
    value = (value ^ (value >> 12)).wrapping_mul(0x297A_2D39);
    (value ^ (value >> 15)) as f32 / u32::MAX as f32 * 2.0 - 1.0
}

/// A camera in a dark room.
fn dim(number: u32) -> Grey {
    dark((160, 120), number)
}

fn dark(size: (u32, u32), number: u32) -> Grey {
    Grey::new(size, |x, y| 0.12 + 0.03 * chance(x, y, number))
}

/// Soft stripes, like small letters on a shared screen that arrived blurred.
fn stripes(size: (u32, u32)) -> Grey {
    Grey::new(size, |x, _| {
        0.5 + 0.3 * (x as f32 * std::f32::consts::TAU / 16.0).sin()
    })
}

/// How bright a picture is on average, and how much it varies.
fn brightness(drawn: &Drawn) -> (f32, f32) {
    let count = drawn.rgb.len() as f32;
    let average = drawn.rgb.iter().map(|p| f32::from(p[1])).sum::<f32>() / count;
    let spread = drawn
        .rgb
        .iter()
        .map(|p| (f32::from(p[1]) - average).powi(2));
    (average, (spread.sum::<f32>() / count).sqrt())
}

/// The steepest step between two neighbours, as if every picture were as wide.
fn steepness(drawn: &Drawn) -> f32 {
    let steps = drawn.rgb.windows(2).map(|p| p[0][1].abs_diff(p[1][1]));
    let line = drawn.size.0 as usize;
    let inside = steps.enumerate().filter(|(i, _)| {
        let x = i % line;
        x > 8 && x < line - 9
    });
    f32::from(inside.map(|(_, step)| step).max().unwrap_or_default()) * drawn.size.0 as f32
}

/// A video, and somebody who looks at it.
struct Watched {
    stream: VideoStream,
    ready: Receiver<()>,
    last: Option<Drawn>,
    since: Instant,
    longest: Duration,
}

impl Watched {
    fn new(renderer: &Renderer, view: View) -> Self {
        let (stream, ready) = stream(renderer, OutputKind::native());
        stream.set_view(view);
        Self {
            stream,
            ready,
            last: None,
            since: Instant::now(),
            longest: Duration::ZERO,
        }
    }

    /// Takes what is finished, as the interface does with every repaint.
    fn look(&mut self) {
        while self.ready.try_recv().is_ok() {}
        match self.stream.take() {
            Some(Update::Picture(output)) => {
                self.last = Some(read(&output));
                self.longest = self.longest.max(self.since.elapsed());
                self.since = Instant::now();
            }
            Some(Update::Cleared) => self.last = None,
            None => {}
        }
    }

    fn next(&mut self, frame: impl Frame + 'static) {
        self.stream.push(Box::new(frame));
        std::thread::sleep(Duration::from_millis(12));
        self.look();
    }

    fn is_enhanced(&self) -> bool {
        self.stream.mode().is_enhanced()
    }

    /// The longest time without a new picture from now on.
    fn measure(&mut self) {
        (self.since, self.longest) = (Instant::now(), Duration::ZERO);
    }

    fn drawn(&self) -> &Drawn {
        self.last.as_ref().expect("a picture")
    }
}

/// Shows pictures until something is true, and a few more, so that it is on screen too.
#[track_caller]
fn show<F: Frame + 'static>(
    video: &mut Watched,
    frame: impl Fn(u32) -> F,
    until: impl Fn(&Watched) -> bool,
) {
    let started = Instant::now();
    let mut number = 0;
    let mut more = 6;
    while more > 0 {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "still {:?}, {:?}",
            video.stream.mode(),
            video.stream.stats()
        );
        video.next(frame(number));
        number += 1;
        more = if until(video) { more - 1 } else { 6 };
    }
}

#[test]
fn a_dim_camera_gets_clean_and_bright_and_the_one_beside_it_stays_as_it_is() {
    let Some(renderer) = real_renderer() else {
        return;
    };
    // Small pictures keep some noise, because every pixel of them holds more detail.
    let pictures: Vec<_> = (0..4).map(|number| dark((1280, 720), number)).collect();
    let dim = |number: u32| pictures[number as usize % pictures.len()].clone();
    let mut one = Watched::new(&renderer, View::default());
    let mut other = Watched::new(&renderer, View::default());
    show(&mut one, dim, |_| true);
    show(&mut other, dim, |_| true);
    let as_it_came = brightness(one.drawn());
    assert_eq!(one.stream.mode(), Mode::Off);

    one.stream.enhance(Some(Purpose::SmallCamera));
    show(&mut one, dim, |one| {
        one.is_enhanced() && brightness(one.drawn()).0 > as_it_came.0 * 1.25
    });
    let better = brightness(one.drawn());
    assert_eq!(one.stream.mode(), Mode::Filters);
    assert!(
        better.1 / better.0 < as_it_came.1 / as_it_came.0 * 0.6,
        "{as_it_came:?} became {better:?}"
    );
    show(&mut other, dim, |_| true);
    assert_eq!(other.stream.mode(), Mode::Off);
    let beside = brightness(other.drawn());
    assert!((beside.0 - as_it_came.0).abs() < 0.5 && (beside.1 - as_it_came.1).abs() < 0.5);

    // Each is turned on and off for itself.
    other.stream.enhance(Some(Purpose::SmallCamera));
    show(&mut other, dim, Watched::is_enhanced);
    one.stream.enhance(None);
    assert_eq!(one.stream.mode(), Mode::Off);
    show(&mut one, dim, |_| true);
    let again = brightness(one.drawn());
    assert!((again.0 - as_it_came.0).abs() < 0.5 && (again.1 - as_it_came.1).abs() < 0.5);
    show(&mut other, dim, |_| true);
    assert_eq!(other.stream.mode(), Mode::Filters);
}

#[test]
fn a_small_share_on_a_large_screen_is_enlarged_by_a_network() {
    let Some(renderer) = real_renderer() else {
        return;
    };
    let size = (320, 180);
    let mut share = Watched::new(&renderer, view(1280, 720, Fit::Contain));
    show(&mut share, |_| stripes(size), |_| true);
    let as_it_came = steepness(share.drawn());
    assert_eq!(share.drawn().size, size);

    share.stream.enhance(Some(Purpose::Share));
    show(
        &mut share,
        |_| stripes(size),
        |s| s.stream.mode() >= Mode::Small,
    );
    assert_eq!(share.drawn().size, (640, 360));
    let better = steepness(share.drawn());
    assert!(better > as_it_came * 1.05, "{as_it_came} became {better}");

    // In a place that is no larger than itself, it is only filtered.
    share.stream.set_view(view(320, 180, Fit::Contain));
    show(
        &mut share,
        |_| stripes(size),
        |s| s.stream.mode() == Mode::Filters && s.drawn().size == size,
    );
}

#[test]
fn a_better_picture_is_turned_mirrored_and_cropped_like_any_other() {
    let Some(renderer) = real_renderer() else {
        return;
    };
    let turned = |rotation| {
        move |_| Quarters {
            rotation,
            ..quarters((128, 64))
        }
    };
    for purpose in [Purpose::Share, Purpose::Camera] {
        let check = |drawn: &Drawn, expected: [[f32; 3]; 4]| {
            if purpose == Purpose::Share {
                assert_colours(drawn, expected);
            }
            // Two dark quarters are enough for a camera's picture to get more light, but which
            // of them is which can be seen all the same.
            let strong = |c: [u8; 3]| c.map(|v| f32::from(u8::from(v > 240)));
            assert_eq!(drawn.quarters().map(strong), expected, "{purpose:?}");
        };
        // As large as it is, and so large that a network makes it larger.
        for (across, down) in [(128, 128), (512, 512)] {
            for (rotation, expected) in [
                (Rotation::None, [RED, GREEN, BLUE, WHITE]),
                (Rotation::Cw90, [BLUE, RED, WHITE, GREEN]),
                (Rotation::Cw180, [WHITE, BLUE, GREEN, RED]),
                (Rotation::Cw270, [GREEN, WHITE, RED, BLUE]),
            ] {
                let mut video = Watched::new(&renderer, view(across, down, Fit::Contain));
                video.stream.enhance(Some(purpose));
                let least = if across > 128 {
                    Mode::Small
                } else {
                    Mode::Filters
                };
                show(&mut video, turned(rotation), |v| v.stream.mode() >= least);
                let (wide, high) = video.drawn().size;
                let times = if across > 128 { 2 } else { 1 };
                let upright = if matches!(rotation, Rotation::None | Rotation::Cw180) {
                    (128 * times, 64 * times)
                } else {
                    (64 * times, 128 * times)
                };
                assert_eq!((wide, high), upright, "{purpose:?} {rotation:?}");
                check(video.drawn(), expected);
            }
        }
        let mut cropped = Watched::new(
            &renderer,
            View {
                mirror: true,
                ..view(60, 60, Fit::Cover)
            },
        );
        cropped.stream.enhance(Some(purpose));
        show(&mut cropped, turned(Rotation::None), Watched::is_enhanced);
        assert_eq!(cropped.drawn().size, (60, 60));
        check(cropped.drawn(), [GREEN, RED, WHITE, BLUE]);
    }
}

#[test]
fn another_camera_or_another_size_begins_anew() {
    let Some(renderer) = real_renderer() else {
        return;
    };
    let mut video = Watched::new(&renderer, View::default());
    video.stream.enhance(Some(Purpose::Camera));
    show(&mut video, dim, Watched::is_enhanced);

    // The camera ends. Nothing of it comes back when the next one begins.
    video.stream.clear();
    video.look();
    std::thread::sleep(Duration::from_millis(100));
    video.look();
    assert!(video.last.is_none());
    assert_eq!(video.stream.mode(), Mode::Starting);
    let bright = |_| Grey::new((320, 240), |_, _| 0.8);
    video.next(bright(0));
    show(&mut video, bright, Watched::is_enhanced);
    assert_eq!(video.drawn().size, (320, 240));
    let (average, spread) = brightness(video.drawn());
    assert!((average - 204.0).abs() < 3.0 && spread < 2.0);

    // The network or the sender chooses another size in the middle of it.
    let smaller = |_| Grey::new((160, 90), |_, _| 0.8);
    show(&mut video, smaller, |v| v.drawn().size == (160, 90));
    assert!(video.is_enhanced());
    assert!((brightness(video.drawn()).0 - 204.0).abs() < 3.0);
}

#[test]
fn a_picture_that_stands_still_gets_better_too() {
    let Some(renderer) = real_renderer() else {
        return;
    };
    let mut share = Watched::new(&renderer, view(320, 180, Fit::Contain));
    share.next(stripes((320, 180)));
    let wait = |share: &mut Watched, what: &dyn Fn(&Watched) -> bool| {
        let started = Instant::now();
        while !what(share) {
            assert!(started.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(10));
            share.look();
        }
    };
    wait(&mut share, &|s| s.last.is_some());
    let as_it_came = share.drawn().rgb.clone();
    share.stream.enhance(Some(Purpose::Share));
    wait(&mut share, &|s| {
        s.is_enhanced() && s.drawn().rgb != as_it_came
    });
    share.stream.enhance(None);
    wait(&mut share, &|s| s.drawn().rgb == as_it_came);
}

#[test]
fn too_large_a_picture_is_shown_as_it_came() {
    let renderer = Renderer::new().expect("a graphics device");
    let mut share = Watched::new(&renderer, view(400, 225, Fit::Contain));
    share.stream.enhance(Some(Purpose::Share));
    show(
        &mut share,
        |_| quarters((4096, 2304)),
        // Without a real graphics card, that is so before there is any picture.
        |s| s.last.is_some() && s.stream.mode() == Mode::Original,
    );
    assert_colours(share.drawn(), [RED, GREEN, BLUE, WHITE]);
}

/// Whatever happens to the graphics device that makes videos better, every video goes on.
#[test]
fn losing_the_device_leaves_moving_pictures() {
    let Some(renderer) = real_renderer() else {
        return;
    };
    let mut one = Watched::new(&renderer, View::default());
    let mut other = Watched::new(&renderer, View::default());
    one.stream.enhance(Some(Purpose::Camera));
    show(&mut one, dim, Watched::is_enhanced);
    show(&mut other, dim, |_| true);
    let as_it_came = brightness(other.drawn()).0;

    one.measure();
    other.measure();
    renderer.cause(Trouble::Lost);
    for number in 0..60 {
        one.next(dim(number));
        other.next(dim(number));
    }
    assert_eq!(one.stream.mode(), Mode::Original);
    assert!((brightness(one.drawn()).0 - as_it_came).abs() < 0.5);
    let (own, beside) = (one.longest, other.longest);
    assert!(
        own < Duration::from_millis(400) && beside < Duration::from_millis(200),
        "{own:?} without a new picture, {beside:?} beside it"
    );

    // It is tried again when somebody asks for it, or when another camera begins.
    one.stream.enhance(None);
    one.stream.enhance(Some(Purpose::Camera));
    show(&mut one, dim, Watched::is_enhanced);
    renderer.cause(Trouble::Lost);
    show(&mut one, dim, |one| one.stream.mode() == Mode::Original);
    one.stream.clear();
    show(&mut one, dim, Watched::is_enhanced);
}

#[test]
fn being_too_slow_leaves_moving_pictures() {
    let Some(renderer) = real_renderer() else {
        return;
    };
    let mut one = Watched::new(&renderer, View::default());
    let mut other = Watched::new(&renderer, View::default());
    let enhance = |one: &mut Watched| {
        one.stream.enhance(None);
        one.stream.enhance(Some(Purpose::Share));
        show(one, |_| stripes((160, 120)), Watched::is_enhanced);
        one.measure();
    };
    enhance(&mut one);
    // A little too slow: it is measured for some pictures, and then given up.
    renderer.cause(Trouble::Slow(Duration::from_millis(60)));
    show(
        &mut one,
        |_| stripes((160, 120)),
        |one| one.stream.mode() == Mode::Original,
    );
    let slow = one.longest;
    renderer.cause(Trouble::Slow(Duration::ZERO));
    enhance(&mut one);
    // Stuck: that is not waited for. The other video does not notice.
    renderer.cause(Trouble::Slow(Duration::from_secs(4)));
    other.measure();
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(3) {
        one.next(stripes((160, 120)));
        other.next(dim(0));
    }
    assert_eq!(one.stream.mode(), Mode::Original);
    let (stuck, beside) = (one.longest, other.longest);
    assert!(slow < Duration::from_millis(400), "{slow:?}");
    assert!(
        stuck < Duration::from_millis(1_500) && one.since.elapsed() < Duration::from_millis(200)
    );
    assert!(beside < Duration::from_millis(200), "{beside:?}");
}

/// Nothing is made better for a window that shows nothing.
#[test]
fn nothing_is_done_while_nobody_looks() {
    let Some(renderer) = real_renderer() else {
        return;
    };
    let mut video = Watched::new(&renderer, View::default());
    video.stream.enhance(Some(Purpose::Camera));
    show(&mut video, dim, Watched::is_enhanced);
    let before = video.stream.stats().drawn;
    for number in 0..50 {
        video.stream.push(Box::new(dim(number)));
        std::thread::sleep(Duration::from_millis(8));
    }
    let meanwhile = video.stream.stats().drawn - before;
    assert!(meanwhile <= 3, "{meanwhile} pictures for nobody");
    // The newest is there at once when somebody looks again.
    video
        .stream
        .push(Box::new(Grey::new((160, 120), |_, _| 0.9)));
    let started = Instant::now();
    while brightness(video.drawn()).0 < 200.0 {
        assert!(started.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(10));
        video.look();
    }
    assert!(video.is_enhanced());
}
