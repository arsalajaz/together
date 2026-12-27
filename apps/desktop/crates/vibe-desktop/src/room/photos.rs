//! Photos of the others in the call, and the notice when somebody took one of this person.

use super::call::Phase;
use super::{RoomView, Sheet};
use crate::photos::{Developed, Version, enlarge, save};
use crate::preferences::{choose, preferences};
use crate::words;
use gpui::{App, AppContext as _, Context, RenderImage, SharedString, Task, Window};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use vibe_media::{CallPhase, PhotoFailure};
use vibe_protocol::ParticipantId;

const NOTICE: Duration = Duration::from_secs(4);
const PROBLEM: Duration = Duration::from_secs(6);
/// A little longer than it lasts, so that a tile that is drawn anew does not flash again.
const FLASH: Duration = Duration::from_millis(700);

pub enum State {
    Taking,
    /// Why there is none. Goes away by itself.
    Failed(SharedString),
    Ready(Developed),
}

/// A photo that this person took, or tried to take.
pub struct Shot {
    pub id: u64,
    pub of: ParticipantId,
    /// It stays when they leave, or change their name.
    pub name: SharedString,
    /// Milliseconds since 1970.
    taken_at: u64,
    pub state: State,
    /// The version that was saved last, while that is the one that is shown.
    pub saved: bool,
    /// Why it was not saved.
    pub problem: Option<SharedString>,
    saving: bool,
    _work: Task<()>,
}

impl Shot {
    pub fn photo(&self) -> Option<&Developed> {
        match &self.state {
            State::Ready(photo) => Some(photo),
            _ => None,
        }
    }
}

/// In memory only, and gone with the room.
#[derive(Default)]
pub struct Photos {
    /// The newest comes first.
    pub shots: Vec<Shot>,
    /// Counts up.
    last_id: u64,
    /// Whose tile flashes now.
    flashes: Vec<(ParticipantId, u64, Task<()>)>,
    /// Who took a photo of this person a moment ago.
    pub taken_by: Option<SharedString>,
    noticing: Option<Task<()>>,
    /// The one that is looked at closely.
    large: Option<(u64, Version, Arc<RenderImage>)>,
    enlarging: Option<Task<()>>,
    /// Where the last one was saved.
    folder: Option<PathBuf>,
}

impl Photos {
    fn shot(&mut self, id: u64) -> Option<&mut Shot> {
        self.shots.iter_mut().find(|shot| shot.id == id)
    }

    pub fn is_taking(&self, of: &ParticipantId) -> bool {
        let taking = |shot: &Shot| shot.of == *of && matches!(shot.state, State::Taking);
        self.shots.iter().any(taking)
    }

    /// Another number for each flash.
    pub fn flash_of(&self, id: &ParticipantId) -> Option<u64> {
        let flash = self.flashes.iter().find(|(whose, ..)| whose == id);
        flash.map(|(_, number, _)| *number)
    }

    /// The photo in the size in which it can be looked at. The small one until it is there.
    pub fn picture(&self, shot: &Shot) -> Option<Arc<RenderImage>> {
        let photo = shot.photo()?;
        match &self.large {
            Some((id, version, picture)) if (*id, *version) == (shot.id, photo.shown) => {
                Some(picture.clone())
            }
            _ => Some(photo.print()?.small.clone()),
        }
    }

    /// Gives back what the pictures take on the graphics card, too.
    pub fn clear(&mut self, cx: &mut App) {
        for shot in std::mem::take(&mut self.shots) {
            forget(&shot, cx);
        }
        self.forget_large(cx);
        self.flashes.clear();
        self.taken_by = None;
    }

    fn forget_large(&mut self, cx: &mut App) {
        self.enlarging = None;
        if let Some((.., picture)) = self.large.take() {
            cx.drop_image(picture, None);
        }
    }
}

fn forget(shot: &Shot, cx: &mut App) {
    for print in shot.photo().iter().flat_map(|photo| &photo.prints) {
        cx.drop_image(print.small.clone(), None);
    }
}

impl RoomView {
    /// Only when it can work: they are connected directly, let others do it, and their camera
    /// is on.
    pub(super) fn can_photograph(&self, id: &ParticipantId) -> bool {
        let member = self
            .call
            .view()
            .and_then(|view| view.members.iter().find(|member| member.id == *id));
        member.is_some_and(|m| m.photos && m.video && m.phase == CallPhase::Connected)
    }

    pub(super) fn take_photo(&mut self, of: &ParticipantId, cx: &mut Context<Self>) {
        let Phase::In(call, _) = &self.call.phase else {
            return;
        };
        if self.photos.is_taking(of) {
            return;
        }
        let asked = self.core.runtime.run({
            let (call, of) = (call.clone(), of.clone());
            async move {
                let photo = call.take_photo(&of).await?;
                drop(call); // It may be over before the photo is ready.
                let work = tokio::task::spawn_blocking(move || Developed::new(photo));
                let developed = work.await.ok().and_then(Result::ok);
                developed.ok_or(PhotoFailure::Failed)
            }
        });
        self.photos.last_id += 1;
        let id = self.photos.last_id;
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let shot = Shot {
            id,
            of: of.clone(),
            name: words::name_of(&self.room, of).to_owned().into(),
            taken_at: now.map_or(0, |now| now.as_millis() as u64),
            state: State::Taking,
            saved: false,
            problem: None,
            saving: false,
            _work: cx.spawn(async move |this, cx| {
                let result = asked.await.unwrap_or(Err(PhotoFailure::Failed));
                let failed = result.is_err();
                let _ = this.update(cx, |this, cx| {
                    let Some(shot) = this.photos.shot(id) else {
                        return;
                    };
                    shot.state = match result {
                        Ok(photo) => State::Ready(photo),
                        Err(why) => State::Failed(words::no_photo(why, &shot.name).into()),
                    };
                    cx.notify();
                });
                if failed {
                    cx.background_executor().timer(PROBLEM).await;
                    let _ = this.update(cx, |this, cx| this.discard_photo(id, cx));
                }
            }),
        };
        self.photos.shots.insert(0, shot);
        self.flash(of, id, cx);
        cx.notify();
    }

    fn flash(&mut self, whose: &ParticipantId, number: u64, cx: &mut Context<Self>) {
        let flash = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FLASH).await;
            let _ = this.update(cx, |this, cx| {
                this.photos.flashes.retain(|(_, other, _)| *other != number);
                cx.notify();
            });
        });
        self.photos.flashes.retain(|(other, ..)| other != whose);
        self.photos.flashes.push((whose.clone(), number, flash));
    }

    pub(super) fn discard_photo(&mut self, id: u64, cx: &mut Context<Self>) {
        let shots = &mut self.photos.shots;
        let Some(index) = shots.iter().position(|shot| shot.id == id) else {
            return;
        };
        let shot = shots.remove(index);
        forget(&shot, cx);
        cx.notify();
    }

    // --- Looking at one ---------------------------------------------------------------------------

    pub(super) fn open_photo(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.open_sheet(Sheet::Photo(id), window, cx);
        self.enlarge_photo(id, cx);
    }

    /// Closing a sheet leads here.
    pub(super) fn close_photo(&mut self, cx: &mut Context<Self>) {
        self.photos.forget_large(cx);
    }

    pub(super) fn show_version(&mut self, id: u64, version: Version, cx: &mut Context<Self>) {
        let Some(shot) = self.photos.shot(id) else {
            return;
        };
        if let State::Ready(photo) = &mut shot.state
            && photo.shown != version
        {
            photo.show(version);
            (shot.saved, shot.problem) = (false, None);
            self.enlarge_photo(id, cx);
            cx.notify();
        }
    }

    fn enlarge_photo(&mut self, id: u64, cx: &mut Context<Self>) {
        let photo = self.photos.shot(id).and_then(|shot| shot.photo());
        let Some(print) = photo.and_then(Developed::print) else {
            return;
        };
        let (version, jpeg) = (print.version, print.jpeg.clone());
        let picture = cx.background_spawn(async move { enlarge(&jpeg) });
        self.photos.enlarging = Some(cx.spawn(async move |this, cx| {
            let Ok(picture) = picture.await else {
                return; // The small one stays.
            };
            let _ = this.update(cx, |this, cx| {
                if let Some((.., old)) = this.photos.large.replace((id, version, picture)) {
                    cx.drop_image(old, None);
                }
                cx.notify();
            });
        }));
    }

    /// Saves the version that is shown, and nothing else, where the person wants it.
    pub(super) fn save_photo(&mut self, id: u64, cx: &mut Context<Self>) {
        let folder = self.photos.folder.clone();
        let Some(shot) = self.photos.shot(id).filter(|shot| !shot.saving) else {
            return;
        };
        let Some(photo) = shot.photo() else {
            return;
        };
        let Some(print) = photo.print() else {
            return;
        };
        let (version, jpeg) = (print.version, print.jpeg.clone());
        let name = photo.file_name(&shot.name, shot.taken_at);
        shot.saving = true;
        let saving = save(&name, folder.as_deref(), jpeg, cx);
        cx.spawn(async move |this, cx| {
            let saved = saving.await;
            let _ = this.update(cx, |this, cx| {
                let looking = this.sheet == Some(Sheet::Photo(id));
                let mut complaint = None;
                if let Some(Ok(path)) = &saved {
                    this.photos.folder = path.parent().map(Into::into);
                }
                if let Some(shot) = this.photos.shot(id) {
                    shot.saving = false;
                    let shown = shot.photo().map(|photo| photo.shown) == Some(version);
                    match &saved {
                        None => {}
                        Some(Ok(_)) => {
                            shot.saved |= shown;
                            shot.problem = None;
                        }
                        Some(Err(error)) => {
                            shot.saved = false;
                            tracing::warn!(kind = %error.kind(), "a photo was not saved");
                            complaint = Some(words::PHOTO_NOT_SAVED);
                        }
                    }
                    if looking && let Some(text) = complaint.take() {
                        shot.problem = Some(text.into());
                    }
                }
                if let Some(text) = complaint {
                    this.complain(text, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    // --- Photos of this person --------------------------------------------------------------------

    pub(super) fn toggle_photos_allowed(&mut self, cx: &mut Context<Self>) {
        choose(cx, |now| now.call_allow_photos = !now.call_allow_photos);
        if let Phase::In(call, _) = &self.call.phase {
            call.allow_photos(preferences(cx).call_allow_photos);
        }
        cx.notify();
    }

    pub(super) fn was_photographed(&mut self, by: &ParticipantId, cx: &mut Context<Self>) {
        self.photos.taken_by = Some(words::name_of(&self.room, by).to_owned().into());
        self.photos.noticing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTICE).await;
            let _ = this.update(cx, |this, cx| {
                this.photos.taken_by = None;
                cx.notify();
            });
        }));
        cx.notify();
    }
}
