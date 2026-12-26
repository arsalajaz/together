//! Videos on screen, and the one thread that draws them all.

use crate::RenderError;
use crate::convert::Converter;
use crate::frame::{Picture, Rotation, View};
use crate::gpu::Gpu;
use crate::output::{Output, OutputKind};
use parking_lot::{Condvar, Mutex};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// A frame that can be read on the render thread.
pub trait Frame: Send {
    /// Lends the planes in ordinary memory.
    fn with_picture(&self, read: &mut dyn FnMut(Picture<'_>));

    fn rotation(&self) -> Rotation {
        Rotation::None
    }

    /// The system's own buffer, when the frame already is in memory the GPU can read.
    #[cfg(target_os = "macos")]
    fn pixel_buffer(&self) -> Option<crate::PixelBuffer> {
        None
    }
}

/// Finished pictures that may wait for the interface. Two pictures sometimes finish between two
/// repaints, when the video and the display run at almost the same rate: the second one then
/// waits for the next repaint instead of replacing the first. The delay never grows beyond it.
const WAITING: usize = 2;

/// How long a video's box must keep its size before frames are drawn for the new one. While a
/// window is being resized the last size is stretched instead of allocating buffers each time.
const SETTLE: Duration = Duration::from_millis(120);

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StreamStats {
    /// Frames given to the stream.
    pub received: u64,
    /// Frames drawn.
    pub drawn: u64,
    /// Frames replaced by a newer one before they were drawn.
    pub replaced: u64,
    /// Pictures that were drawn but replaced before the interface showed them.
    pub skipped: u64,
    /// Frames that could not be drawn (no free buffer, or a broken frame).
    pub failed: u64,
    /// Time to upload and draw the last frames, on average.
    pub draw_ms: f32,
}

#[derive(Debug)]
pub enum Update {
    Picture(Output),
    /// The video ended.
    Cleared,
}

#[derive(Default)]
struct Slot {
    pending: Option<Box<dyn Frame>>,
    /// Kept to draw it again when the box changes size: a shared screen can stand still.
    last: Option<Box<dyn Frame>>,
    updates: VecDeque<Update>,
    view: View,
    wanted: View,
    wanted_since: Option<Instant>,
    stats: StreamStats,
}

type Ready = Box<dyn Fn() + Send + Sync>;

struct Shared {
    id: u64,
    kind: OutputKind,
    slot: Mutex<Slot>,
    ready: Ready,
    worker: Arc<Worker>,
}

impl Drop for Shared {
    fn drop(&mut self) {
        self.worker.schedule(Job::Forget(self.id));
    }
}

/// One video on screen. Clones share the same picture.
#[derive(Clone)]
pub struct VideoStream {
    shared: Arc<Shared>,
}

impl VideoStream {
    /// Hands over the newest frame. Never blocks on drawing: an older frame that was not drawn
    /// yet is dropped.
    pub fn push(&self, frame: Box<dyn Frame>) {
        let schedule = {
            let mut slot = self.shared.slot.lock();
            slot.stats.received += 1;
            let waiting = slot.pending.replace(frame).is_some();
            slot.stats.replaced += u64::from(waiting);
            !waiting
        };
        if schedule {
            self.schedule();
        }
    }

    /// Says how large the video is on screen now. Cheap: call it whenever it is painted.
    pub fn set_view(&self, view: View) {
        let mut slot = self.shared.slot.lock();
        if slot.wanted == view {
            return;
        }
        slot.wanted = view;
        if slot.view == View::default() {
            slot.view = view;
        } else {
            slot.wanted_since = Some(Instant::now());
        }
        drop(slot);
        let weak = Arc::downgrade(&self.shared);
        self.shared
            .worker
            .schedule(Job::Settle(weak, Instant::now() + SETTLE));
    }

    /// What to show from now on. `None` when nothing changed since the last call: keep showing
    /// the same.
    pub fn take(&self) -> Option<Update> {
        self.shared.slot.lock().updates.pop_front()
    }

    /// Whether another picture is ready already, for the next repaint.
    pub fn has_more(&self) -> bool {
        !self.shared.slot.lock().updates.is_empty()
    }

    pub fn stats(&self) -> StreamStats {
        self.shared.slot.lock().stats
    }

    /// Removes the picture, for example when a share ends.
    pub fn clear(&self) {
        let mut slot = self.shared.slot.lock();
        slot.pending = None;
        slot.last = None;
        slot.updates.clear();
        slot.updates.push_back(Update::Cleared);
        drop(slot);
        (self.shared.ready)();
    }

    fn schedule(&self) {
        self.shared
            .worker
            .schedule(Job::Draw(Arc::downgrade(&self.shared)));
    }
}

enum Job {
    Draw(Weak<Shared>),
    /// Draw again for a new size, once it has settled.
    Settle(Weak<Shared>, Instant),
    Forget(u64),
}

#[derive(Default)]
struct Queue {
    jobs: Vec<Job>,
    stop: bool,
    next_id: u64,
}

#[derive(Default)]
struct Worker {
    queue: Mutex<Queue>,
    wake: Condvar,
}

impl Worker {
    fn schedule(&self, job: Job) {
        self.queue.lock().jobs.push(job);
        self.wake.notify_one();
    }

    /// The next thing to do: the oldest job that is due. `None` when stopping.
    fn next(&self) -> Option<Job> {
        let mut queue = self.queue.lock();
        loop {
            if queue.stop {
                return None;
            }
            let now = Instant::now();
            let due = |job: &Job| !matches!(job, Job::Settle(_, at) if *at > now);
            if let Some(index) = queue.jobs.iter().position(due) {
                return Some(queue.jobs.remove(index));
            }
            let next = queue.jobs.iter().filter_map(|job| match job {
                Job::Settle(_, at) => Some(*at),
                _ => None,
            });
            match next.min() {
                Some(at) => {
                    self.wake.wait_until(&mut queue, at);
                }
                None => self.wake.wait(&mut queue),
            }
        }
    }
}

/// Owns the graphics device and the thread that uses it. Dropping it stops the thread.
pub struct Renderer {
    worker: Arc<Worker>,
    thread: Option<std::thread::JoinHandle<()>>,
    description: String,
}

impl Renderer {
    pub fn new() -> Result<Self, RenderError> {
        let gpu = Gpu::new()?;
        let description = gpu.description.clone();
        let worker = Arc::new(Worker::default());
        let thread = std::thread::Builder::new()
            .name("vibe-video".into())
            .spawn({
                let worker = worker.clone();
                move || run(&worker, gpu)
            })
            .map_err(|e| RenderError::NoDevice(e.to_string()))?;
        Ok(Self {
            worker,
            thread: Some(thread),
            description,
        })
    }

    /// Graphics card and API, for diagnostics.
    pub fn description(&self) -> &str {
        &self.description
    }

    /// A new, empty video. `ready` runs on the render thread after each new picture.
    pub fn stream(
        &self,
        kind: OutputKind,
        ready: impl Fn() + Send + Sync + 'static,
    ) -> VideoStream {
        let id = {
            let mut queue = self.worker.queue.lock();
            queue.next_id += 1;
            queue.next_id
        };
        VideoStream {
            shared: Arc::new(Shared {
                id,
                kind,
                slot: Mutex::default(),
                ready: Box::new(ready),
                worker: self.worker.clone(),
            }),
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.worker.queue.lock().stop = true;
        self.worker.wake.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(worker: &Worker, gpu: Gpu) {
    let mut gpu = Some(gpu);
    let mut converters: HashMap<u64, Converter> = HashMap::new();
    let mut retry_at = Instant::now();
    while let Some(job) = worker.next() {
        let (stream, settled) = match job {
            Job::Forget(id) => {
                converters.remove(&id);
                continue;
            }
            Job::Draw(stream) => (stream, false),
            Job::Settle(stream, _) => (stream, true),
        };
        let Some(stream) = stream.upgrade() else {
            continue;
        };
        if gpu.as_ref().is_none_or(Gpu::is_lost) {
            // A driver update or an unplugged graphics card. Start over, at most once a second.
            converters.clear();
            gpu = None;
            if Instant::now() < retry_at {
                stream.slot.lock().pending = None;
                continue;
            }
            retry_at = Instant::now() + Duration::from_secs(1);
            gpu = Gpu::new()
                .map_err(|error| tracing::warn!(%error, "no graphics device"))
                .ok();
        }
        let Some(gpu) = &gpu else { continue };
        let (frame, view) = {
            let mut slot = stream.slot.lock();
            if slot
                .wanted_since
                .is_some_and(|since| since.elapsed() >= SETTLE)
            {
                slot.wanted_since = None;
                slot.view = slot.wanted;
            } else if settled && slot.pending.is_none() {
                continue; // The size changed again meanwhile: a later job follows.
            }
            let again = if settled { slot.last.take() } else { None };
            let Some(frame) = slot.pending.take().or(again) else {
                continue;
            };
            (frame, slot.view)
        };
        let started = Instant::now();
        let converter = converters
            .entry(stream.id)
            .or_insert_with(|| Converter::new(gpu, stream.kind));
        let result = converter.draw(gpu, frame.as_ref(), view);
        let elapsed = started.elapsed().as_secs_f32() * 1_000.0;
        let drawn = {
            let mut slot = stream.slot.lock();
            slot.last = Some(frame);
            match result {
                Ok(output) => {
                    if slot.updates.len() >= WAITING {
                        slot.updates.pop_front();
                        slot.stats.skipped += 1;
                    }
                    slot.updates.push_back(Update::Picture(output));
                    slot.stats.drawn += 1;
                    slot.stats.draw_ms += (elapsed - slot.stats.draw_ms) * 0.05;
                    true
                }
                Err(error) => {
                    slot.stats.failed += 1;
                    if !matches!(error, RenderError::Busy) {
                        tracing::debug!(%error, "frame not drawn");
                    }
                    false
                }
            }
        };
        if drawn {
            (stream.ready)();
        }
    }
}
