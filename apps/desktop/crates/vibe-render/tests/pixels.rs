//! Draws known pictures on the real GPU and checks the pixels that come out.

mod common;

use common::*;
use std::sync::mpsc;
use std::time::Duration;
use vibe_render::{Broadcast, Colour, Fit, Matrix, OutputKind, Renderer, Rotation, Update, View};

fn draw(renderer: &Renderer, kind: OutputKind, frame: Quarters, view: View) -> Drawn {
    let (stream, ready) = stream(renderer, kind);
    stream.set_view(view);
    stream.push(Box::new(frame));
    ready
        .recv_timeout(Duration::from_secs(10))
        .expect("a picture");
    read(&picture(&stream))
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

#[test]
fn a_video_moves_to_another_window_without_a_gap() {
    let renderer = Renderer::new().expect("a graphics device");
    let video = Broadcast::default();
    let next = |ready: &mpsc::Receiver<()>| ready.recv_timeout(Duration::from_secs(5));
    let (room, room_ready) = stream(&renderer, OutputKind::native());
    room.set_view(view(200, 100, Fit::Contain));
    video.show_in(&room);
    video.show_in(&room);
    video.push(Box::new(quarters((400, 200))));
    next(&room_ready).expect("a picture in the room");
    assert_eq!(read(&picture(&room)).size, (200, 100));
    assert!(room.take().is_none(), "asked for twice, it is there once");

    // The picture stands still, and is in the new place all the same.
    let (small, small_ready) = stream(&renderer, OutputKind::Copied);
    small.set_view(view(80, 40, Fit::Contain));
    video.leave(&room);
    video.show_in(&small);
    next(&small_ready).expect("a picture in the small window");
    assert_eq!(read(&picture(&small)).size, (80, 40));
    next(&room_ready).expect("word that it is gone");
    video.push(Box::new(quarters((400, 200))));
    next(&small_ready).expect("the next one");
    assert_eq!(room.stats().drawn, 1, "nothing is drawn where nobody looks");

    // Back again: nothing empty is shown in between, though nobody has looked meanwhile.
    drop(small);
    video.show_in(&room);
    next(&room_ready).expect("the picture is back");
    assert_eq!(read(&picture(&room)).size, (200, 100));
    video.push(Box::new(quarters((400, 200))));
    next(&room_ready).expect("and goes on");

    video.clear();
    next(&room_ready).expect("the end");
    let last = std::iter::from_fn(|| room.take()).last();
    assert!(matches!(last, Some(Update::Cleared)));
    // Whoever comes now sees nothing old.
    let (late, late_ready) = stream(&renderer, OutputKind::Copied);
    video.show_in(&late);
    assert!(late_ready.recv_timeout(Duration::from_millis(200)).is_err());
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
