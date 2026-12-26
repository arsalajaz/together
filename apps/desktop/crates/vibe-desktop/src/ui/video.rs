//! Shows one video, wherever the layout puts it. The only place where the interface touches
//! pictures; how they get here differs per platform (see `vibe_render::OutputKind`).

use futures_channel::mpsc;
use futures_util::StreamExt;
use gpui::{
    Bounds, Context, Corners, ObjectFit, Pixels, Render, RenderImage, Task, Window, canvas,
    prelude::*, px,
};
#[cfg(target_os = "macos")]
use gpui::{ContentMask, Size, size};
use image::{Frame, ImageBuffer};
use parking_lot::Mutex;
use std::sync::Arc;
use vibe_render::{Fit, Output, OutputKind, Renderer, Update, VideoStream, View};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VideoStyle {
    pub fit: Fit,
    pub mirror: bool,
    /// Rounded corners. Only small videos can have them: GPUI's shared surfaces on macOS are
    /// always square.
    pub radius: Pixels,
}

enum Shown {
    #[cfg(target_os = "macos")]
    Surface(vibe_render::PixelBuffer),
    Image(Arc<RenderImage>),
}

pub struct VideoView {
    stream: VideoStream,
    style: VideoStyle,
    shown: Option<Shown>,
    /// Pictures that have been on screen.
    count: u64,
    _wake: Task<()>,
}

impl VideoView {
    /// A large video, on the fastest path the platform has.
    pub fn stage(renderer: &Renderer, cx: &mut Context<Self>) -> Self {
        let style = VideoStyle {
            fit: Fit::Contain,
            mirror: false,
            radius: px(0.0),
        };
        Self::new(renderer, OutputKind::native(), style, cx)
    }

    /// A small video with rounded corners. Copied through memory, which is cheap at this size.
    pub fn tile(renderer: &Renderer, mirror: bool, radius: Pixels, cx: &mut Context<Self>) -> Self {
        let style = VideoStyle {
            fit: Fit::Cover,
            mirror,
            radius,
        };
        Self::new(renderer, OutputKind::Copied, style, cx)
    }

    pub fn new(
        renderer: &Renderer,
        kind: OutputKind,
        style: VideoStyle,
        cx: &mut Context<Self>,
    ) -> Self {
        // One wake-up is enough, however many pictures arrive before the next repaint.
        let (wake, mut woken) = mpsc::channel(0);
        let wake = Mutex::new(wake);
        let stream = renderer.stream(kind, move || {
            let _ = wake.lock().try_send(());
        });
        Self {
            stream,
            style,
            shown: None,
            count: 0,
            _wake: cx.spawn(async move |this, cx| {
                while woken.next().await.is_some() {
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            }),
        }
    }

    /// Where the frames go. May be used from any thread.
    pub fn stream(&self) -> &VideoStream {
        &self.stream
    }

    pub fn count(&self) -> u64 {
        self.count
    }

    /// Whether there is a picture to look at.
    pub fn is_showing(&self) -> bool {
        self.shown.is_some()
    }

    pub fn set_mirror(&mut self, mirror: bool, cx: &mut Context<Self>) {
        self.style.mirror = mirror;
        cx.notify();
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window) {
        let scale = window.scale_factor();
        let physical = |length: Pixels| (f32::from(length) * scale).round() as u32;
        self.stream.set_view(View {
            width: physical(bounds.size.width),
            height: physical(bounds.size.height),
            fit: self.style.fit,
            mirror: self.style.mirror,
        });
        if let Some(update) = self.stream.take() {
            let next = match update {
                Update::Cleared => None,
                Update::Picture(output) => shown(output),
            };
            self.count += u64::from(next.is_some());
            self.replace(next, window);
        }
        if self.stream.has_more() {
            window.request_animation_frame();
        }
        let fit = match self.style.fit {
            Fit::Contain => ObjectFit::Contain,
            Fit::Cover => ObjectFit::Cover,
        };
        match &self.shown {
            None => {}
            #[cfg(target_os = "macos")]
            Some(Shown::Surface(buffer)) => {
                let (width, height) = buffer.size();
                let place = fit.get_bounds(bounds, picture_size(width, height));
                let mask = Some(ContentMask { bounds });
                window.with_content_mask(mask, |window| {
                    window.paint_surface(place, buffer.get().clone());
                });
            }
            Some(Shown::Image(image)) => {
                let place = fit.get_bounds(bounds, image.size(0));
                let radii = Corners::all(self.style.radius);
                let visible = bounds.intersect(&place);
                // Fails when the graphics card is out of memory. The next picture tries again.
                if let Err(error) =
                    window.paint_image(visible, place, radii, image.clone(), 0, false)
                {
                    tracing::debug!(%error, "picture not shown");
                }
            }
        }
    }

    fn replace(&mut self, next: Option<Shown>, window: &mut Window) {
        // GPUI keeps an uploaded picture until it is told that it will not come back.
        if let Some(Shown::Image(old)) = std::mem::replace(&mut self.shown, next)
            && let Err(error) = window.drop_image(old)
        {
            tracing::debug!(%error, "picture not released");
        }
    }
}

#[cfg(target_os = "macos")]
fn picture_size(width: u32, height: u32) -> Size<gpui::DevicePixels> {
    size(width.into(), height.into())
}

fn shown(output: Output) -> Option<Shown> {
    match output {
        #[cfg(target_os = "macos")]
        Output::Shared(buffer) => Some(Shown::Surface(buffer)),
        Output::Copied(pixels) => {
            // GPUI expects BGRA in this type, whatever its name says.
            let buffer = ImageBuffer::from_raw(pixels.width, pixels.height, pixels.bgra)?;
            Some(Shown::Image(Arc::new(RenderImage::new(vec![Frame::new(
                buffer,
            )]))))
        }
    }
}

impl Render for VideoView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                view.update(cx, |view, _| view.paint(bounds, window));
            },
        )
        .size_full()
    }
}
