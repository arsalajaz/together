//! How the room looks.

use super::call::{CameraState, Phase as CallState, TILE_RADIUS};
use super::share::{Live, Phase as ShareState, QUALITIES};
use super::{
    CopyInvitation, Dismiss, NextControl, PreviousControl, RoomView, Sheet, ToggleCamera,
    ToggleChat, ToggleFullscreen, ToggleMicrophone, ToggleSharing,
};
use crate::assets::{Icon, icon, living_room};
use crate::theme::{ON_ACCENT, Theme, theme};
use crate::ui::button::{Look, button, round, toggle};
use crate::ui::parts::{avatar, caption, card, glass, spinner};
use crate::ui::places;
use crate::words;
use gpui::{
    Animation, AnimationExt, AnyElement, Context, Div, Entity, FontWeight, ObjectFit, Pixels, Role,
    SharedString, Toggled, Window, div, img, prelude::*, px, rgb,
};
use std::time::Duration;
use vibe_capture::{SoundScope, SourceKind};
use vibe_media::{CallMember, CallPhase, ViewerPhase};
use vibe_protocol::ParticipantId;
use vibe_protocol::room::ViewingMode;

const CHAT_WIDTH: f32 = 320.0;
const SMALL_TILE: (f32, f32) = (208.0, 117.0);
const FADE: Duration = Duration::from_millis(200);

/// One person in the call, ready to draw.
struct Face {
    id: &'static str,
    index: usize,
    name: SharedString,
    /// Whose initial stands for them: "You" has none.
    person: SharedString,
    video: Option<Entity<crate::ui::video::VideoView>>,
    muted: bool,
    speaking: bool,
    state: Option<&'static str>,
}

impl RoomView {
    // --- Header -----------------------------------------------------------------------------

    fn header(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let wide = window.viewport_size().width > px(760.0);
        let people = div()
            .id("people")
            .role(Role::List)
            .aria_label("People in the room")
            .flex()
            .gap_1()
            .children(
                self.room
                    .participants
                    .iter()
                    .enumerate()
                    .map(|(index, person)| {
                        let presence = words::presence(person, &self.room, Some(&self.me));
                        let label = if presence.is_empty() {
                            person.display_name.clone()
                        } else {
                            format!("{}: {presence}", person.display_name)
                        };
                        avatar(&person.display_name, px(28.0))
                            .id(("person", index))
                            .role(Role::ListItem)
                            .aria_label(label)
                            .when(!person.is_reachable(), |this| this.opacity(0.4))
                    }),
            );
        let state = words::connection(self.status).map(|text| {
            div()
                .id("connection")
                .role(Role::Status)
                .aria_label(text)
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .text_size(px(13.0))
                .text_color(theme.muted)
                .child(spinner(px(14.0), cx))
                .child(text)
        });
        let copied = self.copied.is_some();
        let invite = button(
            "invite",
            if copied { "Link copied" } else { "Invite" },
            Some(if copied { Icon::Check } else { Icon::UserPlus }),
            Look::Secondary,
            false,
            cx,
            cx.listener(|this, _, _, cx| this.copy_invitation(cx)),
        )
        .aria_description("Copies the invitation link");
        let unread = self.unread;
        let chat = div()
            .relative()
            .child(
                round(
                    "toggle-chat",
                    match (self.chat_open, unread) {
                        (true, _) => "Hide chat".to_owned(),
                        (false, 0) => "Chat".to_owned(),
                        (false, 1) => "Chat, 1 new message".to_owned(),
                        (false, n) => format!("Chat, {n} new messages"),
                    },
                    Icon::MessageCircle,
                    if self.chat_open {
                        Look::Secondary
                    } else {
                        Look::Plain
                    },
                    cx,
                    cx.listener(|this, _, window, cx| this.toggle_chat(window, cx)),
                )
                .aria_expanded(self.chat_open),
            )
            .when(unread > 0, |this| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .min_w(px(18.0))
                        .h(px(18.0))
                        .px_1()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme.accent)
                        .text_color(rgb(ON_ACCENT))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if unread > 99 {
                            "99+".to_owned()
                        } else {
                            unread.to_string()
                        }),
                )
            });
        let leave = round(
            "leave-room",
            "Leave the room",
            Icon::LogOut,
            Look::Plain,
            cx,
            cx.listener(|this, _, window, cx| this.ask_to_leave(false, window, cx)),
        );
        glass(cx)
            .absolute()
            .top_3()
            .left_3()
            .right_3()
            .h(px(56.0))
            .pl_4()
            .pr(px(6.0))
            .rounded_full()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title()),
            )
            .children(state)
            .when(wide, |this| this.child(people))
            .child(invite)
            .child(div().flex().child(chat).child(leave))
    }

    // --- Dock -------------------------------------------------------------------------------

    fn dock(&self, window: &Window, cx: &mut Context<Self>) -> Div {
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
                dock = dock.child(button(
                    "open-call",
                    label,
                    Some(Icon::Phone),
                    if self.room.call.members.is_empty() {
                        Look::Plain
                    } else {
                        Look::Primary
                    },
                    joining
                        || self.room.mode != ViewingMode::Screen
                            && self.room.call.members.is_empty(),
                    cx,
                    cx.listener(|this, _, window, cx| this.open_lobby(window, cx)),
                ));
            }
        }
        dock = dock.child(gap()).child(self.share_button(cx));
        let full = window.is_fullscreen();
        let fullscreen = round(
            "toggle-fullscreen",
            if full {
                "Leave full screen"
            } else {
                "Full screen"
            },
            if full { Icon::Minimize } else { Icon::Maximize },
            Look::Plain,
            cx,
            cx.listener(|_, _, window, _| window.toggle_fullscreen()),
        );
        dock.child(gap())
            .when(self.watching.is_some(), |this| {
                this.child(toggle(
                    "toggle-film-sound",
                    if self.film_muted {
                        "Turn the film’s sound on"
                    } else {
                        "Turn the film’s sound off"
                    },
                    (Icon::VolumeOn, Icon::VolumeOff),
                    !self.film_muted,
                    cx,
                    cx.listener(|this, _, _, cx| this.toggle_film_sound(cx)),
                ))
            })
            .child(fullscreen)
    }

    /// "Join Sarah", "Join the call" or "Start a call".
    fn call_title(&self) -> String {
        match self.room.call.members.as_slice() {
            [] => "Start a call".into(),
            [one] => format!("Join {}", words::name_of(&self.room, &one.participant_id)),
            _ => "Join the call".into(),
        }
    }

    fn microphone_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let on = self.call.microphone_on();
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

    fn camera_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let on = self.call.camera_wanted;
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

    fn share_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let (label, picture, look, disabled) = match &self.sharing.phase {
            ShareState::Live(live) if live.stopping => {
                ("Stopping…", Icon::MonitorX, Look::Destructive, true)
            }
            ShareState::Live(_) => ("Stop sharing", Icon::MonitorX, Look::Destructive, false),
            ShareState::Choosing => ("Choose what to share…", Icon::MonitorUp, Look::Plain, true),
            ShareState::Starting => ("Starting…", Icon::MonitorUp, Look::Plain, true),
            ShareState::Off => {
                let disabled = self.room.mode != ViewingMode::Screen;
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
        .into_any_element()
    }

    // --- Stage ------------------------------------------------------------------------------

    fn stage(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if self.room.mode != ViewingMode::Screen {
            return self
                .message("Watching Netflix", words::UNSUPPORTED_MODE, cx)
                .into_any_element();
        }
        if let Some(live) = self.sharing.live() {
            return self.presenting(live, cx).into_any_element();
        }
        if let Some(watching) = &self.watching {
            return div()
                .absolute()
                .size_full()
                .child(self.stage.clone())
                .children(self.film_state(watching.view.phase, cx))
                .into_any_element();
        }
        if self.call.is_in() {
            return self.people(true, window, cx).into_any_element();
        }
        self.nothing_on(window, cx).into_any_element()
    }

    /// What to say over the film while it does not simply play.
    fn film_state(&self, phase: ViewerPhase, cx: &mut Context<Self>) -> Option<AnyElement> {
        let presenter = self.someone_shares()?;
        let name = words::name_of(&self.room, presenter).to_owned();
        let showing = self.stage.read(cx).is_showing();
        let waiting = |text: String| {
            div()
                .id("film-state")
                .role(Role::Status)
                .aria_label(text.clone())
                .flex()
                .items_center()
                .gap_2()
                .px_4()
                .py_2()
                .rounded_full()
                .text_size(px(14.0))
                .child(spinner(px(16.0), cx))
                .child(text)
        };
        let content = match phase {
            ViewerPhase::Waiting | ViewerPhase::Connecting | ViewerPhase::Connected if showing => {
                return None;
            }
            ViewerPhase::Waiting | ViewerPhase::Connecting | ViewerPhase::Connected => {
                waiting(format!("Connecting to {name}’s screen…"))
            }
            ViewerPhase::Reconnecting => waiting(format!("Reconnecting to {name}’s screen…")),
            ViewerPhase::Failed => div()
                .id("film-state")
                .role(Role::Alert)
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .p_6()
                .max_w(px(380.0))
                .rounded(px(20.0))
                .text_size(px(14.0))
                .child(format!(
                    "{name}’s screen can’t be reached from here. Check your connection, or try \
                     another network."
                ))
                .child(button(
                    "watch-again",
                    "Try again",
                    None,
                    Look::Primary,
                    false,
                    cx,
                    cx.listener(|this, _, _, cx| this.watch_again(cx)),
                )),
        };
        Some(
            centred()
                .child(glass(cx).rounded(px(20.0)).child(content))
                .into_any_element(),
        )
    }

    fn presenting(&self, live: &Live, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let what = match (&live.shared.app, live.shared.kind) {
            (_, SourceKind::Display) => "your whole screen".to_owned(),
            (Some(app), SourceKind::Window) => app.clone(),
            (None, SourceKind::Window) => "a window".to_owned(),
        };
        let sound = match (live.shared.sound, live.sound_on, live.shared.kind) {
            (false, ..) => "Without sound.",
            (true, false, _) => "Its sound is paused.",
            (true, true, SourceKind::Window) => "With its sound. Nobody hears your other apps.",
            (true, true, SourceKind::Display) => {
                "With every sound this computer plays, except Vibe’s own."
            }
        };
        let others = self.others_names();
        let viewers = match (live.view.viewers, live.view.connected) {
            _ if self.others() == 0 => {
                "Nobody else is here yet. Whoever joins sees it right away.".to_owned()
            }
            (viewers, connected) if connected == 0 || viewers == 0 => {
                format!("Connecting to {others}…")
            }
            (viewers, connected) if connected < viewers => {
                format!("{connected} of {viewers} people are watching.")
            }
            (1, _) => format!("{others} is watching."),
            (viewers, _) => format!("{viewers} people are watching."),
        };
        let mut actions = div()
            .flex()
            .flex_wrap()
            .justify_center()
            .gap_2()
            .child(button(
                "stop-sharing",
                if live.stopping {
                    "Stopping…"
                } else {
                    "Stop sharing"
                },
                Some(Icon::MonitorX),
                Look::Destructive,
                live.stopping,
                cx,
                cx.listener(|this, _, _, cx| this.stop_sharing(cx)),
            ));
        if live.shared.sound {
            actions = actions.child(button(
                "toggle-shared-sound",
                if live.sound_on {
                    "Pause its sound"
                } else {
                    "Play its sound"
                },
                Some(if live.sound_on {
                    Icon::VolumeOn
                } else {
                    Icon::VolumeOff
                }),
                Look::Secondary,
                false,
                cx,
                cx.listener(|this, _, _, cx| this.toggle_shared_sound(cx)),
            ));
        }
        let mut reachable = self
            .room
            .participants
            .iter()
            .filter(|p| p.id != self.me && p.is_reachable());
        if let (Some(other), None) = (reachable.next(), reachable.next()) {
            let to: ParticipantId = other.id.clone();
            actions = actions.child(button(
                "hand-over",
                format!("Let {} share", other.display_name),
                None,
                Look::Secondary,
                live.stopping,
                cx,
                cx.listener(move |this, _, _, cx| this.hand_over(&to, cx)),
            ));
        }
        centred().bg(theme.background).child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .text_center()
                .gap_3()
                .max_w(px(520.0))
                .px_6()
                .child(
                    div()
                        .size(px(56.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme.accent_soft)
                        .child(
                            icon(Icon::MonitorUp)
                                .size(px(26.0))
                                .text_color(theme.accent),
                        ),
                )
                .child(
                    div()
                        .id("sharing-what")
                        .role(Role::Status)
                        .text_size(px(26.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("You’re sharing {what}")),
                )
                .child(
                    div()
                        .text_size(px(15.0))
                        .text_color(theme.muted)
                        .child(sound),
                )
                .child(
                    div()
                        .id("viewers")
                        .role(Role::Status)
                        .text_size(px(15.0))
                        .child(viewers),
                )
                .child(actions.pt_2()),
        )
    }

    fn nothing_on(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let alone = self.others() == 0;
        let tall = window.viewport_size().height > px(640.0);
        let (title, text) = if alone {
            (
                "Your room is ready.",
                "Invite someone, then pick something to watch.".to_owned(),
            )
        } else {
            let names = self.others_names();
            let verb = if self.others() == 1 { "is" } else { "are" };
            let first = names[..1].to_uppercase();
            (
                "Better together.",
                format!("{first}{} {verb} here. Let’s watch something.", &names[1..]),
            )
        };
        let share = button(
            "share-screen",
            "Share your screen",
            Some(Icon::MonitorUp),
            if alone {
                Look::Secondary
            } else {
                Look::Primary
            },
            self.sharing.is_busy(),
            cx,
            cx.listener(|this, _, window, cx| this.toggle_sharing(window, cx)),
        );
        let invite = alone.then(|| {
            button(
                "invite-someone",
                if self.copied.is_some() {
                    "Link copied"
                } else {
                    "Copy the invitation"
                },
                Some(if self.copied.is_some() {
                    Icon::Check
                } else {
                    Icon::Copy
                }),
                Look::Primary,
                false,
                cx,
                cx.listener(|this, _, _, cx| this.copy_invitation(cx)),
            )
        });
        centred().bg(theme.background).child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .text_center()
                .gap_4()
                .px_6()
                .when(tall, |this| {
                    this.children(living_room().map(|picture| {
                        img(picture)
                            .w(px(440.0))
                            .h(px(220.0))
                            .rounded(px(24.0))
                            .object_fit(ObjectFit::Cover)
                    }))
                })
                .child(
                    div()
                        .text_size(px(32.0))
                        .font_weight(FontWeight::BOLD)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(16.0))
                        .text_color(theme.muted)
                        .child(text),
                )
                .child(div().flex().gap_2().children(invite).child(share)),
        )
    }

    fn message(&self, title: &'static str, text: &'static str, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        centred().bg(theme.background).child(
            div()
                .id("room-message")
                .role(Role::Status)
                .flex()
                .flex_col()
                .items_center()
                .text_center()
                .gap_3()
                .max_w(px(460.0))
                .px_6()
                .child(
                    div()
                        .text_size(px(26.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(15.0))
                        .line_height(px(22.0))
                        .text_color(theme.muted)
                        .child(text),
                ),
        )
    }

    // --- People -----------------------------------------------------------------------------

    fn faces(&self) -> Vec<Face> {
        let Some(view) = self.call.view() else {
            return Vec::new();
        };
        let mine = Face {
            id: "my-face",
            index: 0,
            name: "You".into(),
            person: words::name_of(&self.room, &self.me).to_owned().into(),
            video: matches!(self.call.camera, CameraState::InCall)
                .then(|| self.call.preview.clone())
                .filter(|_| self.call.camera_wanted),
            muted: !self.call.microphone_on(),
            speaking: false,
            state: matches!(self.call.camera, CameraState::Starting)
                .then_some("Turning on your camera…"),
        };
        let theirs = view.members.iter().enumerate().map(|(index, member)| Face {
            id: "face",
            index,
            name: words::name_of(&self.room, &member.id).to_owned().into(),
            person: words::name_of(&self.room, &member.id).to_owned().into(),
            video: self
                .call
                .faces
                .get(&member.id)
                .filter(|_| member.video)
                .cloned(),
            muted: !member.audio,
            speaking: member.speaking,
            state: call_state(member),
        });
        theirs.chain([mine]).collect()
    }

    /// The call's videos: large when nothing else is on, small over a film.
    fn people(&self, large: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let faces = self.faces();
        let count = faces.len().max(1) as f32;
        let viewport = window.viewport_size();
        let chat = if self.chat_beside(window) {
            CHAT_WIDTH
        } else {
            0.0
        };
        let width = f32::from(viewport.width) - chat;
        let (tile_width, tile_height) = if large {
            let across = (width - 48.0 - 16.0 * (count - 1.0)) / count;
            let down = (f32::from(viewport.height) - 200.0) * 16.0 / 9.0;
            let tile = across.min(down).clamp(120.0, 760.0);
            (tile, tile * 9.0 / 16.0)
        } else {
            SMALL_TILE
        };
        let tiles = faces
            .into_iter()
            .map(|face| self.face(face, px(tile_width), px(tile_height), cx))
            .collect::<Vec<_>>();
        if large {
            return centred().bg(theme(cx).background).gap_4().children(tiles);
        }
        // Beside the dock when there is room, above it otherwise.
        let beside = width > SMALL_TILE.0 * 2.0 + 560.0;
        div()
            .absolute()
            .left_4()
            .bottom(px(if beside { 16.0 } else { 88.0 }))
            .flex()
            .flex_col()
            .gap_2()
            .children(tiles)
    }

    fn face(
        &self,
        face: Face,
        width: Pixels,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let showing = face
            .video
            .as_ref()
            .is_some_and(|video| video.read(cx).is_showing());
        let description = format!(
            "{}{}{}",
            face.name,
            if face.muted { ", microphone off" } else { "" },
            if face.video.is_some() {
                ", camera on"
            } else {
                ", camera off"
            },
        );
        div()
            .id((face.id, face.index))
            .role(Role::Image)
            .aria_label(description)
            .relative()
            .flex_none()
            .w(width)
            .h(height)
            .rounded(px(TILE_RADIUS))
            .bg(theme.secondary)
            .shadow_lg()
            .flex()
            .items_center()
            .justify_center()
            .when(!showing, |this| {
                this.child(avatar(&face.person, (height * 0.42).min(px(96.0))))
            })
            // Drawn even before its first picture: drawing is what tells it its size.
            .children(
                face.video
                    .map(|video| div().absolute().inset_0().child(video)),
            )
            .when(face.speaking && !face.muted, |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(TILE_RADIUS))
                        .border_3()
                        .border_color(theme.success),
                )
            })
            .child(
                caption(&theme)
                    .absolute()
                    .left_2()
                    .bottom_2()
                    .when(face.muted, |this| {
                        this.child(
                            icon(Icon::MicOff)
                                .size(px(12.0))
                                .text_color(theme.destructive),
                        )
                    })
                    .child(match face.state {
                        Some(state) => state.into(),
                        None => face.name,
                    }),
            )
    }

    // --- Sheets -----------------------------------------------------------------------------

    fn sheet(&self, sheet: Sheet, window: &Window, cx: &mut Context<Self>) -> Div {
        let (name, width, content) = match sheet {
            Sheet::Share => ("Share your screen", 480.0, self.share_sheet(cx)),
            Sheet::Lobby => ("Join the call", 440.0, self.lobby(cx)),
            Sheet::Leave { and_quit } => ("Leave the room?", 400.0, self.leave_sheet(and_quit, cx)),
        };
        let height = window.viewport_size().height - px(32.0);
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.4))
            .child(
                card(cx)
                    .id("sheet")
                    .role(Role::Dialog)
                    .aria_label(name)
                    .track_focus(&self.sheet_focus)
                    .tab_group()
                    .w(px(width))
                    .max_w_full()
                    .max_h(height)
                    .overflow_y_scroll()
                    .p_6()
                    .child(content),
            )
    }

    fn share_sheet(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let mut sheet = div().flex().flex_col().gap_4();
        if let Some(presenter) = self.someone_shares() {
            let name = words::name_of(&self.room, presenter).to_owned();
            return sheet
                .child(heading(
                    format!("{name} is sharing"),
                    if self.is_host() {
                        format!(
                            "One screen at a time. You can end {name}’s share, then start yours."
                        )
                    } else {
                        format!("One screen at a time. Ask {name} to stop, then share yours.")
                    },
                    &theme,
                ))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(self.close_button("Not now", cx))
                        .when(self.is_host(), |this| {
                            this.child(button(
                                "stop-their-share",
                                format!("End {name}’s share"),
                                Some(Icon::MonitorX),
                                Look::Destructive,
                                false,
                                cx,
                                cx.listener(|this, _, _, cx| this.stop_their_share(cx)),
                            ))
                        }),
                );
        }
        sheet = sheet.child(heading(
            "Share your screen",
            format!(
                "{} sees and hears only what you choose here.",
                if self.others() == 1 {
                    self.others_names()
                } else {
                    "Everyone in the room".into()
                }
            ),
            &theme,
        ));
        #[cfg(target_os = "windows")]
        if !self.sharing.sources.is_empty() {
            return sheet.child(self.source_list(cx));
        }
        let busy = self.sharing.is_busy();
        for (id, kind, picture, title) in [
            (
                "share-window",
                SourceKind::Window,
                Icon::AppWindow,
                "A window",
            ),
            (
                "share-display",
                SourceKind::Display,
                Icon::Monitor,
                "Your whole screen",
            ),
        ] {
            sheet = sheet.child(self.source(id, kind, picture, title, busy, cx));
        }
        let can_share_sound = [SourceKind::Window, SourceKind::Display]
            .into_iter()
            .any(|kind| self.sound_of(kind) != SoundScope::Unavailable);
        sheet
            .when(can_share_sound, |this| this.child(self.sound_choice(cx)))
            .child(self.quality_choice(cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(div().text_size(px(13.0)).text_color(theme.muted).children(
                        match self.sharing.phase {
                            ShareState::Choosing => {
                                Some("Choose in the window your system opened…")
                            }
                            ShareState::Starting => Some("Starting…"),
                            _ => None,
                        },
                    ))
                    .child(self.close_button("Not now", cx)),
            )
    }

    fn source(
        &self,
        id: &'static str,
        kind: SourceKind,
        picture: Icon,
        title: &'static str,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let sound = if self.sharing.with_sound {
            words::sound(kind, self.sound_of(kind))
        } else {
            "Only the picture, without sound."
        };
        div()
            .id(id)
            .children(places::mark(id))
            .role(Role::Button)
            .aria_label(title)
            .aria_description(sound)
            .flex()
            .items_center()
            .gap_4()
            .p_4()
            .rounded(px(16.0))
            .bg(theme.secondary)
            .border_2()
            .border_color(gpui::transparent_black())
            .when(busy, |this| this.opacity(0.5))
            .when(!busy, |this| {
                this.tab_index(0)
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.secondary_hover))
                    .focus_visible(|style| style.border_color(theme.accent))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.choose_source(kind, window, cx);
                    }))
            })
            .child(icon(picture).size(px(26.0)).text_color(theme.accent))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .line_height(px(18.0))
                            .text_color(theme.muted)
                            .child(sound),
                    ),
            )
    }

    #[cfg(target_os = "windows")]
    fn source_list(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .children(
                self.sharing
                    .sources
                    .iter()
                    .enumerate()
                    .map(|(index, source)| {
                        div()
                            .id(("source", index))
                            .role(Role::Button)
                            .aria_label(source.title().to_owned())
                            .tab_index(0)
                            .cursor_pointer()
                            .px_4()
                            .py_3()
                            .rounded(px(12.0))
                            .border_2()
                            .border_color(gpui::transparent_black())
                            .hover(|style| style.bg(theme.secondary))
                            .focus_visible(|style| style.border_color(theme.accent))
                            .truncate()
                            .child(source.title().to_owned())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let mut sources = std::mem::take(&mut this.sharing.sources);
                                if index < sources.len() {
                                    let pick = sources.swap_remove(index);
                                    this.share(crate::devices::Choice::Real(pick), window, cx);
                                }
                            }))
                    }),
            )
            .child(div().flex().justify_end().pt_2().child(button(
                "back",
                "Back",
                None,
                Look::Secondary,
                false,
                cx,
                cx.listener(|this, _, _, cx| {
                    this.sharing.sources.clear();
                    cx.notify();
                }),
            )))
    }

    fn sound_choice(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let on = self.sharing.with_sound;
        div()
            .id("with-sound")
            .children(places::mark("with-sound"))
            .role(Role::Switch)
            .aria_label("Share the sound too")
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .tab_index(0)
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .p_2()
            .rounded(px(12.0))
            .border_2()
            .border_color(gpui::transparent_black())
            .focus_visible(|style| style.border_color(theme.accent))
            .text_size(px(14.0))
            .child("Share the sound too")
            .child(
                div()
                    .w(px(44.0))
                    .h(px(26.0))
                    .p(px(3.0))
                    .rounded_full()
                    .flex()
                    .bg(if on {
                        theme.accent
                    } else {
                        theme.secondary_hover
                    })
                    .when(on, |this| this.justify_end())
                    .child(div().size(px(20.0)).rounded_full().bg(gpui::white())),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.sharing.with_sound = !this.sharing.with_sound;
                cx.notify();
            }))
    }

    fn quality_choice(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let chosen = self.sharing.quality;
        let details = QUALITIES
            .iter()
            .find(|(id, ..)| *id == chosen)
            .map_or("", |(_, _, details)| details);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .id("quality")
                    .role(Role::RadioGroup)
                    .aria_label("Quality")
                    .flex()
                    .p(px(3.0))
                    .rounded_full()
                    .bg(theme.secondary)
                    .children(QUALITIES.iter().enumerate().map(|(index, (id, name, _))| {
                        let (id, on) = (*id, *id == chosen);
                        div()
                            .id(("quality", index))
                            .role(Role::RadioButton)
                            .aria_label(*name)
                            .aria_selected(on)
                            .tab_index(0)
                            .flex_1()
                            .h(px(32.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .border_2()
                            .border_color(gpui::transparent_black())
                            .focus_visible(|style| style.border_color(theme.accent))
                            .text_size(px(13.0))
                            .when(on, |this| this.bg(theme.card).shadow_sm())
                            .child(*name)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.sharing.quality = id;
                                cx.notify();
                            }))
                    })),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(theme.muted)
                    .child(details),
            )
    }

    fn lobby(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let joining = matches!(self.call.phase, CallState::Joining);
        let showing = self.call.camera_wanted && self.call.preview.read(cx).is_showing();
        let state = match (self.call.camera_wanted, showing) {
            (_, true) => None,
            (true, false) => Some("Turning on your camera…"),
            (false, _) => Some("Your camera is off"),
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(heading(
                self.call_title(),
                "Talk and see each other while you watch. Check how you look first.",
                &theme,
            ))
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(220.0))
                    .rounded(px(TILE_RADIUS))
                    .bg(theme.secondary)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(14.0))
                    .text_color(theme.muted)
                    .children(state)
                    .when(self.call.camera_wanted, |this| {
                        this.child(div().absolute().inset_0().child(self.call.preview.clone()))
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.microphone_button(cx))
                    .child(self.camera_button(cx))
                    .child(div().flex_1())
                    .child(self.close_button("Not now", cx))
                    .child(button(
                        "join-call",
                        if joining { "Joining…" } else { "Join" },
                        None,
                        Look::Primary,
                        joining,
                        cx,
                        cx.listener(|this, _, window, cx| this.join_call(window, cx)),
                    )),
            )
    }

    fn leave_sheet(&self, and_quit: bool, cx: &mut Context<Self>) -> Div {
        let what = match (self.sharing.is_live(), self.call.is_in()) {
            (true, true) => "You’ll stop sharing your screen and leave the call.",
            (true, false) => "You’ll stop sharing your screen.",
            (false, _) => "You’ll leave the call.",
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(heading(
                "Leave the room?",
                format!("{what} You can come back any time with the same link."),
                &theme(cx),
            ))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(self.close_button("Stay", cx))
                    .child(button(
                        "confirm-leave",
                        if and_quit { "Leave and quit" } else { "Leave" },
                        None,
                        Look::Destructive,
                        false,
                        cx,
                        cx.listener(move |this, _, _, cx| this.leave(and_quit, cx)),
                    )),
            )
    }

    fn close_button(
        &self,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        button(
            "close-sheet",
            label,
            None,
            Look::Secondary,
            false,
            cx,
            cx.listener(|this, _, window, cx| this.close_sheet(window, cx)),
        )
    }

    // --- Around it --------------------------------------------------------------------------

    fn notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = theme(cx);
        let notice = self.notice.as_ref()?;
        let settings = notice.settings.map(|page| {
            button(
                "open-settings",
                "Open settings",
                None,
                Look::Secondary,
                false,
                cx,
                cx.listener(move |_, _, _, cx| cx.open_url(page)),
            )
        });
        Some(
            div()
                .absolute()
                .top(px(80.0))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    card(cx)
                        .id("notice")
                        .role(if notice.problem {
                            Role::Alert
                        } else {
                            Role::Status
                        })
                        .aria_label(notice.text.clone())
                        .occlude()
                        .mx_4()
                        .max_w(px(520.0))
                        .pl_4()
                        .pr_2()
                        .py_1()
                        .flex()
                        .items_center()
                        .gap_3()
                        .when(notice.problem, |this| {
                            this.child(icon(Icon::TriangleAlert).text_color(theme.destructive))
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .py_2()
                                .text_size(px(14.0))
                                .line_height(px(19.0))
                                .child(notice.text.clone()),
                        )
                        .children(settings)
                        .child(round(
                            "dismiss-notice",
                            "Close",
                            Icon::X,
                            Look::Plain,
                            cx,
                            cx.listener(|this, _, _, cx| this.dismiss_notice(cx)),
                        )),
                )
                .into_any_element(),
        )
    }

    /// Next to the stage rather than over it.
    fn chat_beside(&self, window: &Window) -> bool {
        self.chat_open && window.viewport_size().width > px(900.0)
    }

    fn chat_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        if !self.chat_open {
            return None;
        }
        let theme = theme(cx);
        let beside = self.chat_beside(window);
        let close = round(
            "close-chat",
            "Hide chat",
            Icon::X,
            Look::Plain,
            cx,
            cx.listener(|this, _, window, cx| this.toggle_chat(window, cx)),
        );
        Some(
            div()
                .w(px(CHAT_WIDTH))
                .flex_none()
                .flex()
                .flex_col()
                .bg(theme.card)
                .border_color(theme.border)
                .when(beside, |this| this.h_full().border_l_1())
                // Between the header and the dock, so that both stay in reach.
                .when(!beside, |this| {
                    this.absolute()
                        .top(px(80.0))
                        .right_3()
                        .bottom(px(88.0))
                        .rounded(px(20.0))
                        .border_1()
                        .shadow_lg()
                        .occlude()
                })
                .child(
                    div()
                        .h(px(56.0))
                        .flex_none()
                        .pl_4()
                        .pr_2()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Chat")
                        .child(close),
                )
                .child(div().flex_1().min_h_0().child(self.chat.clone())),
        )
    }

    /// Header and dock, which fade away while a film runs and nobody moves.
    fn controls(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let shown = self.controls_shown;
        let controls = div()
            .absolute()
            .inset_0()
            .child(self.header(window, cx))
            .child(
                div()
                    .absolute()
                    .bottom_4()
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(self.dock(window, cx)),
            );
        if cx.reduce_motion() {
            return controls
                .opacity(if shown { 1.0 } else { 0.0 })
                .into_any_element();
        }
        controls
            .with_animation(
                if shown { "shown" } else { "hidden" },
                Animation::new(FADE),
                move |controls, step| controls.opacity(if shown { step } else { 1.0 - step }),
            )
            .into_any_element()
    }
}

fn centred() -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
}

fn heading(title: impl Into<SharedString>, text: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(
            div()
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(theme.muted)
                .child(text.into()),
        )
}

fn call_state(member: &CallMember) -> Option<&'static str> {
    match member.phase {
        CallPhase::Connected => None,
        CallPhase::Connecting => Some("Connecting…"),
        CallPhase::Reconnecting => Some("Reconnecting…"),
        CallPhase::Failed => Some("Can’t connect"),
    }
}

impl Render for RoomView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let film = self.watching.is_some() || self.sharing.is_live();
        let small_people = film && self.call.is_in() && self.room.mode == ViewingMode::Screen;
        div()
            .id("room")
            .key_context("Room")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .bg(if self.watching.is_some() {
                theme.stage
            } else {
                theme.background
            })
            .text_color(theme.foreground)
            .text_size(px(14.0))
            .on_mouse_move(cx.listener(|this, _, _, cx| this.touch(cx)))
            .on_action(cx.listener(|this, _: &ToggleMicrophone, _, cx| {
                this.toggle_microphone(cx);
                this.touch(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleCamera, _, cx| {
                // Without a call or its lobby there is nothing that shows the camera.
                if this.call.is_in() || this.sheet == Some(Sheet::Lobby) {
                    this.toggle_camera(cx);
                    this.touch(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleSharing, window, cx| {
                this.toggle_sharing(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleChat, window, cx| {
                this.toggle_chat(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CopyInvitation, _, cx| this.copy_invitation(cx)))
            .on_action(|_: &ToggleFullscreen, window, _| window.toggle_fullscreen())
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.dismiss(window, cx)))
            .on_action(cx.listener(|this, _: &NextControl, window, cx| {
                this.move_focus(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousControl, window, cx| {
                this.move_focus(false, window, cx);
            }))
            .relative()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.stage(window, cx))
                    .when(small_people, |this| {
                        this.child(self.people(false, window, cx))
                    })
                    .child(self.controls(window, cx))
                    .children(self.notice(cx)),
            )
            .children(self.chat_panel(window, cx))
            .children(self.sheet.map(|sheet| self.sheet(sheet, window, cx)))
            .when(self.leaving, |this| {
                this.child(centred().bg(theme.background).occlude().child("Leaving…"))
            })
    }
}
