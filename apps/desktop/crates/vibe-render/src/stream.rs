//! Videos on screen, and the two threads that draw them.
//!
//! One thread draws every video as it came. Another one, with a graphics device of its own,
//! draws those that are made better. So a video that is too much for this computer, or that
//! takes the graphics device down, holds up no other, and is shown as it came at once.

use crate::RenderError;
use crate::convert::{Converter, Enhancing};
use crate::enhance::{Effect, Mode, Purpose, Tools};
use crate::frame::{Picture, Rotation, View};
use crate::gpu::Gpu;
use crate::output::{Output, OutputKind};
use parking_lot::{Condvar, Mutex, MutexGuard};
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

/// A video that was not made better within this time is shown as it came.
const STUCK: Duration = Duration::from_secs(1);

/// The second graphics device is closed when nothing needed it for this long. Another layout
/// can take a video away and bring it back at once.
const REST: Duration = Duration::from_secs(2);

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

/// How often frames come.
#[derive(Default)]
struct Pace {
    last: Option<Instant>,
    every_ms: Option<f32>,
}

impl Pace {
    fn tick(&mut self) {
        let now = Instant::now();
        if let Some(last) = self.last.replace(now) {
            let gap = (now - last).as_secs_f32().min(1.0) * 1_000.0;
            // They come over a network, so single ones say little.
            let every = self.every_ms.get_or_insert(gap);
            *every += (gap - *every) * 0.1;
        }
    }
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
    pace: Pace,
    /// Counts what was begun, on either thread.
    begun: u64,
    /// The newest of them that was finished. An older one comes too late.
    finished: u64,

    // --- Making it better ---
    purpose: Option<Purpose>,
    mode: Mode,
    /// Which of the two threads draws it.
    in_workshop: bool,
    /// Since when the other thread is busy with a frame of it.
    busy: Option<Instant>,
    /// What is finished was not looked at, so nothing else was made better meanwhile.
    is_unseen: bool,
}

type Ready = Box<dyn Fn() + Send + Sync>;

pub(crate) struct Shared {
    id: u64,
    kind: OutputKind,
    slot: Mutex<Slot>,
    ready: Ready,
    workers: Arc<Workers>,
}

impl Drop for Shared {
    fn drop(&mut self) {
        self.workers.plain.schedule(Job::Forget(self.id));
        self.workers.workshop.schedule(Job::Forget(self.id));
    }
}

/// A frame to draw now.
struct Work {
    frame: Box<dyn Frame>,
    view: View,
    number: u64,
    /// Not one that was drawn before.
    is_new: bool,
    replaced: u64,
}

impl Shared {
    fn worker(&self, slot: &Slot) -> &Worker {
        if slot.in_workshop {
            &self.workers.workshop
        } else {
            &self.workers.plain
        }
    }

    /// Whether this thread draws it. If not, the other one gets the job.
    fn is_here(self: &Arc<Self>, slot: &Slot, in_workshop: bool, job: &Kind) -> bool {
        if slot.in_workshop == in_workshop {
            return true;
        }
        self.worker(slot)
            .schedule(Job::Draw(Arc::downgrade(self), *job));
        false
    }

    fn begin(self: &Arc<Self>, in_workshop: bool, kind: Kind) -> Option<Work> {
        let mut slot = self.slot.lock();
        if !self.is_here(&slot, in_workshop, &kind) {
            return None;
        }
        if slot
            .wanted_since
            .is_some_and(|since| since.elapsed() >= SETTLE)
        {
            slot.wanted_since = None;
            slot.view = slot.wanted;
        } else if matches!(kind, Kind::Settled(_)) && slot.pending.is_none() {
            return None; // The size changed again meanwhile: a later job follows.
        }
        if in_workshop && slot.updates.len() >= WAITING {
            // Nobody looks at it, or not so often. The newest frame waits until somebody does.
            slot.is_unseen = true;
            if let Some(frame) = slot.pending.take() {
                slot.last = Some(frame);
            }
            return None;
        }
        let is_new = slot.pending.is_some();
        let again = match kind {
            Kind::Next => None,
            Kind::Settled(_) | Kind::Again => slot.last.take(),
        };
        let frame = slot.pending.take().or(again)?;
        slot.begun += 1;
        slot.busy = in_workshop.then(Instant::now);
        Some(Work {
            frame,
            view: slot.view,
            number: slot.begun,
            is_new,
            replaced: slot.stats.replaced,
        })
    }

    /// Hands a picture to the interface, unless a newer one is there already.
    fn finish(
        &self,
        work: Work,
        result: Result<Output, RenderError>,
        elapsed_ms: f32,
        mode: Option<Mode>,
    ) {
        let mut slot = self.slot.lock();
        if work.number <= slot.finished {
            return;
        }
        slot.finished = work.number;
        slot.last = Some(work.frame);
        match result {
            Ok(output) => {
                // The next picture takes the place of the last one, without a gap.
                slot.updates
                    .retain(|update| !matches!(update, Update::Cleared));
                if slot.updates.len() >= WAITING {
                    slot.updates.pop_front();
                    slot.stats.skipped += 1;
                }
                slot.updates.push_back(Update::Picture(output));
                slot.stats.drawn += 1;
                slot.stats.draw_ms += (elapsed_ms - slot.stats.draw_ms) * 0.05;
                if let Some(mode) = mode.filter(|_| slot.in_workshop) {
                    slot.mode = mode;
                }
            }
            Err(error) => {
                slot.stats.failed += 1;
                if !matches!(error, RenderError::Busy) {
                    tracing::debug!(%error, "frame not drawn");
                }
                return;
            }
        }
        drop(slot);
        (self.ready)();
    }

    /// Shown as it came from now on, beginning with the newest frame.
    fn give_up(self: &Arc<Self>, mut slot: MutexGuard<'_, Slot>) {
        (slot.in_workshop, slot.busy, slot.is_unseen) = (false, None, false);
        if slot.purpose.is_some() {
            slot.mode = Mode::Original;
        }
        drop(slot);
        let job = Job::Draw(Arc::downgrade(self), Kind::Again);
        self.workers.plain.schedule(job);
        (self.ready)();
    }
}

/// One video on screen. Clones share the same picture.
#[derive(Clone)]
pub struct VideoStream {
    pub(crate) shared: Arc<Shared>,
}

impl VideoStream {
    /// Hands over the newest frame. Never blocks on drawing: an older frame that was not drawn
    /// yet is dropped.
    pub fn push(&self, frame: Box<dyn Frame>) {
        let shared = &self.shared;
        let mut slot = shared.slot.lock();
        slot.stats.received += 1;
        slot.pace.tick();
        let waiting = slot.pending.replace(frame).is_some();
        slot.stats.replaced += u64::from(waiting);
        if slot.in_workshop && slot.busy.is_some_and(|since| since.elapsed() > STUCK) {
            tracing::warn!("a video is not made better in time");
            shared.give_up(slot);
        } else if !waiting {
            shared.worker(&slot).schedule(self.draw(Kind::Next));
        }
    }

    /// Makes it better on this computer from now on, or no longer. Until that works, and if it
    /// does not, it is shown as it came.
    pub fn enhance(&self, purpose: Option<Purpose>) {
        let shared = &self.shared;
        let mut slot = shared.slot.lock();
        let before = std::mem::replace(&mut slot.purpose, purpose);
        match (before, purpose) {
            (None, Some(_)) => {
                slot.mode = Mode::Starting;
                let job = Job::Prepare(Arc::downgrade(shared));
                shared.workers.workshop.schedule(job);
            }
            (Some(_), None) => {
                shared.workers.workshop.schedule(Job::Forget(shared.id));
                slot.mode = Mode::Off;
                shared.give_up(slot);
            }
            _ => {}
        }
    }

    pub fn mode(&self) -> Mode {
        self.shared.slot.lock().mode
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
        let settled = Kind::Settled(Instant::now() + SETTLE);
        self.shared.worker(&slot).schedule(self.draw(settled));
    }

    /// What to show from now on. `None` when nothing changed since the last call: keep showing
    /// the same.
    pub fn take(&self) -> Option<Update> {
        let mut slot = self.shared.slot.lock();
        if std::mem::take(&mut slot.is_unseen) {
            self.shared.worker(&slot).schedule(self.draw(Kind::Again));
        }
        slot.updates.pop_front()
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
        let shared = &self.shared;
        let mut slot = shared.slot.lock();
        slot.pending = None;
        slot.last = None;
        slot.pace = Pace::default();
        // What is being drawn still belongs to the old one.
        slot.finished = slot.begun;
        slot.updates.clear();
        slot.updates.push_back(Update::Cleared);
        if slot.purpose.is_some() {
            // What comes next can be another camera, which begins anew.
            (slot.in_workshop, slot.busy, slot.is_unseen) = (false, None, false);
            slot.mode = Mode::Starting;
            let job = Job::Prepare(Arc::downgrade(shared));
            shared.workers.workshop.schedule(job);
        }
        drop(slot);
        (shared.ready)();
    }

    fn draw(&self, kind: Kind) -> Job {
        Job::Draw(Arc::downgrade(&self.shared), kind)
    }
}

/// Why a video is drawn.
#[derive(Clone, Copy)]
enum Kind {
    /// There is another frame.
    Next,
    /// Its place has another size, once that has settled.
    Settled(Instant),
    /// The last frame looks different now.
    Again,
}

enum Job {
    Draw(Weak<Shared>, Kind),
    /// Get ready to make it better.
    Prepare(Weak<Shared>),
    Forget(u64),
    #[doc(hidden)]
    Trouble(Trouble),
}

/// For tests: what can happen to the thread that makes videos better.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub enum Trouble {
    /// The graphics device is gone.
    Lost,
    /// Every picture takes at least this long, from now on.
    Slow(Duration),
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

enum Next {
    Job(Job),
    /// Nothing to do until the time that was asked for.
    Rest,
    Stop,
}

impl Worker {
    fn schedule(&self, job: Job) {
        self.queue.lock().jobs.push(job);
        self.wake.notify_one();
    }

    fn stop(&self) {
        self.queue.lock().stop = true;
        self.wake.notify_one();
    }

    /// The oldest job that is due.
    fn next(&self, rest: Option<Instant>) -> Next {
        let mut queue = self.queue.lock();
        loop {
            if queue.stop {
                return Next::Stop;
            }
            let now = Instant::now();
            let later = |job: &Job| match job {
                Job::Draw(_, Kind::Settled(at)) => Some(*at).filter(|at| *at > now),
                _ => None,
            };
            if let Some(index) = queue.jobs.iter().position(|job| later(job).is_none()) {
                return Next::Job(queue.jobs.remove(index));
            }
            if rest.is_some_and(|rest| rest <= now) {
                return Next::Rest;
            }
            match queue.jobs.iter().filter_map(later).chain(rest).min() {
                Some(at) => {
                    self.wake.wait_until(&mut queue, at);
                }
                None => self.wake.wait(&mut queue),
            }
        }
    }
}

#[derive(Default)]
struct Workers {
    /// Draws every video as it came.
    plain: Worker,
    /// Draws those that are made better.
    workshop: Worker,
}

/// Owns the threads that use the graphics card. Dropping it stops them.
pub struct Renderer {
    workers: Arc<Workers>,
    threads: Vec<std::thread::JoinHandle<()>>,
    description: String,
    is_real: bool,
}

impl Renderer {
    pub fn new() -> Result<Self, RenderError> {
        let gpu = Gpu::new()?;
        let (description, is_real) = (gpu.description.clone(), gpu.is_real);
        let mut renderer = Self {
            workers: Arc::default(),
            threads: Vec::new(),
            description,
            is_real,
        };
        renderer.start("vibe-video", move |workers| {
            draw_plain(&workers.plain, gpu);
        })?;
        renderer.start("vibe-workshop", |workers| {
            Workshop::default().run(&workers.workshop);
        })?;
        Ok(renderer)
    }

    fn start(
        &mut self,
        name: &str,
        run: impl FnOnce(&Workers) + Send + 'static,
    ) -> Result<(), RenderError> {
        let workers = self.workers.clone();
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || run(&workers))
            .map_err(|e| RenderError::NoDevice(e.to_string()))?;
        self.threads.push(thread);
        Ok(())
    }

    /// Graphics card and API, for diagnostics.
    pub fn description(&self) -> &str {
        &self.description
    }

    /// For tests: whether this is a real graphics card. A program that pretends to be one shows
    /// every video, but makes none better.
    #[doc(hidden)]
    pub fn is_real(&self) -> bool {
        self.is_real
    }

    /// A new, empty video. `ready` runs on a render thread after each new picture.
    pub fn stream(
        &self,
        kind: OutputKind,
        ready: impl Fn() + Send + Sync + 'static,
    ) -> VideoStream {
        let id = {
            let mut queue = self.workers.plain.queue.lock();
            queue.next_id += 1;
            queue.next_id
        };
        VideoStream {
            shared: Arc::new(Shared {
                id,
                kind,
                slot: Mutex::default(),
                ready: Box::new(ready),
                workers: self.workers.clone(),
            }),
        }
    }

    /// For tests.
    #[doc(hidden)]
    pub fn cause(&self, trouble: Trouble) {
        self.workers.workshop.schedule(Job::Trouble(trouble));
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.workers.plain.stop();
        self.workers.workshop.stop();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

fn draw_plain(worker: &Worker, gpu: Gpu) {
    let mut gpu = Some(gpu);
    let mut converters: HashMap<u64, Converter> = HashMap::new();
    let mut retry_at = Instant::now();
    while let Next::Job(job) = worker.next(None) {
        let (stream, kind) = match job {
            Job::Forget(id) => {
                converters.remove(&id);
                continue;
            }
            Job::Draw(stream, kind) => (stream, kind),
            Job::Prepare(_) | Job::Trouble(_) => continue,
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
        let Some(work) = stream.begin(false, kind) else {
            continue;
        };
        let started = Instant::now();
        let converter = converters
            .entry(stream.id)
            .or_insert_with(|| Converter::new(gpu, stream.kind));
        let result = converter.draw(gpu, work.frame.as_ref(), work.view, None);
        stream.finish(work, result, milliseconds(started), None);
    }
}

fn milliseconds(since: Instant) -> f32 {
    since.elapsed().as_secs_f32() * 1_000.0
}

/// The thread that makes videos better. Its graphics device is open only while it is needed.
#[derive(Default)]
struct Workshop {
    open: Option<(Gpu, Tools)>,
    videos: HashMap<u64, Video>,
    /// How long a picture takes at least, in tests.
    slow: Duration,
}

struct Video {
    stream: Weak<Shared>,
    converter: Converter,
    effect: Effect,
}

impl Workshop {
    fn run(mut self, worker: &Worker) {
        let mut rest = None;
        loop {
            match worker.next(rest) {
                Next::Stop => return,
                Next::Rest => self.open = None,
                Next::Job(Job::Forget(id)) => {
                    self.videos.remove(&id);
                }
                Next::Job(Job::Prepare(stream)) => {
                    if let Some(stream) = stream.upgrade() {
                        self.prepare(&stream);
                    }
                }
                Next::Job(Job::Draw(stream, kind)) => {
                    if let Some(stream) = stream.upgrade() {
                        self.draw(&stream, kind);
                    }
                }
                Next::Job(Job::Trouble(Trouble::Slow(least))) => self.slow = least,
                Next::Job(Job::Trouble(Trouble::Lost)) => {
                    if let Some((gpu, _)) = &self.open {
                        gpu.device.destroy();
                    }
                }
            }
            rest = match (&self.open, self.videos.is_empty()) {
                (Some(_), true) => rest.or_else(|| Some(Instant::now() + REST)),
                _ => None,
            };
        }
    }

    /// Everything that a video needs before its first better picture.
    fn prepare(&mut self, stream: &Arc<Shared>) {
        self.videos.remove(&stream.id);
        let Some(purpose) = stream.slot.lock().purpose else {
            return;
        };
        if self.open.as_ref().is_some_and(|(gpu, _)| gpu.is_lost()) {
            self.close();
        }
        if self.open.is_none() {
            self.open = Gpu::new()
                .map_err(|error| tracing::warn!(%error, "no graphics device"))
                .ok()
                .filter(|gpu| gpu.is_real)
                .map(|gpu| (gpu, Tools::default()));
        }
        let Some((gpu, tools)) = &mut self.open else {
            stream.give_up(stream.slot.lock());
            return;
        };
        let video = Video {
            stream: Arc::downgrade(stream),
            converter: Converter::new(gpu, stream.kind),
            effect: Effect::new(gpu, tools, purpose),
        };
        self.videos.insert(stream.id, video);
        let mut slot = stream.slot.lock();
        // It may have been turned off meanwhile.
        if slot.purpose.is_some() {
            slot.in_workshop = true;
            let job = Job::Draw(Arc::downgrade(stream), Kind::Again);
            stream.workers.workshop.schedule(job);
        }
    }

    /// The device is gone, and everything on it.
    fn close(&mut self) {
        self.open = None;
        for (_, video) in self.videos.drain() {
            if let Some(stream) = video.stream.upgrade() {
                stream.give_up(stream.slot.lock());
            }
        }
    }

    fn draw(&mut self, stream: &Arc<Shared>, kind: Kind) {
        if self.open.as_ref().is_none_or(|(gpu, _)| gpu.is_lost()) {
            self.close();
        }
        let Some(work) = stream.begin(true, kind) else {
            return;
        };
        let (Some((gpu, tools)), Some(video)) = (&mut self.open, self.videos.get_mut(&stream.id))
        else {
            self.refuse(stream, work);
            return;
        };
        let started = Instant::now();
        let Some(purpose) = stream.slot.lock().purpose else {
            return;
        };
        let mut enhancing = Enhancing {
            effect: &mut video.effect,
            tools,
            purpose,
            mode: Mode::Starting,
        };
        let frame = work.frame.as_ref();
        let result = video
            .converter
            .draw(gpu, frame, work.view, Some(&mut enhancing));
        let mode = enhancing.mode;
        std::thread::sleep(self.slow.saturating_sub(started.elapsed()));
        let elapsed = milliseconds(started);
        if matches!(result, Err(ref error) if !matches!(error, RenderError::Busy)) {
            self.refuse(stream, work);
            return;
        }
        let (every, missed) = {
            let mut slot = stream.slot.lock();
            slot.busy = None;
            (
                slot.pace.every_ms.unwrap_or(1_000.0 / 30.0),
                slot.stats.replaced > work.replaced,
            )
        };
        let goes_on = !work.is_new || video.effect.observe(mode, elapsed, every, missed);
        stream.finish(work, result, elapsed, Some(mode));
        let slot = stream.slot.lock();
        if goes_on && slot.in_workshop {
            return;
        }
        self.videos.remove(&stream.id);
        if slot.in_workshop {
            tracing::info!("a video is too much to make better");
            stream.give_up(slot);
        }
    }

    /// The other thread draws this frame, and those that follow.
    fn refuse(&mut self, stream: &Arc<Shared>, work: Work) {
        self.videos.remove(&stream.id);
        let mut slot = stream.slot.lock();
        if work.number > slot.finished {
            slot.last = Some(work.frame);
        }
        if slot.in_workshop {
            stream.give_up(slot);
        }
    }
}
