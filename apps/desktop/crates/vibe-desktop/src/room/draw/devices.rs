//! The microphone, the speakers and the camera: the lobby before a call, and the same choices
//! during one.

use super::heading;
use crate::assets::{Icon, icon};
use crate::preferences::preferences;
use crate::room::RoomView;
use crate::room::call::{Phase as CallState, TILE_RADIUS};
use crate::room::gear::Kind;
use crate::theme::theme;
use crate::ui::button::{Look, button};
use crate::ui::controls::{RADIOS, Segment, option_row, row_text, segments, switch};
use crate::ui::parts::{avatar, glass, problem};
use crate::ui::places;
use crate::{links, words};
use gpui::{
    App, Context, Div, FontWeight, Role, SharedString, Stateful, Window, div, prelude::*, px,
};
use vibe_capture::Device;
use vibe_media::CallMode;

const PREVIEW: f32 = 216.0;
const CALL_MODES: [CallMode; 3] = [CallMode::Auto, CallMode::Saver, CallMode::Audio];

/// One entry of a list of devices.
struct Entry {
    id: Option<String>,
    name: SharedString,
    details: Option<SharedString>,
}

impl RoomView {
    pub(super) fn lobby(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let members = &self.room.call.members;
        let names: Vec<_> = members
            .iter()
            .map(|member| words::name_of(&self.room, &member.participant_id))
            .collect();
        let title = if members.is_empty() {
            "Start a call"
        } else {
            "Join the call"
        };
        let text = format!(
            "{} Check how you look and sound first.",
            words::call_invitation(&names)
        );
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(heading(title, text, &theme))
            .child(self.look_at_me(cx))
            .children(
                self.call
                    .problem
                    .clone()
                    .map(|text| problem("lobby-problem", text, cx)),
            )
            .children(self.gear_troubles(cx))
            .child(self.pickers(cx))
            .child(self.photo_switch(cx))
            .child(self.call_mode_picker(cx))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme.muted)
                    .child("Nobody sees or hears you before you join. Nothing is recorded."),
            )
    }

    /// Stays in sight while the rest of the lobby scrolls.
    pub(super) fn lobby_buttons(&self, cx: &mut Context<Self>) -> Div {
        let joining = matches!(self.call.phase, CallState::Joining);
        let join = if self.room.call.members.is_empty() {
            "Start call"
        } else {
            "Join call"
        };
        div()
            .flex()
            .justify_end()
            .gap_2()
            .child(self.close_button("Not now", cx))
            .child(button(
                "join-call",
                if joining { "Joining…" } else { join },
                Some(Icon::Phone),
                Look::Primary,
                joining,
                cx,
                cx.listener(|this, _, window, cx| this.join_call(window, cx)),
            ))
    }

    /// The person as the others will see them, and how loud they are.
    fn look_at_me(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let on = self.is_camera_on();
        let showing = on && self.gear.preview.read(cx).is_showing();
        let name = words::name_of(&self.room, &self.me);
        let meter = self.gear.meter.clone().filter(|_| self.is_microphone_on());
        div()
            .relative()
            .w_full()
            .h(px(PREVIEW))
            .rounded(px(TILE_RADIUS))
            .bg(theme.secondary)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .pb_8()
            .text_size(px(13.0))
            .text_color(theme.muted)
            .when(!showing, |this| {
                this.child(avatar(name, px(72.0), cx)).child(if on {
                    "Turning on your camera…"
                } else {
                    "Your camera is off"
                })
            })
            .when(on, |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .children(showing.then(|| places::mark("camera-preview")).flatten())
                        .child(self.gear.preview.clone()),
                )
            })
            .children(meter.map(|meter| div().absolute().top_3().left_3().child(meter)))
            .child(
                div()
                    .absolute()
                    .bottom_3()
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        glass(cx)
                            .p(px(4.0))
                            .rounded_full()
                            .flex()
                            .gap_1()
                            .child(self.microphone_button(cx))
                            .child(self.camera_button(cx)),
                    ),
            )
    }

    /// The same devices during a call.
    pub(super) fn devices_sheet(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let wanted = preferences(cx).noise_reduction;
        let state = self.noise_reduction().filter(|_| wanted);
        let details = state
            .and_then(words::no_noise_reduction)
            .unwrap_or("Filters out typing, fans and other sounds.");
        let meter = self.gear.meter.clone().filter(|_| self.is_microphone_on());
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(heading(
                "Sound and camera",
                "The call goes on while you change them.",
                &theme,
            ))
            .children(self.gear_troubles(cx))
            .child(self.pickers(cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .min_h(px(26.0))
                    .child(row_text(
                        "Your voice",
                        meter
                            .is_none()
                            .then_some("Nobody hears you: your microphone is off.".into()),
                        cx,
                    ))
                    .children(meter),
            )
            .child(
                switch(
                    "reduce-noise",
                    "Reduce background noise",
                    Some(details.into()),
                    wanted,
                    false,
                    cx,
                    cx.listener(|this, _, _, cx| this.toggle_noise_reduction(cx)),
                )
                .mx(px(-10.0)),
            )
            .child(
                switch(
                    "enhance-cameras",
                    "Enhance the others’ cameras",
                    Some("Less noise, and more light in dark rooms. Only you see it.".into()),
                    preferences(cx).enhance_cameras,
                    false,
                    cx,
                    cx.listener(|this, _, _, cx| this.toggle_camera_enhancement(cx)),
                )
                .mx(px(-10.0)),
            )
            .child(self.photo_switch(cx))
            .child(self.call_mode_picker(cx))
    }

    pub(super) fn devices_buttons(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .justify_end()
            .child(self.close_button("Done", cx))
    }

    /// How much the call may use of the connection.
    fn call_mode_picker(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let mode = preferences(cx).call_mode;
        let options = CALL_MODES.map(|mode| Segment::new(mode, words::call_mode(mode).0));
        let view = cx.weak_entity();
        let choose = move |mode, _: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |this, cx| this.choose_call_mode(mode, cx));
        };
        let hint = words::call_mode(mode).1;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child("Call quality"),
            )
            .child(segments(
                "call-mode",
                "Call quality",
                RADIOS,
                options,
                mode,
                cx,
                choose,
            ))
            .child(
                div()
                    .id("call-mode-hint")
                    .children(places::mark_text("call-mode-hint", hint))
                    .text_size(px(12.0))
                    .text_color(theme.muted)
                    .child(hint),
            )
    }

    fn gear_troubles(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let both = [
            (Device::Microphone, "microphone-trouble", "allow-microphone"),
            (Device::Camera, "camera-trouble", "allow-camera"),
        ];
        let mut troubles: Vec<_> = both
            .into_iter()
            .filter_map(|(device, id, allow)| {
                let trouble = self.trouble_with(device)?;
                let row = div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(problem(id, trouble.text, cx).flex_1().min_w_0());
                Some(match trouble.page {
                    Some(page) => row.child(button(
                        allow,
                        "Open settings",
                        None,
                        Look::Secondary,
                        false,
                        cx,
                        move |_, _, cx| links::open(page, cx),
                    )),
                    None => row,
                })
            })
            .collect();
        let speakers = self.trouble_with_speakers(cx);
        troubles.extend(speakers.map(|text| div().child(problem("speakers-trouble", text, cx))));
        troubles
    }

    // --- Choosing -----------------------------------------------------------------------------

    /// Sound in and out next to each other, with the list of the one that is open below its row.
    fn pickers(&self, cx: &mut Context<Self>) -> Div {
        let mut row = |kinds: &[Kind]| {
            let pickers: Vec<_> = kinds.iter().map(|kind| self.picker(*kind, cx)).collect();
            let open = self.gear.list.filter(|kind| kinds.contains(kind));
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().flex().gap_3().children(pickers))
                .children(open.map(|kind| self.device_list(kind, cx)))
        };
        let (sound, picture) = (
            row(&[Kind::Microphone, Kind::Speakers]),
            row(&[Kind::Camera]),
        );
        div().flex().flex_col().gap_3().child(sound).child(picture)
    }

    /// The system's choice comes first, then all there are.
    fn entries(&self, kind: Kind) -> Vec<Entry> {
        let Some(found) = &self.gear.found else {
            return Vec::new();
        };
        let (devices, default): (Vec<_>, _) = match kind {
            Kind::Microphone => (
                found
                    .microphones
                    .iter()
                    .map(|m| (m.id.clone(), m.name.clone()))
                    .collect(),
                found.default_microphone.as_ref().map(|m| m.name.clone()),
            ),
            Kind::Speakers => (
                found
                    .speakers
                    .iter()
                    .map(|s| (s.id.clone(), s.name.clone()))
                    .collect(),
                found.default_speaker.as_ref().map(|s| s.name.clone()),
            ),
            Kind::Camera => (
                found
                    .cameras
                    .iter()
                    .map(|c| (c.id.clone(), c.name.clone()))
                    .collect(),
                found.cameras.first().map(|c| c.name.clone()),
            ),
        };
        if devices.is_empty() {
            return Vec::new();
        }
        let system = Entry {
            id: None,
            name: "Same as the system".into(),
            details: default.map(Into::into),
        };
        let devices = devices.into_iter().map(|(id, name)| Entry {
            id: Some(id),
            name: name.into(),
            details: None,
        });
        [system].into_iter().chain(devices).collect()
    }

    /// The one that is used, or would be if it was on.
    fn device_name(&self, kind: Kind, cx: &Context<Self>) -> SharedString {
        let choices = preferences(cx);
        let (in_use, wish) = match kind {
            Kind::Microphone => (self.microphone().map(|m| &m.name), &choices.microphone),
            Kind::Speakers => {
                let found = self.gear.found.as_ref();
                let in_use = found.and_then(|found| found.speaker_in_use.as_ref());
                (in_use.map(|s| &s.name), &choices.speakers)
            }
            Kind::Camera => (self.gear.camera().map(|c| &c.name), &choices.camera),
        };
        if let Some(name) = in_use {
            return name.clone().into();
        }
        let entries = self.entries(kind);
        let chosen = entries.iter().find(|entry| entry.id == *wish);
        match (chosen.or(entries.first()), &self.gear.found, kind) {
            (Some(entry), ..) => entry.details.as_ref().unwrap_or(&entry.name).clone(),
            (None, None, _) => "Looking…".into(),
            (None, _, Kind::Microphone) => "No microphone found".into(),
            (None, _, Kind::Speakers) => "No speakers found".into(),
            (None, _, Kind::Camera) => "No camera found".into(),
        }
    }

    fn picker(&self, kind: Kind, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let (id, label) = match kind {
            Kind::Microphone => ("pick-microphone", "Microphone"),
            Kind::Speakers => ("pick-speakers", "Speakers"),
            Kind::Camera => ("pick-camera", "Camera"),
        };
        let name = self.device_name(kind, cx);
        let open = self.gear.list == Some(kind);
        let field = div()
            .id(id)
            .children(places::mark_text(id, &name))
            .role(Role::Button)
            .aria_label(format!("{label}: {name}"))
            .aria_expanded(open)
            .relative()
            .track_focus(self.gear.pickers.of(kind))
            .h(px(40.0))
            .pl_3()
            .pr_2()
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(12.0))
            .bg(theme.secondary)
            .border_2()
            .border_color(gpui::transparent_black())
            .cursor_pointer()
            .hover(move |style| style.bg(theme.secondary_hover))
            .focus_visible(move |style| style.border_color(theme.accent))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(
                icon(Icon::ChevronDown)
                    .size(px(16.0))
                    .text_color(theme.muted),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_list(kind, cx)));
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(label),
            )
            .child(field)
    }

    fn device_list(&self, kind: Kind, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme(cx);
        let choices = preferences(cx);
        let (id, label, wish) = match kind {
            Kind::Microphone => ("microphones", "Microphones", choices.microphone.clone()),
            Kind::Speakers => ("speakers", "Speakers", choices.speakers.clone()),
            Kind::Camera => ("cameras", "Cameras", choices.camera.clone()),
        };
        let entries = self.entries(kind);
        let empty = entries.is_empty();
        let away = !empty && !entries.iter().any(|entry| entry.id == wish);
        let rows: Vec<_> = entries
            .into_iter()
            .enumerate()
            .map(|(index, entry)| {
                let on = entry.id == wish;
                let choose = cx.listener(move |this, _, window, cx| {
                    this.choose_device(kind, entry.id.clone(), window, cx);
                });
                option_row(
                    format!("{id}-{index}"),
                    entry.name,
                    entry.details,
                    on,
                    cx,
                    choose,
                )
            })
            .collect();
        let note = |text: &'static str| {
            div()
                .px_3()
                .py_2()
                .text_size(px(12.0))
                .text_color(theme.muted)
                .child(text)
        };
        div()
            .id(id)
            .role(Role::RadioGroup)
            .aria_label(label)
            .flex()
            .flex_col()
            .p_1()
            .rounded(px(16.0))
            .border_1()
            .border_color(theme.border)
            .children(rows)
            .when(empty, |this| {
                this.child(note("Connect one, and it appears here."))
            })
            .when(away, |this| {
                this.child(note(
                    "The one you chose isn’t connected. It’s used again once it’s back.",
                ))
            })
    }
}
