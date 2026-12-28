//! The microphone, the speakers and the camera: before a call, in it, and when one of them comes
//! or goes.

use super::call::{Phase, TILE_RADIUS};
use super::{RoomView, Sheet};
use crate::core::Core;
use crate::devices::{Found, Preview};
use crate::preferences::{choose, preferences};
use crate::runtime::Discarded;
use crate::ui::meter::LevelMeter;
use crate::ui::video::VideoView;
use crate::words;
use futures_channel::mpsc;
use futures_util::StreamExt;
use gpui::{App, AppContext as _, Context, Entity, FocusHandle, SharedString, Task, Window, px};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vibe_capture::{Access, CameraInfo, CaptureEnd, CaptureError, Device};
use vibe_media::{CallMode, Camera, Microphone, MicrophoneInfo, NoiseReduction, Recording};
use vibe_render::Broadcast;

/// How often the lists of devices are read again while they are shown.
const LOOKING: Duration = Duration::from_secs(1);
/// A microphone that changes this soon after a choice needs no explanation.
const CHOSEN: Duration = Duration::from_secs(3);

pub enum MicrophoneState {
    Off,
    Starting,
    /// Open before the call. There may be none connected yet.
    Ready(Recording),
    /// Handed to the call.
    InCall,
}

pub enum CameraState {
    Off,
    Starting,
    /// Running before the call.
    Ready(Camera),
    /// Handed to the call.
    InCall,
}

/// Why a device does not work, and the page of the system's settings that helps.
#[derive(Clone, PartialEq)]
pub struct Trouble {
    pub text: SharedString,
    pub page: Option<&'static str>,
}

impl Trouble {
    fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            page: None,
        }
    }

    fn denied(device: Device) -> Self {
        Self {
            text: words::denied(device).into(),
            page: Some(words::settings_page(device)),
        }
    }
}

/// One of these for each of the two.
#[derive(Default)]
pub struct Both<T> {
    pub microphone: T,
    pub camera: T,
}

impl<T> Both<T> {
    pub fn of(&self, device: Device) -> &T {
        match device {
            Device::Microphone => &self.microphone,
            Device::Camera => &self.camera,
        }
    }

    fn of_mut(&mut self, device: Device) -> &mut T {
        match device {
            Device::Microphone => &mut self.microphone,
            Device::Camera => &mut self.camera,
        }
    }
}

/// What the person can choose a device for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Microphone,
    Speakers,
    Camera,
}

/// Where each list is opened.
pub struct Pickers {
    microphone: FocusHandle,
    speakers: FocusHandle,
    camera: FocusHandle,
}

impl Pickers {
    pub fn of(&self, kind: Kind) -> &FocusHandle {
        match kind {
            Kind::Microphone => &self.microphone,
            Kind::Speakers => &self.speakers,
            Kind::Camera => &self.camera,
        }
    }
}

pub struct Gear {
    pub microphone: MicrophoneState,
    pub camera: CameraState,
    /// What the person asked for last. The devices follow as soon as they can.
    pub wanted: Both<bool>,
    /// The person's own camera, and its pictures for wherever they are shown.
    pub preview: Entity<VideoView>,
    pub picture: Arc<Broadcast>,
    /// `None` until somebody has looked.
    pub found: Option<Found>,
    /// Only while the devices are on a sheet.
    pub meter: Option<Entity<LevelMeter>>,
    /// The list that is open.
    pub list: Option<Kind>,
    pub pickers: Pickers,
    troubles: Both<Option<Trouble>>,

    microphone_work: Option<Task<()>>,
    /// Hears when the camera that is used stops by itself.
    camera_work: Option<Task<()>>,
    /// Opens a camera, the first one or another one.
    camera_opening: Option<Task<()>>,
    camera_in_use: Option<(CameraInfo, Arc<Preview>)>,
    choosing: Option<Task<()>>,
    /// The engine has not heard yet which speakers were chosen.
    speakers_chosen: bool,
    looking: Option<Task<()>>,
    chosen: Option<Instant>,
    /// The call has got the microphone, but there is none connected.
    silent: bool,
}

impl Gear {
    pub fn new(core: &Core, cx: &mut App) -> Self {
        let choices = preferences(cx);
        // Opens nothing. This is only for when somebody asks for it.
        core.engine.choose_microphone(choices.microphone.clone());
        core.engine.choose_speaker(choices.speakers.clone());
        core.engine.reduce_noise(choices.noise_reduction);
        let picker = || cx.focus_handle().tab_index(0).tab_stop(true);
        let pickers = Pickers {
            microphone: picker(),
            speakers: picker(),
            camera: picker(),
        };
        let preview = cx.new(|cx| VideoView::tile(&core.renderer, true, px(TILE_RADIUS), cx));
        let picture = Arc::new(Broadcast::default());
        picture.show_in(preview.read(cx).stream());
        Self {
            microphone: MicrophoneState::Off,
            camera: CameraState::Off,
            wanted: Both::default(),
            preview,
            picture,
            found: None,
            meter: None,
            list: None,
            pickers,
            troubles: Both::default(),
            microphone_work: None,
            camera_work: None,
            camera_opening: None,
            camera_in_use: None,
            choosing: None,
            speakers_chosen: false,
            looking: None,
            chosen: None,
            silent: false,
        }
    }

    pub fn camera(&self) -> Option<&CameraInfo> {
        self.camera_in_use.as_ref().map(|(camera, _)| camera)
    }
}

impl RoomView {
    // --- Before a call, and after it --------------------------------------------------------------

    /// Turns on what the person had on the last time, for them alone to see and hear.
    pub(super) fn prepare_gear(&mut self, cx: &mut Context<Self>) {
        let choices = preferences(cx);
        self.gear.wanted = Both {
            microphone: choices.call_microphone,
            camera: choices.call_camera && choices.call_mode != CallMode::Audio,
        };
        self.settle_microphone(cx);
        self.settle_camera(cx);
    }

    /// Releases both. What a call has got is released by the call.
    pub(super) fn release_gear(&mut self) {
        self.forget_camera();
        let gear = &mut self.gear;
        gear.wanted = Both::default();
        gear.troubles = Both::default();
        gear.microphone_work = None;
        gear.silent = false;
        let microphone = std::mem::replace(&mut gear.microphone, MicrophoneState::Off);
        let camera = std::mem::replace(&mut gear.camera, CameraState::Off);
        // Closing a device takes a moment.
        if let MicrophoneState::Ready(recording) = microphone {
            self.core.runtime.discard(recording);
        }
        if let CameraState::Ready(camera) = camera {
            self.core.runtime.discard(camera);
        }
    }

    /// What is running already goes along into the call, without a break.
    pub(super) fn hand_over_gear(&mut self) -> (Option<Microphone>, Option<Camera>) {
        self.gear.silent = self.microphone().is_none();
        let gear = &mut self.gear;
        let microphone = match std::mem::replace(&mut gear.microphone, MicrophoneState::InCall) {
            MicrophoneState::Ready(recording) => Some(Microphone::Device(recording)),
            other => {
                gear.microphone = other;
                None
            }
        };
        let camera = match std::mem::replace(&mut gear.camera, CameraState::InCall) {
            CameraState::Ready(camera) => Some(camera),
            other => {
                gear.camera = other;
                None
            }
        };
        (microphone, camera)
    }

    /// The devices are shown: before a call, or during one.
    fn is_gear_shown(&self) -> bool {
        matches!(self.sheet, Some(Sheet::Lobby | Sheet::Devices))
    }

    /// Every change of the sheet goes through here.
    pub(super) fn put_sheet(&mut self, sheet: Option<Sheet>, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.sheet, sheet);
        if matches!(before, Some(Sheet::Photo(_))) {
            self.close_photo(cx);
        }
        if before == Some(Sheet::Lobby)
            && sheet != Some(Sheet::Lobby)
            && matches!(self.call.phase, Phase::Out)
        {
            // Closed without joining: nothing keeps running.
            self.release_gear();
        }
        if !self.is_gear_shown() {
            self.gear.looking = None;
            self.gear.meter = None;
            self.gear.list = None;
            self.gear.troubles = Both::default();
            self.call.problem = None;
        } else if self.gear.looking.is_none() {
            let engine = self.core.engine.clone();
            self.gear.meter = Some(cx.new(|cx| LevelMeter::new(engine, cx)));
            self.look_for_gear(cx);
        }
        cx.notify();
    }

    fn look_for_gear(&mut self, cx: &mut Context<Self>) {
        let core = self.core.clone();
        self.gear.looking = Some(cx.spawn(async move |this, cx| {
            let engine = core.engine.clone();
            let looking = core.runtime.block(move || engine.look_for_microphones());
            let Some(looking) = looking.await else { return };
            let _looking = Discarded::new(core.runtime.clone(), looking);
            loop {
                let Some(found) = Self::look(&core).await else {
                    return;
                };
                if this.update(cx, |this, cx| this.found(found, cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(LOOKING).await;
            }
        }));
    }

    fn look(core: &Core) -> impl Future<Output = Option<Found>> + use<> {
        let (devices, engine) = (core.devices, core.engine.clone());
        core.runtime.block(move || devices.look(&engine))
    }

    fn found(&mut self, found: Found, cx: &mut Context<Self>) {
        if self.gear.found.as_ref() != Some(&found) {
            self.gear.found = Some(found);
            cx.notify();
        }
    }

    // --- What is wrong ------------------------------------------------------------------------------

    /// Next to the devices while they are shown: a notice would be behind them.
    fn gear_trouble(&mut self, device: Device, trouble: Trouble, cx: &mut Context<Self>) {
        if self.is_gear_shown() {
            *self.gear.troubles.of_mut(device) = Some(trouble);
            cx.notify();
            return;
        }
        match trouble.page {
            Some(page) => self.complain_about_access(trouble.text, page, cx),
            None => self.complain(trouble.text, cx),
        }
    }

    pub(super) fn trouble_with(&self, device: Device) -> Option<Trouble> {
        if let Some(trouble) = self.gear.troubles.of(device) {
            return Some(trouble.clone());
        }
        let open = matches!(
            self.gear.microphone,
            MicrophoneState::Ready(_) | MicrophoneState::InCall
        );
        let found = self.gear.found.as_ref()?;
        (device == Device::Microphone && open && self.microphone().is_none())
            .then(|| Trouble::new(words::no_microphone(!found.microphones.is_empty())))
    }

    /// Why nothing is heard, or not where the person wants it. Next to the devices.
    pub(super) fn trouble_with_speakers(&self, cx: &App) -> Option<&'static str> {
        let found = self.gear.found.as_ref()?;
        let Some(in_use) = &found.speaker_in_use else {
            return Some(words::no_speakers(!found.speakers.is_empty()));
        };
        let chosen = preferences(cx).speakers.as_ref()?;
        let refused = in_use.id != *chosen && found.speakers.iter().any(|s| s.id == *chosen);
        // While a choice is on its way, the old ones are still in use.
        (refused && self.gear.choosing.is_none()).then_some(words::SPEAKERS_REFUSED)
    }

    // --- The microphone -------------------------------------------------------------------------------

    /// The one that is used now.
    pub(super) fn microphone(&self) -> Option<&MicrophoneInfo> {
        match (&self.gear.microphone, self.call.view()) {
            (MicrophoneState::InCall, Some(view)) => view.microphone.as_ref(),
            (MicrophoneState::Ready(_) | MicrophoneState::InCall, _) => {
                self.gear.found.as_ref()?.microphone_in_use.as_ref()
            }
            _ => None,
        }
    }

    pub(super) fn is_microphone_on(&self) -> bool {
        self.gear.wanted.microphone && self.microphone().is_some()
    }

    pub(super) fn toggle_microphone(&mut self, cx: &mut Context<Self>) {
        let on = !self.is_microphone_on();
        self.gear.wanted.microphone = on;
        self.gear.troubles.microphone = None;
        choose(cx, |now| now.call_microphone = on);
        if on
            && matches!(
                self.gear.microphone,
                MicrophoneState::Ready(_) | MicrophoneState::InCall
            )
            && self.microphone().is_none()
        {
            self.try_microphone_again(cx);
        }
        self.settle_microphone(cx);
        cx.notify();
    }

    /// Brings the microphone to where the person wants it, like [`Self::settle_camera`]. During
    /// a call it stays open while it is off, so that turning it on again takes no time.
    pub(super) fn settle_microphone(&mut self, cx: &mut Context<Self>) {
        let wanted = self.gear.wanted.microphone;
        let missing = self.microphone().is_none();
        let state = std::mem::replace(&mut self.gear.microphone, MicrophoneState::Off);
        self.gear.microphone = match (state, &self.call.phase) {
            (MicrophoneState::Off, Phase::Leaving) => MicrophoneState::Off,
            (MicrophoneState::Off, _) if wanted => {
                self.open_microphone(cx);
                MicrophoneState::Starting
            }
            (MicrophoneState::Ready(recording), Phase::In(call, _)) if wanted => {
                call.set_microphone_on(true);
                call.set_microphone(Some(Microphone::Device(recording)));
                self.gear.silent = missing;
                MicrophoneState::InCall
            }
            (MicrophoneState::Ready(recording), _) if !wanted => {
                self.core.runtime.discard(recording);
                MicrophoneState::Off
            }
            (MicrophoneState::InCall, Phase::In(call, _)) => {
                call.set_microphone_on(wanted);
                MicrophoneState::InCall
            }
            (state, _) => state,
        };
    }

    fn open_microphone(&mut self, cx: &mut Context<Self>) {
        let core = self.core.clone();
        self.gear.microphone_work = Some(cx.spawn(async move |this, cx| {
            let access = core.devices.request_access(Device::Microphone).await;
            if access != Access::Granted {
                let _ = this.update(cx, |this, cx| {
                    this.gear.microphone = MicrophoneState::Off;
                    this.gear.wanted.microphone = false;
                    this.gear_trouble(Device::Microphone, Trouble::denied(Device::Microphone), cx);
                    cx.notify();
                });
                return;
            }
            let (devices, engine) = (core.devices, core.engine.clone());
            let opened = core.runtime.block(move || {
                let recording = engine.record();
                (recording, devices.look(&engine))
            });
            let opened = opened.await;
            let _ = this.update(cx, |this, cx| {
                let Some((recording, found)) = opened else {
                    this.gear.microphone = MicrophoneState::Off;
                    return;
                };
                this.gear.microphone = MicrophoneState::Ready(recording);
                let missing = found.microphone_in_use.is_none();
                let other = !found.microphones.is_empty();
                this.found(found, cx);
                // Next to the devices this is always said while it is so.
                if !missing {
                    this.withdraw_complaint(cx);
                } else if !this.is_gear_shown() {
                    this.complain(words::no_microphone(other), cx);
                }
                this.settle_microphone(cx);
                cx.notify();
            });
        }));
    }

    /// There was none, or none that worked.
    fn try_microphone_again(&mut self, cx: &mut Context<Self>) {
        let core = self.core.clone();
        self.gear.microphone_work = Some(cx.spawn(async move |this, cx| {
            let (devices, engine) = (core.devices, core.engine.clone());
            let trying = core.runtime.block(move || {
                // Whoever starts to record has every microphone tried again.
                drop(engine.record());
                devices.look(&engine)
            });
            let Some(found) = trying.await else { return };
            let _ = this.update(cx, |this, cx| {
                if found.microphone_in_use.is_none() && !this.is_gear_shown() {
                    let other = !found.microphones.is_empty();
                    this.complain(words::no_microphone(other), cx);
                }
                this.found(found, cx);
            });
        }));
    }

    /// Says what became of the microphone during a call, unless the person did it.
    pub(super) fn follow_microphone(
        &mut self,
        before: Option<MicrophoneInfo>,
        now: Option<MicrophoneInfo>,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.gear.microphone, MicrophoneState::InCall) {
            return;
        }
        let Some(now) = now else {
            if before.is_some() {
                self.gear.silent = true;
                self.complain(words::MICROPHONE_GONE, cx);
            }
            return;
        };
        let was_silent = std::mem::take(&mut self.gear.silent);
        let chosen = self.gear.chosen.is_some_and(|at| at.elapsed() < CHOSEN);
        if before.as_ref() == Some(&now) || (before.is_none() && !was_silent) || chosen {
            return;
        }
        let core = self.core.clone();
        cx.spawn(async move |this, cx| {
            let Some(found) = Self::look(&core).await else {
                return;
            };
            let gone = before.filter(|before| !found.microphones.contains(before));
            let text = words::microphone_changed(gone.as_ref(), &now);
            let _ = this.update(cx, |this, cx| {
                this.found(found, cx);
                this.inform(text, cx);
            });
        })
        .detach();
    }

    /// `None` leaves the choice to the system.
    pub(super) fn choose_microphone(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        choose(cx, |now| now.microphone = id);
        self.gear.chosen = Some(Instant::now());
        self.apply_sound_choices(cx);
    }

    /// The same, for what this person hears.
    pub(super) fn choose_speakers(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        choose(cx, |now| now.speakers = id);
        self.gear.speakers_chosen = true;
        self.apply_sound_choices(cx);
    }

    /// One after the other, so that the last choice wins.
    fn apply_sound_choices(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if self.gear.choosing.is_some() {
            return;
        }
        let core = self.core.clone();
        self.gear.choosing = Some(cx.spawn(async move |this, cx| {
            loop {
                let wish = this.update(cx, |this, cx| {
                    let now = preferences(cx);
                    // Only after a choice: the ones that are away would be looked for again.
                    let speakers = std::mem::take(&mut this.gear.speakers_chosen);
                    (
                        now.microphone.clone(),
                        speakers.then(|| now.speakers.clone()),
                    )
                });
                let Ok((microphone, speakers)) = wish else {
                    return;
                };
                let (devices, engine, now) =
                    (core.devices, core.engine.clone(), microphone.clone());
                let found = core.runtime.block(move || {
                    engine.choose_microphone(now);
                    if let Some(speakers) = speakers {
                        engine.choose_speaker(speakers);
                    }
                    devices.look(&engine)
                });
                let found = found.await;
                let settled = this.update(cx, |this, cx| {
                    if let Some(found) = found {
                        this.found(found, cx);
                    }
                    // They may have chosen another one meanwhile.
                    let settled =
                        preferences(cx).microphone == microphone && !this.gear.speakers_chosen;
                    if settled {
                        this.gear.choosing = None;
                    }
                    settled
                });
                if settled.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    pub(super) fn toggle_noise_reduction(&mut self, cx: &mut Context<Self>) {
        let on = !preferences(cx).noise_reduction;
        choose(cx, |now| now.noise_reduction = on);
        self.core.engine.reduce_noise(on);
        cx.notify();
    }

    /// Whether the noise is filtered out, as far as it is known: only a call shows it.
    pub(super) fn noise_reduction(&self) -> Option<NoiseReduction> {
        let measured = self.call.is_in() && self.microphone().is_some();
        measured.then(|| self.core.engine.noise_reduction())
    }

    // --- The camera -----------------------------------------------------------------------------------

    pub(super) fn is_camera_on(&self) -> bool {
        self.gear.wanted.camera
    }

    pub(super) fn toggle_camera(&mut self, cx: &mut Context<Self>) {
        if self.is_audio_only(cx) {
            return;
        }
        let on = !self.gear.wanted.camera;
        self.gear.wanted.camera = on;
        self.gear.troubles.camera = None;
        choose(cx, |now| now.call_camera = on);
        self.settle_camera(cx);
        cx.notify();
    }

    /// Neither this person's camera nor anybody else's.
    pub(super) fn is_audio_only(&self, cx: &App) -> bool {
        preferences(cx).call_mode == CallMode::Audio
    }

    /// How much the call may send and receive. Without pictures the camera is released, and stays
    /// off afterwards: only the person turns it on.
    pub(super) fn choose_call_mode(&mut self, mode: CallMode, cx: &mut Context<Self>) {
        let silent = mode == CallMode::Audio;
        choose(cx, |now| {
            now.call_mode = mode;
            now.call_camera &= !silent;
        });
        if silent && self.gear.wanted.camera {
            self.gear.wanted.camera = false;
            self.settle_camera(cx);
        }
        if silent {
            self.gear.troubles.camera = None;
        }
        if let Phase::In(call, _) = &self.call.phase {
            call.set_mode(mode);
        }
        cx.notify();
    }

    /// Brings the camera to where the person wants it. Called again whenever something about
    /// it has finished.
    pub(super) fn settle_camera(&mut self, cx: &mut Context<Self>) {
        let wanted = self.gear.wanted.camera;
        let state = std::mem::replace(&mut self.gear.camera, CameraState::Off);
        self.gear.camera = match (state, &self.call.phase) {
            (CameraState::Off, Phase::Leaving) => CameraState::Off,
            (CameraState::Off, _) if wanted => {
                self.open_camera(None, cx);
                CameraState::Starting
            }
            (CameraState::Ready(camera), Phase::In(call, _)) if wanted => {
                call.set_camera(Some(camera));
                CameraState::InCall
            }
            (CameraState::Ready(camera), _) if !wanted => {
                self.forget_camera();
                self.core.runtime.discard(camera);
                CameraState::Off
            }
            (CameraState::InCall, Phase::In(call, _)) if !wanted => {
                call.set_camera(None);
                self.forget_camera();
                CameraState::Off
            }
            (state, _) => state,
        };
    }

    fn forget_camera(&mut self) {
        self.gear.camera_work = None;
        self.gear.camera_opening = None;
        if let Some((_, preview)) = self.gear.camera_in_use.take() {
            // It may go on for a moment while it closes.
            preview.show(false);
        }
    }

    /// Opens the camera that the person has chosen. With another one running, that one goes on
    /// until this one does. `before` is the choice to go back to when this one does not work.
    fn open_camera(&mut self, before: Option<Option<String>>, cx: &mut Context<Self>) {
        let core = self.core.clone();
        let wish = preferences(cx).camera.clone();
        let running = self.gear.camera().cloned();
        let preview = Arc::new(Preview::new(self.gear.picture.clone(), false));
        let (report, mut ends) = mpsc::unbounded();
        let ended = Arc::new(move |reason: CaptureEnd| {
            let _ = report.unbounded_send(reason);
        });
        self.gear.camera_opening = Some(cx.spawn(async move |this, cx| {
            if core.devices.request_access(Device::Camera).await != Access::Granted {
                let _ = this.update(cx, |this, cx| {
                    this.camera_off(cx);
                    this.gear_trouble(Device::Camera, Trouble::denied(Device::Camera), cx);
                });
                return;
            }
            let (devices, engine) = (core.devices, core.engine.clone());
            let to = preview.clone();
            let opening = core.runtime.block(move || {
                let camera = devices.find_camera(wish.as_deref());
                let camera = camera.ok_or(CaptureError::NotFound)?;
                if running.as_ref() == Some(&camera) {
                    return Ok(None);
                }
                let capture = devices.camera(&engine, &camera, to, ended)?;
                Ok(Some((capture, camera)))
            });
            let opened = opening.await;
            // Handling it may end this very task: it has nothing left to do then.
            let runs = this.update(cx, |this, cx| {
                cx.notify();
                match opened {
                    Some(Ok(Some((camera, info)))) => {
                        this.use_camera(camera, info, preview, cx);
                        return true;
                    }
                    Some(Ok(None)) => {}
                    Some(Err(error)) => this.camera_failed(&error, before, cx),
                    None => this.camera_off(cx),
                }
                false
            });
            if runs.unwrap_or(false) && ends.next().await.is_some() {
                let _ = this.update(cx, |this, cx| this.camera_gone(cx));
            }
        }));
    }

    fn use_camera(
        &mut self,
        camera: Camera,
        info: CameraInfo,
        preview: Arc<Preview>,
        cx: &mut Context<Self>,
    ) {
        let gear = &mut self.gear;
        gear.camera_work = gear.camera_opening.take();
        if let Some((_, old)) = gear.camera_in_use.replace((info, preview.clone())) {
            old.show(false);
        }
        preview.show(true);
        gear.troubles.camera = None;
        if let CameraState::Ready(old) = std::mem::replace(
            &mut gear.camera,
            // The call closes the one it has when it gets this one.
            CameraState::Ready(camera),
        ) {
            self.core.runtime.discard(old);
        }
        self.withdraw_complaint(cx);
        self.settle_camera(cx);
    }

    fn camera_failed(
        &mut self,
        error: &CaptureError,
        before: Option<Option<String>>,
        cx: &mut Context<Self>,
    ) {
        tracing::warn!(%error, "the camera did not start");
        let what = match (before, &self.gear.camera) {
            (Some(before), CameraState::Ready(_) | CameraState::InCall) => {
                choose(cx, |now| now.camera = before);
                "That camera"
            }
            _ => {
                self.camera_off(cx);
                "Your camera"
            }
        };
        let text = match error {
            CaptureError::NotFound => Some(words::NO_CAMERA.into()),
            error => words::capture_error(error, what),
        };
        if let Some(text) = text {
            self.gear_trouble(Device::Camera, Trouble::new(text), cx);
        }
    }

    /// Unplugged, or taken away by the system. Another one could show something that nobody
    /// should see, so that is for the person to decide.
    fn camera_gone(&mut self, cx: &mut Context<Self>) {
        if !self.gear.wanted.camera {
            return;
        }
        let name = self.gear.camera().map(|camera| camera.name.clone());
        self.gear.wanted.camera = false;
        self.settle_camera(cx);
        let text = words::camera_gone(name.as_deref().unwrap_or("Your camera"));
        self.gear_trouble(Device::Camera, Trouble::new(text), cx);
        cx.notify();
    }

    fn camera_off(&mut self, cx: &mut Context<Self>) {
        self.gear.camera = CameraState::Off;
        self.gear.wanted.camera = false;
        self.forget_camera();
        cx.notify();
    }

    /// `None` leaves the choice to the system.
    pub(super) fn choose_camera(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let before = preferences(cx).camera.clone();
        choose(cx, |now| now.camera = id);
        self.gear.troubles.camera = None;
        if !matches!(self.gear.camera, CameraState::Off) {
            self.open_camera(Some(before), cx);
        }
        cx.notify();
    }

    // --- The lists --------------------------------------------------------------------------------------

    pub(super) fn toggle_list(&mut self, kind: Kind, cx: &mut Context<Self>) {
        self.gear.list = (self.gear.list != Some(kind)).then_some(kind);
        cx.notify();
    }

    pub(super) fn choose_device(
        &mut self,
        kind: Kind,
        id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match kind {
            Kind::Microphone => self.choose_microphone(id, cx),
            Kind::Speakers => self.choose_speakers(id, cx),
            Kind::Camera => self.choose_camera(id, cx),
        }
        self.gear.list = None;
        window.focus(self.gear.pickers.of(kind), cx);
    }
}
