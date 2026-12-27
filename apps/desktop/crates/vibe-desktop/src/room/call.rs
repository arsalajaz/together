//! The call: before it, in it, and out of it.

use super::demand::Demand;
use super::notices::Subject;
use super::popouts::Popout;
use super::{RoomView, Sheet};
use crate::core::Core;
use crate::preferences::{choose, preferences};
use crate::ui::video::{ModeChanged, VideoView};
use crate::words;
use gpui::{App, AppContext as _, Context, Entity, SharedString, Task, Window, px};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use vibe_media::{Call, CallEnd, CallSinks, CallView, Joining, LinkStats, MediaError, VideoSink};
use vibe_protocol::ParticipantId;
use vibe_protocol::room::CallTransport;
use vibe_render::{Broadcast, Mode};

/// Rounded corners of the people's videos.
pub const TILE_RADIUS: f32 = 16.0;

/// Everybody's pictures, from the engine's threads to wherever the interface shows them.
#[derive(Default)]
pub struct Pictures(Mutex<HashMap<ParticipantId, Arc<Broadcast>>>);

impl Pictures {
    pub fn of(&self, id: &ParticipantId) -> Arc<Broadcast> {
        self.0.lock().entry(id.clone()).or_default().clone()
    }
}

impl CallSinks for Pictures {
    fn video(&self, member: &ParticipantId) -> Arc<dyn VideoSink> {
        self.of(member)
    }
}

/// Everybody else, in one window.
#[derive(Default)]
pub struct Faces(HashMap<ParticipantId, Entity<VideoView>>);

impl Faces {
    pub fn of(&self, id: &ParticipantId) -> Option<&Entity<VideoView>> {
        self.0.get(id)
    }

    pub fn follow(
        &mut self,
        view: &CallView,
        pictures: &Pictures,
        core: &Core,
        cx: &mut Context<RoomView>,
    ) {
        let faces = &mut self.0;
        faces.retain(|id, _| view.members.iter().any(|member| member.id == *id));
        for member in &view.members {
            faces.entry(member.id.clone()).or_insert_with(|| {
                let face = cx.new(|cx| VideoView::tile(&core.renderer, false, px(TILE_RADIUS), cx));
                pictures.of(&member.id).show_in(face.read(cx).stream());
                cx.subscribe(&face, |_, _, _: &ModeChanged, cx| cx.notify())
                    .detach();
                face
            });
        }
    }
}

pub enum Phase {
    Out,
    Joining,
    In(Arc<Call>, CallView),
    /// The room does not know yet. Joining now could cross with it.
    Leaving,
}

pub struct CallPart {
    pub phase: Phase,
    /// Why joining did not work, for the lobby.
    pub problem: Option<SharedString>,
    pub faces: Faces,
    /// How well each of the others is heard and seen, and hears and sees this person.
    readings: Vec<(ParticipantId, LinkStats)>,
    measuring: Option<Task<()>>,
    pub demand: Demand,
    pub pictures: Arc<Pictures>,
    work: Option<Task<()>>,
}

impl CallPart {
    pub fn new() -> Self {
        Self {
            phase: Phase::Out,
            problem: None,
            faces: Faces::default(),
            readings: Vec::new(),
            measuring: None,
            demand: Demand::default(),
            pictures: Arc::default(),
            work: None,
        }
    }

    pub fn is_in(&self) -> bool {
        matches!(self.phase, Phase::In(..))
    }

    /// On the way into the call, or in it.
    pub fn is_joining(&self) -> bool {
        matches!(self.phase, Phase::Joining | Phase::In(..))
    }

    pub fn view(&self) -> Option<&CallView> {
        match &self.phase {
            Phase::In(_, view) => Some(view),
            _ => None,
        }
    }

    pub fn readings_of(&self, id: &ParticipantId) -> Option<&LinkStats> {
        let found = self.readings.iter().find(|(whose, _)| whose == id);
        found.map(|(_, stats)| stats)
    }

    pub fn take(&mut self) -> Option<Arc<Call>> {
        self.work = None;
        match std::mem::replace(&mut self.phase, Phase::Leaving) {
            Phase::In(call, _) => Some(call),
            _ => None,
        }
    }
}

impl RoomView {
    pub(super) fn toggle_camera_enhancement(&mut self, cx: &mut Context<Self>) {
        let on = !preferences(cx).enhance_cameras;
        choose(cx, |now| now.enhance_cameras = on);
        cx.notify();
    }

    /// What is done to somebody's camera in the room. `None`: there is no picture of them.
    pub(super) fn enhanced_camera(&self, id: &ParticipantId, cx: &App) -> Option<Mode> {
        let member = self.call.view()?.members.iter().find(|one| one.id == *id)?;
        let face = self.call.faces.of(id)?;
        (member.video && !member.paused).then(|| face.read(cx).mode())
    }

    /// Only something that a newer server came up with is not.
    fn is_call_supported(&self) -> bool {
        self.room.call.transport != CallTransport::Unknown
    }

    /// `seen`: with the camera on. Otherwise it is as it was the last time.
    pub(super) fn open_lobby(&mut self, seen: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.call.phase, Phase::Out) || self.leaving {
            return;
        }
        if !self.is_call_supported() {
            self.inform(words::UNSUPPORTED_CALL, cx);
            return;
        }
        if seen && !self.is_audio_only(cx) {
            choose(cx, |now| now.call_camera = true);
        }
        self.dismiss_notice(Subject::Call, cx);
        self.open_sheet(Sheet::Lobby, window, cx);
        self.prepare_gear(cx);
    }

    pub(super) fn join_call(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.call.phase, Phase::Out) {
            return;
        }
        self.call.phase = Phase::Joining;
        self.call.problem = None;
        let core = self.core.clone();
        let pictures = self.call.pictures.clone();
        // What is still being opened follows when it is there.
        let (microphone, camera) = self.hand_over_gear();
        let joining = Joining {
            microphone,
            microphone_on: self.gear.wanted.microphone,
            camera,
            mode: preferences(cx).call_mode,
            photos: preferences(cx).call_allow_photos,
        };
        self.call.work = Some(cx.spawn_in(window, async move |this, cx| {
            let (engine, client) = (core.engine.clone(), core.client.clone());
            let joining = core
                .runtime
                .run(async move { Call::join(&engine, &client, joining, pictures).await });
            let call = match joining.await.unwrap_or(Err(MediaError::Ended)) {
                Ok(call) => Arc::new(call),
                Err(error) => {
                    let _ = this.update(cx, |this, cx| this.not_joined(&error, cx));
                    return;
                }
            };
            let mut views = call.view();
            let view = views.borrow_and_update().clone();
            let shown = this.update_in(cx, |this, window, cx| {
                let readings = Self::mirror(call.readings(), cx, |this, readings, _| {
                    this.call.readings = readings;
                });
                this.call.measuring = Some(readings);
                // Both can be changed until the very end.
                call.set_mode(preferences(cx).call_mode);
                call.allow_photos(preferences(cx).call_allow_photos);
                this.call.phase = Phase::In(call, CallView::default());
                this.follow_sight(cx);
                this.show_call(view, cx);
                this.settle_microphone(cx);
                this.settle_camera(cx);
                if this.sheet == Some(Sheet::Lobby) {
                    this.finish_sheet(window, cx);
                }
                this.update_awake();
            });
            if shown.is_err() {
                return;
            }
            while views.changed().await.is_ok() {
                let view = views.borrow_and_update().clone();
                let over = this.update(cx, |this, cx| this.show_call(view, cx));
                if over.unwrap_or(true) {
                    return;
                }
            }
        }));
        cx.notify();
    }

    fn not_joined(&mut self, error: &MediaError, cx: &mut Context<Self>) {
        self.call_over(cx);
        let text = words::media_error(error);
        if self.sheet == Some(Sheet::Lobby) {
            self.call.problem = Some(text.into());
            self.prepare_gear(cx);
        } else {
            self.complain(text, cx);
        }
    }

    /// Returns whether the call is over.
    fn show_call(&mut self, view: CallView, cx: &mut Context<Self>) -> bool {
        cx.notify();
        if let Some(ended) = view.ended {
            self.call_over(cx);
            match ended {
                CallEnd::Left => {}
                CallEnd::Room => self.inform("The call has ended.", cx),
                CallEnd::Unsupported => self.inform(words::UNSUPPORTED_CALL, cx),
            }
            return true;
        }
        let core = self.core.clone();
        self.call
            .faces
            .follow(&view, &self.call.pictures, &core, cx);
        if let Some(popped) = &mut self.popouts.call {
            popped
                .picture
                .faces
                .follow(&view, &self.call.pictures, &core, cx);
        }
        if let Phase::In(_, shown) = &mut self.call.phase {
            let now = view.microphone.clone();
            let before = std::mem::replace(shown, view);
            let strained = before.strain < shown.strain || !before.unreachable && shown.unreachable;
            let photo = shown.photographed.clone();
            if let Some((by, _)) = photo.filter(|now| before.photographed.as_ref() != Some(now)) {
                self.was_photographed(&by, cx);
            }
            self.follow_microphone(before.microphone, now, cx);
            if strained {
                // The controls may be hidden, and what it means for the call with them.
                self.touch(cx);
            }
        }
        self.follow_speaker(cx);
        false
    }

    fn call_over(&mut self, cx: &mut Context<Self>) {
        self.call.phase = Phase::Out;
        self.release_gear();
        self.forget_seating();
        self.call.measuring = None;
        self.call.demand = Demand::default();
        self.call.readings.clear();
        self.call.faces.0.clear();
        self.call.pictures.0.lock().clear();
        self.close_popout(Popout::Call, cx);
        self.update_awake();
        self.touch(cx);
        cx.notify();
    }

    pub(super) fn leave_call(&mut self, cx: &mut Context<Self>) {
        let Some(call) = self.call.take() else {
            return;
        };
        self.release_gear();
        self.close_popout(Popout::Call, cx);
        let leaving = self.core.runtime.run(async move { call.leave().await });
        self.call.work = Some(cx.spawn(async move |this, cx| {
            leaving.await;
            let _ = this.update(cx, |this, cx| this.call_over(cx));
        }));
        cx.notify();
    }
}
