//! What it costs this computer to make a video better. For the example `measure`.

use crate::RenderError;
use crate::convert::{Converter, Enhancing};
use crate::enhance::{Effect, Mode, Purpose, Tools};
use crate::frame::View;
use crate::gpu::Gpu;
use crate::output::{Output, OutputKind};
use crate::stream::Frame;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct Cost {
    /// Half of the pictures took no longer than this, from the frame to the finished picture.
    pub usual_ms: f32,
    /// Only one in twenty took longer than this.
    pub slow_ms: f32,
    /// What everything on the graphics card needs for this one video, if it can be told.
    pub bytes: Option<u64>,
    /// The size of the finished picture.
    pub size: (u32, u32),
}

/// Draws this frame `count` times at the pace of a video. `better`: what is done to it, always
/// this much. The quality isn't chosen by itself here.
pub fn measure(
    frame: &dyn Frame,
    view: View,
    better: Option<(Purpose, Mode)>,
    every: Duration,
    count: usize,
) -> Result<Cost, RenderError> {
    let gpu = Gpu::new()?;
    let mut tools = Tools::default();
    let mut converter = Converter::new(&gpu, OutputKind::native());
    let mut effect = better.map(|(purpose, mode)| {
        let mut effect = Effect::new(&gpu, &mut tools, purpose);
        effect.hold(mode);
        (effect, purpose, mode)
    });
    let started = Instant::now();
    let (mut times, mut size) = (Vec::new(), (0, 0));
    while times.len() < count {
        let begun = Instant::now();
        let mut is_ready = true;
        let output = match &mut effect {
            None => converter.draw(&gpu, frame, view, None)?,
            Some((effect, purpose, wanted)) => {
                let mut enhancing = Enhancing {
                    effect,
                    tools: &mut tools,
                    purpose: *purpose,
                    mode: Mode::Starting,
                };
                let output = converter.draw(&gpu, frame, view, Some(&mut enhancing))?;
                is_ready = enhancing.mode == *wanted;
                output
            }
        };
        let took = begun.elapsed();
        // Everything is made for the first ones, and the network is still on its way.
        if is_ready && started.elapsed() > Duration::from_secs(1) {
            times.push(took.as_secs_f32() * 1_000.0);
        }
        if !is_ready && started.elapsed() > Duration::from_secs(30) {
            return Err(RenderError::NoDevice("this is not possible here".into()));
        }
        size = match &output {
            Output::Copied(pixels) => (pixels.width, pixels.height),
            #[cfg(target_os = "macos")]
            Output::Shared(buffer) => buffer.size(),
        };
        drop(output);
        std::thread::sleep(every.saturating_sub(begun.elapsed()));
    }
    times.sort_by(f32::total_cmp);
    let at = |share: f32| times[((times.len() - 1) as f32 * share) as usize];
    Ok(Cost {
        usual_ms: at(0.5),
        slow_ms: at(0.95),
        bytes: gpu.bytes(),
        size,
    })
}
