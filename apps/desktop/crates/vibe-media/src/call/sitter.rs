//! This person in front of their camera, while somebody takes a photo of them.

use super::snap::{Photo, PhotoFailure, Subject};
use crate::feed::VideoFeed;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use vibe_photo::{Options, Still, merge};
use vibe_protocol::ParticipantId;

/// A camera that has just been turned on takes a moment.
const FIRST: Duration = Duration::from_secs(3);
/// So many frames are merged into one with less noise, if they come within this time.
const BURST: usize = 6;
const BURST_TIME: Duration = Duration::from_millis(400);

/// What photos are taken from, and whether they may be. One for all connections of a call.
#[derive(Default)]
pub(super) struct Sitter {
    allows: AtomicBool,
    camera: Mutex<Option<VideoFeed>>,
}

impl Sitter {
    /// Returns whether that is new.
    pub fn allow(&self, on: bool) -> bool {
        self.allows.swap(on, Ordering::SeqCst) != on
    }

    pub fn sit_for(&self, camera: Option<VideoFeed>) {
        *self.camera.lock() = camera;
    }
}

/// The same person for one of the others.
pub(super) struct Sitting {
    pub sitter: Arc<Sitter>,
    pub with: ParticipantId,
    /// Hears who has got a photo.
    pub taken: mpsc::UnboundedSender<ParticipantId>,
}

impl Subject for Sitting {
    fn allows(&self) -> bool {
        self.sitter.allows.load(Ordering::SeqCst)
    }

    fn take(&self) -> BoxFuture<'static, Result<Option<Photo>, PhotoFailure>> {
        let sitter = self.sitter.clone();
        async move {
            let Some(feed) = sitter.camera.lock().clone() else {
                return Ok(None);
            };
            let photo = tokio::task::spawn_blocking(move || shoot(&feed)).await;
            // Turned off meanwhile: that wins, whatever was seen before.
            if sitter.camera.lock().is_none() {
                return Ok(None);
            }
            photo.ok().flatten().map(Some).ok_or(PhotoFailure::Failed)
        }
        .boxed()
    }

    fn was_taken(&self) {
        let _ = self.taken.send(self.with.clone());
    }
}

/// The next frames of the camera, merged. Takes a moment.
fn shoot(feed: &VideoFeed) -> Option<Photo> {
    let frames = feed.watch();
    let first = Still::from_frame(&frames.recv_timeout(FIRST).ok()?)?;
    let until = Instant::now() + BURST_TIME;
    let mut stills = vec![first];
    while stills.len() < BURST
        && let Ok(frame) = frames.recv_timeout(until.saturating_duration_since(Instant::now()))
    {
        // Converted at once: a camera stops when too many of its own buffers are kept.
        let still = Still::from_frame(&frame);
        let same =
            |still: &Still| (still.width, still.height) == (stills[0].width, stills[0].height);
        stills.extend(still.filter(same));
    }
    drop(frames);
    let picture = match merge(&stills, Options::default()) {
        Ok(merged) => merged.picture,
        Err(_) => stills.swap_remove(0),
    };
    Some(Photo {
        jpeg: picture.to_jpeg().ok()?,
        width: picture.width,
        height: picture.height,
    })
}
