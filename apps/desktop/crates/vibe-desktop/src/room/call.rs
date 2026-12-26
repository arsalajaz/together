//! The call: before it, in it, and out of it.

use super::{RoomView, Sheet};
use crate::core::Core;
use crate::ui::video::VideoView;
use crate::words;
use futures_channel::mpsc;
use futures_util::StreamExt;
use gpui::{App, AppContext as _, Context, Entity, Task, Window, px};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use vibe_capture::{Access, CaptureEnd, Device};
use vibe_media::{Call, CallEnd, CallSinks, CallView, Camera, MediaError, VideoSink};
use vibe_protocol::ParticipantId;
use vibe_protocol::room::CallTransport;
use vibe_render::{Frame, VideoStream};

/// Rounded corners of the people's videos.
pub const TILE_RADIUS: f32 = 16.0;

/// Pictures of one person, from the engine's threads to wherever the interface shows them.
#[derive(Default)]
struct Relay(Mutex<Option<VideoStream>>);

impl VideoSink for Relay {
    fn frame(&self, frame: Box<dyn Frame>) {
        if let Some(stream) = &*self.0.lock() {
            stream.push(frame);
        }
    }

    fn clear(&self) {
        if let Some(stream) = &*self.0.lock() {
            stream.clear();
        }
    }
}

#[derive(Default)]
struct Relays(Mutex<HashMap<ParticipantId, Arc<Relay>>>);

impl Relays {
    fn of(&self, id: &ParticipantId) -> Arc<Relay> {
        self.0.lock().entry(id.clone()).or_default().clone()
    }
}

impl CallSinks for Relays {
    fn video(&self, member: &ParticipantId) -> Arc<dyn VideoSink> {
        self.of(member)
    }
}

pub enum Phase {
    Out,
    Joining,
    In(Arc<Call>, CallView),
    /// The room does not know yet. Joining now could cross with it.
    Leaving,
}

pub enum CameraState {
    Off,
    Starting,
    /// Running before the call.
    Ready(Camera),
    /// Handed to the call.
    InCall,
}

pub struct CallPart {
    pub phase: Phase,
    pub camera: CameraState,
    /// What the person asked for last. The camera follows as soon as it can.
    pub camera_wanted: bool,
    pub microphone_wanted: bool,
    pub preview: Entity<VideoView>,
    pub faces: HashMap<ParticipantId, Entity<VideoView>>,
    relays: Arc<Relays>,
    work: Option<Task<()>>,
    camera_work: Option<Task<()>>,
}

impl CallPart {
    pub fn new(core: &Core, cx: &mut App) -> Self {
        let preview = cx.new(|cx| VideoView::tile(&core.renderer, true, px(TILE_RADIUS), cx));
        Self {
            phase: Phase::Out,
            camera: CameraState::Off,
            camera_wanted: false,
            microphone_wanted: true,
            preview,
            faces: HashMap::new(),
            relays: Arc::default(),
            work: None,
            camera_work: None,
        }
    }

    pub fn is_in(&self) -> bool {
        matches!(self.phase, Phase::In(..))
    }

    pub fn view(&self) -> Option<&CallView> {
        match &self.phase {
            Phase::In(_, view) => Some(view),
            _ => None,
        }
    }

    pub fn take(&mut self) -> Option<Arc<Call>> {
        self.work = None;
        self.camera_work = None;
        self.camera = CameraState::Off;
        self.camera_wanted = false;
        match std::mem::replace(&mut self.phase, Phase::Leaving) {
            Phase::In(call, _) => Some(call),
            _ => None,
        }
    }

    pub fn microphone_on(&self) -> bool {
        match self.view() {
            Some(view) => view.has_microphone && view.microphone_on,
            None => self.microphone_wanted,
        }
    }
}

impl RoomView {
    pub(super) fn is_call_supported(&self) -> bool {
        self.room.call.transport == CallTransport::Mesh
    }

    pub(super) fn open_lobby(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.call.phase, Phase::Out) || self.leaving {
            return;
        }
        if !self.is_call_supported() {
            self.inform(words::UNSUPPORTED_CALL, cx);
            return;
        }
        self.open_sheet(Sheet::Lobby, window, cx);
    }

    /// Closed without joining: nothing keeps running.
    pub(super) fn leave_lobby(&mut self, cx: &mut Context<Self>) {
        if matches!(self.call.phase, Phase::Out) && self.call.camera_wanted {
            self.toggle_camera(cx);
        }
    }

    pub(super) fn join_call(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.call.phase, Phase::Out) {
            return;
        }
        self.call.phase = Phase::Joining;
        let core = self.core.clone();
        let wanted = self.call.microphone_wanted;
        let relays = self.call.relays.clone();
        self.call.work = Some(cx.spawn_in(window, async move |this, cx| {
            // Asked for now, when it is clear what for, and only if it is wanted.
            let access = if wanted {
                core.devices.request_access(Device::Microphone).await
            } else {
                Access::NotAsked
            };
            let microphone =
                (access == Access::Granted).then(|| core.devices.microphone(&core.engine));
            // Taken at the last moment: it may have been turned on while the system asked.
            let camera = this.update(cx, |this, _| match &this.call.camera {
                CameraState::Ready(_) => {
                    match std::mem::replace(&mut this.call.camera, CameraState::InCall) {
                        CameraState::Ready(camera) => Some(camera),
                        _ => None,
                    }
                }
                _ => None,
            });
            let Ok(camera) = camera else { return };
            let (engine, client) = (core.engine.clone(), core.client.clone());
            let joining = core.runtime.run(async move {
                Call::join(&engine, &client, microphone, wanted, camera, relays).await
            });
            let call = match joining.await.unwrap_or(Err(MediaError::Ended)) {
                Ok(call) => Arc::new(call),
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.call_over(cx);
                        this.complain(words::media_error(&error), cx);
                    });
                    return;
                }
            };
            let mut views = call.view();
            let view = views.borrow_and_update().clone();
            let missing = access == Access::Granted && !view.has_microphone;
            let shown = this.update_in(cx, |this, window, cx| {
                this.call.phase = Phase::In(call, CallView::default());
                this.show_call(view, cx);
                this.settle_camera(cx);
                if this.sheet == Some(Sheet::Lobby) {
                    this.finish_sheet(window, cx);
                }
                if wanted && access != Access::Granted {
                    this.explain_denied(Device::Microphone, cx);
                } else if missing {
                    this.complain(words::NO_MICROPHONE, cx);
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
        self.call
            .faces
            .retain(|id, _| view.members.iter().any(|member| member.id == *id));
        for member in &view.members {
            if !self.call.faces.contains_key(&member.id) {
                let renderer = self.core.renderer.clone();
                let face = cx.new(|cx| VideoView::tile(&renderer, false, px(TILE_RADIUS), cx));
                let relay = self.call.relays.of(&member.id);
                *relay.0.lock() = Some(face.read(cx).stream().clone());
                self.call.faces.insert(member.id.clone(), face);
            }
        }
        let mut lost = false;
        if let Phase::In(_, shown) = &mut self.call.phase {
            lost = shown.has_microphone && !view.has_microphone;
            *shown = view;
        }
        if lost {
            self.complain(words::MICROPHONE_GONE, cx);
        }
        false
    }

    fn call_over(&mut self, cx: &mut Context<Self>) {
        self.call.phase = Phase::Out;
        self.call.camera = CameraState::Off;
        self.call.camera_wanted = false;
        self.call.camera_work = None;
        self.call.faces.clear();
        self.call.relays.0.lock().clear();
        self.update_awake();
        self.touch(cx);
        cx.notify();
    }

    pub(super) fn leave_call(&mut self, cx: &mut Context<Self>) {
        let Some(call) = self.call.take() else {
            return;
        };
        let leaving = self.core.runtime.run(async move { call.leave().await });
        self.call.work = Some(cx.spawn(async move |this, cx| {
            leaving.await;
            let _ = this.update(cx, |this, cx| this.call_over(cx));
        }));
        cx.notify();
    }

    pub(super) fn toggle_microphone(&mut self, cx: &mut Context<Self>) {
        let Phase::In(call, view) = &self.call.phase else {
            self.call.microphone_wanted = !self.call.microphone_wanted;
            cx.notify();
            return;
        };
        if view.has_microphone {
            call.set_microphone_on(!view.microphone_on);
            return;
        }
        if !self.core.engine.has_microphone() {
            self.complain(words::NO_MICROPHONE, cx);
            return;
        }
        // Joined without one, because it was off or not allowed then.
        let call = call.clone();
        let core = self.core.clone();
        cx.spawn(async move |this, cx| {
            if core.devices.request_access(Device::Microphone).await == Access::Granted {
                let microphone = core.devices.microphone(&core.engine);
                call.set_microphone(Some(microphone));
                call.set_microphone_on(true);
            } else {
                let _ = this.update(cx, |this, cx| this.explain_denied(Device::Microphone, cx));
            }
        })
        .detach();
    }

    pub(super) fn toggle_camera(&mut self, cx: &mut Context<Self>) {
        self.call.camera_wanted = !self.call.camera_wanted;
        self.settle_camera(cx);
        cx.notify();
    }

    /// Brings the camera to where the person wants it. Called again whenever something about
    /// it has finished.
    fn settle_camera(&mut self, cx: &mut Context<Self>) {
        let wanted = self.call.camera_wanted;
        let state = std::mem::replace(&mut self.call.camera, CameraState::Off);
        self.call.camera = match (state, &self.call.phase) {
            (CameraState::Off, Phase::Leaving) => CameraState::Off,
            (CameraState::Off, _) if wanted => {
                self.start_camera(cx);
                CameraState::Starting
            }
            (CameraState::Off, _) => CameraState::Off,
            (CameraState::Starting, _) => CameraState::Starting,
            (CameraState::Ready(camera), Phase::In(call, _)) if wanted => {
                call.set_camera(Some(camera));
                CameraState::InCall
            }
            (CameraState::Ready(camera), _) if wanted => CameraState::Ready(camera),
            (CameraState::Ready(camera), _) => {
                self.call.camera_work = None;
                // Closing a camera takes a moment.
                self.core.runtime.discard(camera);
                CameraState::Off
            }
            (CameraState::InCall, Phase::In(call, _)) if !wanted => {
                self.call.camera_work = None;
                call.set_camera(None);
                CameraState::Off
            }
            (CameraState::InCall, _) => CameraState::InCall,
        };
    }

    fn start_camera(&mut self, cx: &mut Context<Self>) {
        let core = self.core.clone();
        let preview = self.call.preview.read(cx).stream().clone();
        preview.clear();
        let (report, mut ends) = mpsc::unbounded();
        let ended = Arc::new(move |reason: CaptureEnd| {
            let _ = report.unbounded_send(reason);
        });
        self.call.camera_work = Some(cx.spawn(async move |this, cx| {
            if core.devices.request_access(Device::Camera).await != Access::Granted {
                let _ = this.update(cx, |this, cx| {
                    this.camera_off(cx);
                    this.explain_denied(Device::Camera, cx);
                });
                return;
            }
            let engine = core.engine.clone();
            let devices = core.devices;
            let starting = core
                .runtime
                .block(move || devices.camera(&engine, preview, ended));
            let started = starting.await;
            let running = this.update(cx, |this, cx| match started {
                Some(Ok(camera)) => {
                    this.call.camera = CameraState::Ready(camera);
                    // `settle_camera` may end this very task: it has nothing left to do then.
                    this.settle_camera(cx);
                    cx.notify();
                }
                failed => {
                    this.camera_off(cx);
                    if let Some(Err(error)) = failed {
                        tracing::warn!(%error, "the camera did not start");
                        if let Some(text) = words::capture_error(&error, "Your camera") {
                            this.complain(text, cx);
                        }
                    }
                }
            });
            if running.is_ok() && ends.next().await.is_some() {
                let _ = this.update(cx, |this, cx| {
                    if this.call.camera_wanted {
                        this.toggle_camera(cx);
                        this.complain("Your camera was disconnected.", cx);
                    }
                });
            }
        }));
    }

    fn camera_off(&mut self, cx: &mut Context<Self>) {
        self.call.camera = CameraState::Off;
        self.call.camera_wanted = false;
        cx.notify();
    }

    fn explain_denied(&mut self, device: Device, cx: &mut Context<Self>) {
        let page = words::settings_page(device);
        self.show_notice(words::denied(device).into(), true, Some(page), cx);
    }
}
