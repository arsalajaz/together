//! What it costs this computer to make videos better:
//! `cargo run --release -p vibe-render --example measure`.
//!
//! Each line is one video, drawn at its own pace. The app chooses the level by itself, and
//! never one that takes longer than the time between two pictures.

#![allow(clippy::print_stdout)] // A command-line tool.

use std::time::Duration;
use vibe_render::measure::{Cost, measure};
use vibe_render::{
    Colour, Fit, Frame, Mode, Picture, Plane, Planes, Purpose, RenderError, Rotation, View,
};

/// Something with edges, areas and a little noise.
struct Scene {
    size: (u32, u32),
    luma: Vec<u8>,
    chroma: Vec<u8>,
}

impl Scene {
    fn new((width, height): (u32, u32)) -> Self {
        let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        let luma = pixels
            .map(|(x, y)| {
                let shape = if (x / 40 + y / 24) % 3 == 0 { 90 } else { 30 };
                let noise = (x.wrapping_mul(7919) ^ y.wrapping_mul(104_729)) >> 3 & 7;
                (shape + (x * 40 / width) + noise) as u8
            })
            .collect();
        let half = (width.div_ceil(2), height.div_ceil(2));
        let chroma = (0..half.0 * half.1).map(|i| (110 + i % half.0 * 36 / half.0) as u8);
        Self {
            size: (width, height),
            luma,
            chroma: chroma.collect(),
        }
    }
}

impl Frame for Scene {
    fn with_picture(&self, read: &mut dyn FnMut(Picture<'_>)) {
        let (width, height) = self.size;
        let half = Plane {
            data: &self.chroma,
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

fn main() -> Result<(), RenderError> {
    println!("| Video | Shown at | Done to it | Picture | Usual | Slow | Graphics memory |");
    println!("| --- | --- | --- | --- | --- | --- | --- |");
    let share = Purpose::Share;
    let (camera, small) = (Purpose::Camera, Purpose::SmallCamera);
    for (name, purpose, size, rate, place) in [
        ("Small camera", small, (320, 180), 30, (480, 270)),
        ("Camera", camera, (640, 360), 30, (1920, 1080)),
        ("Camera", camera, (1280, 720), 30, (2560, 1440)),
        ("Share", share, (1280, 720), 30, (2560, 1440)),
        ("Share", share, (1920, 1080), 60, (2880, 1620)),
        ("Share", share, (3840, 2160), 30, (2880, 1620)),
    ] {
        let scene = Scene::new(size);
        let view = View {
            width: place.0,
            height: place.1,
            fit: Fit::Contain,
            mirror: false,
        };
        let networks = [Mode::Small, Mode::Medium, Mode::Large];
        let has_networks = place.0 > size.0 && purpose != small;
        let networks = networks.into_iter().filter(|_| has_networks);
        for mode in [Mode::Off, Mode::Filters].into_iter().chain(networks) {
            let better = (mode != Mode::Off).then_some((purpose, mode));
            let every = Duration::from_secs(1) / rate;
            let Cost {
                usual_ms,
                slow_ms,
                bytes,
                size: drawn,
            } = measure(&scene, view, better, every, 90)?;
            let memory = bytes.map_or("unknown".into(), |bytes| format!("{} MB", bytes >> 20));
            println!(
                "| {name}, {}×{} at {rate} | {}×{} | {mode:?} | {}×{} | {usual_ms:.1} ms | {slow_ms:.1} ms | {memory} |",
                size.0, size.1, place.0, place.1, drawn.0, drawn.1
            );
        }
    }
    Ok(())
}
