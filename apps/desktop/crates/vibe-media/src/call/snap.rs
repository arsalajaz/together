//! Photos of members, as in FaceTime. One member asks. The other member's app takes a still from
//! its own camera, at the size that the camera has, and sends it back over the direct connection
//! of the two. It never passes through a server, and it skips the video encoder. Counterpart of
//! `packages/webrtc/src/snap.ts`.
//!
//! The offering side of a connection opens the channel, and the answering side takes it over.
//! Each side then says hello: that it understands photos, and whether this member lets others
//! take photos of them. An older app never says hello, so photos stay unavailable with it.

use futures_util::future::BoxFuture;
use libwebrtc::data_channel::{DataChannel, DataChannelState};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use vibe_client::random_id;
use vibe_photo::{MAX_BYTES, MAX_SIDE};

pub(crate) const CHANNEL: &str = "vibe-snap";
const PROTOCOL: u8 = 1;

/// What every browser accepts as one message.
const CHUNK: usize = 16 * 1024;
/// Nothing more is queued above the first, and it goes on below the second.
const HIGH_WATER: u64 = 1024 * 1024;
const LOW_WATER: u64 = 256 * 1024;
/// A request fails when nothing about it arrives for this long.
const PATIENCE: Duration = Duration::from_secs(15);
/// Nobody gets more than one photo in this time.
const SPACING: Duration = Duration::from_millis(750);

/// A JPEG, as the other member's camera saw them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Photo {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Why there is no photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PhotoFailure {
    /// There is no direct connection to them, or their app takes no photos.
    #[error("no photos can be taken of this member now")]
    Unavailable,
    #[error("this member turned off photos of themselves")]
    NotAllowed,
    #[error("the camera of this member is off")]
    CameraOff,
    /// The camera, the connection or the transfer.
    #[error("the photo did not arrive")]
    Failed,
}

/// The member whom others take photos of: this one.
pub(super) trait Subject: Send + Sync + 'static {
    /// Whether they let others do it, right now.
    fn allows(&self) -> bool;
    /// `None` while the camera is off.
    fn take(&self) -> BoxFuture<'static, Result<Option<Photo>, PhotoFailure>>;
    /// Somebody has just got one.
    fn was_taken(&self);
}

/// What this needs of a data channel. Tests pretend one.
pub(super) trait Wire: Send + Sync + 'static {
    fn is_open(&self) -> bool;
    fn send(&self, data: &[u8], binary: bool) -> bool;
    /// Bytes that have not left yet.
    fn waiting(&self) -> u64;
    fn close(&self);
}

impl Wire for DataChannel {
    fn is_open(&self) -> bool {
        self.state() == DataChannelState::Open
    }

    fn send(&self, data: &[u8], binary: bool) -> bool {
        Self::send(self, data, binary).is_ok()
    }

    fn waiting(&self) -> u64 {
        self.buffered_amount()
    }

    fn close(&self) {
        self.on_message(None);
        self.on_state_change(None);
        self.on_buffered_amount_change(None);
        Self::close(self);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Reason {
    NotAllowed,
    CameraOff,
    Busy,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "kebab-case")]
enum Message {
    Hello {
        v: serde_json::Number,
        photos: bool,
    },
    Snap {
        id: String,
    },
    Decline {
        id: String,
        reason: Reason,
    },
    Photo {
        id: String,
        size: usize,
        width: u32,
        height: u32,
        r#type: String,
    },
    End {
        id: String,
    },
}

const JPEG: &str = "image/jpeg";

/// Anything unexpected is ignored.
fn parse(text: &str) -> Option<Message> {
    let message: Message = serde_json::from_str(text).ok()?;
    let is_id = |id: &str| {
        (1..=64).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    };
    let is_side = |side: u32| (1..=MAX_SIDE).contains(&side);
    let valid = match &message {
        Message::Hello { .. } => true,
        Message::Snap { id } | Message::End { id } | Message::Decline { id, .. } => is_id(id),
        Message::Photo {
            id,
            size,
            width,
            height,
            r#type,
        } => {
            is_id(id)
                && (1..=MAX_BYTES).contains(size)
                && is_side(*width)
                && is_side(*height)
                && r#type == JPEG
        }
    };
    valid.then_some(message)
}

type Answer = Result<Photo, PhotoFailure>;

enum Event {
    Opened,
    Closed,
    Text(String),
    Bytes(Vec<u8>),
    /// Some of what waited has left.
    Sent,
    /// The choice of this member changed.
    Hello,
    Ask(oneshot::Sender<Answer>),
    Taken(String, Result<Option<Photo>, PhotoFailure>),
}

/// What the other member said last.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Theirs {
    Nothing,
    No,
    Yes,
}

/// Photos over one connection, in both directions. Requests come only from the other end of it,
/// so a call knows who took each photo. Dropping it closes the channel, and requests in progress
/// fail.
pub(super) struct SnapLink {
    wire: Arc<dyn Wire>,
    events: mpsc::UnboundedSender<Event>,
    theirs: Arc<AtomicU8>,
}

impl SnapLink {
    pub fn over(channel: DataChannel, subject: Arc<dyn Subject>) -> Self {
        let link = Self::new(Arc::new(channel.clone()), subject);
        channel.on_state_change(Some(Box::new({
            let events = link.events.clone();
            move |state| {
                let _ = events.send(match state {
                    DataChannelState::Open => Event::Opened,
                    DataChannelState::Connecting => return,
                    _ => Event::Closed,
                });
            }
        })));
        channel.on_buffered_amount_change(Some(Box::new({
            let events = link.events.clone();
            move |_| {
                let _ = events.send(Event::Sent);
            }
        })));
        channel.on_message(Some(Box::new({
            let events = link.events.clone();
            move |message| {
                let _ = events.send(if message.binary {
                    Event::Bytes(message.data.to_vec())
                } else {
                    Event::Text(String::from_utf8_lossy(message.data).into_owned())
                });
            }
        })));
        if channel.state() == DataChannelState::Open {
            let _ = link.events.send(Event::Opened); // It was before anybody listened.
        }
        link
    }

    fn new(wire: Arc<dyn Wire>, subject: Arc<dyn Subject>) -> Self {
        let (events, queue) = mpsc::unbounded_channel();
        let theirs = Arc::new(AtomicU8::new(Theirs::Nothing as u8));
        let worker = Worker {
            wire: wire.clone(),
            subject,
            events: events.downgrade(),
            theirs: theirs.clone(),
            asked: HashMap::new(),
            arriving: None,
            outgoing: VecDeque::new(),
            is_full: false,
            is_taking: false,
            last_taken: None,
        };
        tokio::spawn(worker.run(queue));
        Self {
            wire,
            events,
            theirs,
        }
    }

    /// Whether the other member can be asked for a photo now.
    pub fn is_available(&self) -> bool {
        self.theirs.load(Ordering::Relaxed) == Theirs::Yes as u8 && self.wire.is_open()
    }

    /// Says hello again, after the choice of this member changed.
    pub fn hello(&self) {
        let _ = self.events.send(Event::Hello);
    }

    /// Asks the other member's app for a photo. The answer always comes.
    pub fn ask(&self, answer: oneshot::Sender<Answer>) {
        if let Err(mpsc::error::SendError(Event::Ask(answer))) =
            self.events.send(Event::Ask(answer))
        {
            let _ = answer.send(Err(PhotoFailure::Unavailable));
        }
    }
}

impl Drop for SnapLink {
    fn drop(&mut self) {
        self.wire.close();
        let _ = self.events.send(Event::Closed);
    }
}

struct Asked {
    answer: oneshot::Sender<Answer>,
    until: Instant,
}

struct Arriving {
    id: String,
    size: usize,
    width: u32,
    height: u32,
    jpeg: Vec<u8>,
}

/// A photo on its way to the other member.
struct Outgoing {
    id: String,
    photo: Photo,
    /// How much of it was sent. `None` until it was announced.
    sent: Option<usize>,
}

struct Worker {
    wire: Arc<dyn Wire>,
    subject: Arc<dyn Subject>,
    events: mpsc::WeakUnboundedSender<Event>,
    theirs: Arc<AtomicU8>,
    asked: HashMap<String, Asked>,
    arriving: Option<Arriving>,
    /// One after another, so that their parts never mix.
    outgoing: VecDeque<Outgoing>,
    /// Too much waits to be sent.
    is_full: bool,
    is_taking: bool,
    last_taken: Option<Instant>,
}

impl Worker {
    async fn run(mut self, mut queue: mpsc::UnboundedReceiver<Event>) {
        loop {
            let first = self.asked.values().map(|asked| asked.until).min();
            let expired = async {
                match first {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                event = queue.recv() => match event {
                    None | Some(Event::Closed) => break,
                    Some(event) => self.handle(event),
                },
                () = expired => {
                    let now = Instant::now();
                    let late = self.asked.iter().filter(|(_, asked)| asked.until <= now);
                    for id in late.map(|(id, _)| id.clone()).collect::<Vec<_>>() {
                        self.fail(&id, PhotoFailure::Failed);
                    }
                }
            }
            self.send_photos();
        }
        self.theirs.store(Theirs::Nothing as u8, Ordering::Relaxed);
        for (_, asked) in self.asked.drain() {
            let _ = asked.answer.send(Err(PhotoFailure::Failed));
        }
        // Whoever asks from now on learns it, too.
        queue.close();
        while let Some(event) = queue.recv().await {
            if let Event::Ask(answer) = event {
                let _ = answer.send(Err(PhotoFailure::Unavailable));
            }
        }
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Closed | Event::Sent => {}
            Event::Opened | Event::Hello => {
                self.say(&Message::Hello {
                    v: PROTOCOL.into(),
                    photos: self.subject.allows(),
                });
            }
            Event::Text(text) => {
                if let Some(message) = parse(&text) {
                    self.hear(message);
                }
            }
            Event::Bytes(bytes) => self.collect(&bytes),
            Event::Ask(answer) => self.ask(answer),
            Event::Taken(id, taken) => self.answer(id, taken),
        }
    }

    fn say(&self, message: &Message) -> bool {
        let text = serde_json::to_string(message).unwrap_or_default();
        self.wire.is_open() && self.wire.send(text.as_bytes(), false)
    }

    fn hear(&mut self, message: Message) {
        match message {
            Message::Hello { photos, .. } => {
                let theirs = if photos { Theirs::Yes } else { Theirs::No };
                self.theirs.store(theirs as u8, Ordering::Relaxed);
            }
            Message::Snap { id } => self.take(id),
            Message::Decline { id, reason } => {
                let failure = match reason {
                    Reason::NotAllowed => PhotoFailure::NotAllowed,
                    Reason::CameraOff => PhotoFailure::CameraOff,
                    Reason::Busy | Reason::Failed => PhotoFailure::Failed,
                };
                self.fail(&id, failure);
            }
            Message::Photo {
                id,
                size,
                width,
                height,
                ..
            } => {
                // A photo that is still arriving is broken by a new one: never mix the two.
                if let Some(broken) = self.arriving.take() {
                    self.fail(&broken.id, PhotoFailure::Failed);
                }
                if self.has_news(&id) {
                    self.arriving = Some(Arriving {
                        id,
                        size,
                        width,
                        height,
                        jpeg: Vec::new(), // Not as large as they say, but as what comes.
                    });
                }
            }
            Message::End { id } => self.finish(&id),
        }
    }

    // --- Photos of the other member -------------------------------------------------------

    fn ask(&mut self, answer: oneshot::Sender<Answer>) {
        let theirs = self.theirs.load(Ordering::Relaxed);
        let id = random_id(9);
        let refusal = if theirs == Theirs::No as u8 {
            Some(PhotoFailure::NotAllowed)
        } else if theirs != Theirs::Yes as u8 || !self.say(&Message::Snap { id: id.clone() }) {
            Some(PhotoFailure::Unavailable)
        } else {
            None
        };
        if let Some(failure) = refusal {
            let _ = answer.send(Err(failure));
            return;
        }
        let until = Instant::now() + PATIENCE;
        self.asked.insert(id, Asked { answer, until });
    }

    /// Something about a request arrived: its time starts again. False if nobody asked for it.
    fn has_news(&mut self, id: &str) -> bool {
        let asked = self.asked.get_mut(id);
        asked
            .map(|asked| asked.until = Instant::now() + PATIENCE)
            .is_some()
    }

    fn collect(&mut self, bytes: &[u8]) {
        let Some(arriving) = &mut self.arriving else {
            return;
        };
        let id = arriving.id.clone();
        if arriving.jpeg.len() + bytes.len() > arriving.size {
            self.fail(&id, PhotoFailure::Failed); // More than was announced.
            return;
        }
        arriving.jpeg.extend_from_slice(bytes);
        self.has_news(&id);
    }

    fn finish(&mut self, id: &str) {
        let Some(arrived) = self.arriving.take_if(|arriving| arriving.id == id) else {
            return;
        };
        if arrived.jpeg.len() != arrived.size || !arrived.jpeg.starts_with(&[0xff, 0xd8, 0xff]) {
            self.fail(id, PhotoFailure::Failed);
        } else if let Some(asked) = self.asked.remove(id) {
            let _ = asked.answer.send(Ok(Photo {
                jpeg: arrived.jpeg,
                width: arrived.width,
                height: arrived.height,
            }));
        }
    }

    fn fail(&mut self, id: &str, failure: PhotoFailure) {
        self.arriving.take_if(|arriving| arriving.id == id);
        if let Some(asked) = self.asked.remove(id) {
            let _ = asked.answer.send(Err(failure));
        }
    }

    // --- Photos of this member ------------------------------------------------------------

    fn take(&mut self, id: String) {
        let too_soon = self.last_taken.is_some_and(|at| at.elapsed() < SPACING);
        let refusal = if !self.subject.allows() {
            Some(Reason::NotAllowed)
        } else if self.is_taking || too_soon {
            Some(Reason::Busy)
        } else {
            None
        };
        if let Some(reason) = refusal {
            self.say(&Message::Decline { id, reason });
            return;
        }
        let Some(events) = self.events.upgrade() else {
            return;
        };
        (self.is_taking, self.last_taken) = (true, Some(Instant::now()));
        let photo = self.subject.take();
        tokio::spawn(async move {
            let _ = events.send(Event::Taken(id, photo.await));
        });
    }

    fn answer(&mut self, id: String, taken: Result<Option<Photo>, PhotoFailure>) {
        self.is_taking = false;
        // The choice may have changed while the camera was read.
        let photo = match taken {
            _ if !self.subject.allows() => Err(Reason::NotAllowed),
            Ok(None) => Err(Reason::CameraOff),
            Ok(Some(photo)) if (1..=MAX_BYTES).contains(&photo.jpeg.len()) => Ok(photo),
            Ok(Some(_)) | Err(_) => Err(Reason::Failed),
        };
        match photo {
            Err(reason) => {
                self.say(&Message::Decline { id, reason });
            }
            Ok(photo) => {
                self.subject.was_taken();
                self.outgoing.push_back(Outgoing {
                    id,
                    photo,
                    sent: None,
                });
            }
        }
    }

    /// Sends as much as there is room for. More room is an event, which leads here again.
    fn send_photos(&mut self) {
        while let Some(mut outgoing) = self.outgoing.pop_front() {
            let Photo {
                jpeg,
                width,
                height,
            } = &outgoing.photo;
            let mut sent = match outgoing.sent {
                Some(sent) => sent,
                None => {
                    let announced = self.say(&Message::Photo {
                        id: outgoing.id.clone(),
                        size: jpeg.len(),
                        width: *width,
                        height: *height,
                        r#type: JPEG.into(),
                    });
                    if !announced {
                        continue;
                    }
                    0
                }
            };
            while sent < jpeg.len() {
                let limit = if self.is_full { LOW_WATER } else { HIGH_WATER };
                self.is_full = self.wire.waiting() > limit;
                if self.is_full {
                    outgoing.sent = Some(sent);
                    self.outgoing.push_front(outgoing);
                    return;
                }
                let end = jpeg.len().min(sent + CHUNK);
                if !self.wire.send(&jpeg[sent..end], true) {
                    tracing::debug!("the channel for photos stopped in the middle of one");
                    self.outgoing.clear();
                    return;
                }
                sent = end;
            }
            self.say(&Message::End { id: outgoing.id });
        }
    }
}

#[cfg(test)]
#[path = "snap_tests.rs"]
mod tests;
