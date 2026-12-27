//! The bar at the bottom: the call and the share.

use crate::assets::Icon;
use crate::room::call::Phase as CallState;
use crate::room::popouts::Popout;
use crate::room::share::{Phase as ShareState, Step};
use crate::room::{RoomView, Sheet};
use crate::theme::theme;
use crate::ui::button::{Look, button, hint, round, toggle, unavailable};
use crate::ui::parts::glass;
use crate::words;
use gpui::{AnyElement, Context, Div, Window, div, prelude::*, px};

impl RoomView {
    pub(super) fn dock(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let gap = || div().w(px(1.0)).h(px(24.0)).mx_1().bg(theme.border);
        let mut dock = glass(cx)
            .p(px(6.0))
            .rounded_full()
            .flex()
            .items_center()
            .gap_1();
        match &self.call.phase {
            CallState::In(..) | CallState::Leaving => {
                dock = dock
                    .child(self.microphone_button(cx))
                    .child(self.camera_button(cx))
                    .child(round(
                        "open-devices",
                        "Microphone and camera",
                        Icon::Headphones,
                        Look::Plain,
                        cx,
                        cx.listener(|this, _, window, cx| {
                            this.open_sheet(Sheet::Devices, window, cx);
                        }),
                    ))
                    .child(self.layout_button(cx))
                    // In a small window, a share needs the place.
                    .when(
                        self.stage_width(window) > 620.0 || !self.is_sharing(),
                        |this| this.child(self.popout_button(Popout::Call, cx)),
                    )
                    .child(round(
                        "leave-call",
                        "Leave the call",
                        Icon::PhoneOff,
                        Look::Destructive,
                        cx,
                        cx.listener(|this, _, _, cx| this.leave_call(cx)),
                    ));
            }
            CallState::Out | CallState::Joining => {
                let joining = matches!(self.call.phase, CallState::Joining);
                let label = if joining {
                    "Joining…".to_owned()
                } else {
                    self.call_title()
                };
                let alone = self.room.call.members.is_empty();
                dock = dock.child(button(
                    "open-call",
                    label,
                    Some(Icon::Phone),
                    if alone { Look::Plain } else { Look::Primary },
                    joining,
                    cx,
                    cx.listener(|this, _, window, cx| this.open_lobby(false, window, cx)),
                ));
                if alone && !joining && !self.is_audio_only(cx) {
                    dock = dock.child(round(
                        "open-video-call",
                        "Start a video call",
                        Icon::Video,
                        Look::Plain,
                        cx,
                        cx.listener(|this, _, window, cx| this.open_lobby(true, window, cx)),
                    ));
                }
            }
        }
        dock.child(gap())
            .child(self.share_button(cx))
            // Otherwise the card about the share has it.
            .when(
                self.sharing.is_live() && !self.is_content_large(cx),
                |this| {
                    this.child(round(
                        "open-stream",
                        "Sound and quality",
                        Icon::Sliders,
                        Look::Plain,
                        cx,
                        cx.listener(|this, _, window, cx| this.open_stream(window, cx)),
                    ))
                },
            )
            .when(self.can_play() && self.dock_has_room(window), |this| {
                this.child(gap())
                    .children(self.playback_buttons("dock", cx))
            })
            // While there is a film, its own bar has it.
            .when(self.watching.is_none(), |this| {
                this.child(gap()).child(self.fullscreen_button(window, cx))
            })
    }

    /// For the three buttons that play, pause and skip. They are on the stage as well.
    fn dock_has_room(&self, window: &Window) -> bool {
        self.stage_width(window) > if self.call.is_in() { 700.0 } else { 600.0 }
    }

    /// "Join Sarah", "Join the call" or "Start a call".
    pub(super) fn call_title(&self) -> String {
        match self.room.call.members.as_slice() {
            [] => "Start a call".into(),
            [one] => format!("Join {}", words::name_of(&self.room, &one.participant_id)),
            _ => "Join the call".into(),
        }
    }

    pub(super) fn microphone_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let on = self.is_microphone_on();
        toggle(
            "toggle-microphone",
            if on {
                "Turn your microphone off"
            } else {
                "Turn your microphone on"
            },
            (Icon::Mic, Icon::MicOff),
            on,
            cx,
            cx.listener(|this, _, _, cx| this.toggle_microphone(cx)),
        )
    }

    pub(super) fn camera_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        const NONE: &str = "Camera unavailable in Audio only";
        if self.is_audio_only(cx) {
            return unavailable("toggle-camera", NONE, Icon::VideoOff, cx);
        }
        let on = self.is_camera_on();
        toggle(
            "toggle-camera",
            if on {
                "Turn your camera off"
            } else {
                "Turn your camera on"
            },
            (Icon::Video, Icon::VideoOff),
            on,
            cx,
            cx.listener(|this, _, _, cx| this.toggle_camera(cx)),
        )
    }

    pub(super) fn share_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let (label, picture, look, disabled) = match &self.sharing.phase {
            ShareState::Live(live) if live.stopping => {
                ("Stopping…", Icon::MonitorX, Look::Destructive, true)
            }
            ShareState::Live(_) => ("Stop sharing", Icon::MonitorX, Look::Destructive, false),
            ShareState::Beginning(Step::Choosing) => {
                ("Choose what to share…", Icon::MonitorUp, Look::Plain, true)
            }
            ShareState::Beginning(Step::Starting) => {
                ("Starting…", Icon::MonitorUp, Look::Plain, true)
            }
            ShareState::Off if self.shared_tab().is_some() => {
                let stopping = self.is_ending_share();
                let label = if stopping {
                    "Stopping…"
                } else {
                    "Stop sharing"
                };
                (label, Icon::MonitorX, Look::Destructive, stopping)
            }
            ShareState::Off => {
                let disabled = self.cannot_share().is_some();
                ("Share", Icon::MonitorUp, Look::Plain, disabled)
            }
        };
        button(
            "share",
            label,
            Some(picture),
            look,
            disabled,
            cx,
            cx.listener(|this, _, window, cx| this.toggle_sharing(window, cx)),
        )
        .when_some(
            self.cannot_share().filter(|_| !self.is_sharing()),
            |this, why| this.aria_description(why).tooltip(hint(why)),
        )
        .into_any_element()
    }
}
