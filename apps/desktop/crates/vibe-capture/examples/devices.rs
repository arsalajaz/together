//! What this computer offers, without turning anything on: `cargo run -p vibe-capture --example
//! devices`. With `--camera` it asks for the camera, and measures it for three seconds.

#![allow(clippy::print_stdout)] // A command-line tool.

#[cfg(target_os = "macos")]
fn main() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use vibe_capture::{Access, CameraCapture, CameraHandlers, Device, SourceKind, cameras};
    use vibe_render::Frame;

    println!("camera: {:?}", Device::Camera.access());
    println!("microphone: {:?}", Device::Microphone.access());
    println!("sound of a window: {:?}", SourceKind::Window.sound());
    println!("sound of a display: {:?}", SourceKind::Display.sound());
    println!("cameras: {}", cameras().len());
    if !std::env::args().any(|argument| argument == "--camera") {
        return;
    }
    if pollster::block_on(Device::Camera.request_access()) != Access::Granted {
        println!("the camera is not allowed");
        return;
    }
    let count = Arc::new(AtomicU32::new(0));
    let counted = count.clone();
    let picture = Box::new(move |frame: vibe_capture::VideoFrame| {
        if counted.fetch_add(1, Ordering::Relaxed) == 0 {
            frame.with_picture(&mut |picture| {
                println!("{}x{} {:?}", picture.width, picture.height, picture.colour);
            });
        }
    });
    let ended = Box::new(|reason| println!("ended: {reason:?}"));
    match CameraCapture::start(None, CameraHandlers { picture, ended }) {
        Err(error) => println!("{error}"),
        Ok(camera) => {
            std::thread::sleep(std::time::Duration::from_secs(3));
            drop(camera);
            println!("{} frames in 3 s", count.load(Ordering::Relaxed));
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}
