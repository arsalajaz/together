//! How the room looks.

mod browser_tab;
mod companion;
mod connection;
mod devices;
mod dock;
mod faces;
mod film;
mod header;
mod invite;
mod netflix;
mod notices;
mod people;
mod photos;
mod popouts;
mod presenting;
mod quality;
mod seating;
mod settings;
mod share_sheet;
mod sheets;
mod shortcuts;
mod stage;

pub use settings::appearance_choice;

use super::{
    CopyInvitation, Dismiss, NextControl, Panel, PreviousControl, RoomView, Sheet, ShowShortcuts,
    ToggleCamera, ToggleChat, ToggleFilmSound, ToggleFullscreen, ToggleMicrophone, ToggleSharing,
    ToggleTheater,
};
use crate::assets::Icon;
use crate::theme::{Theme, theme};
use crate::ui::button::{Look, round};
use crate::ui::places;
use gpui::{
    Animation, AnimationExt, AnyElement, Context, Div, FontWeight, Role, SharedString, Stateful,
    Window, div, prelude::*, px,
};
use std::time::Duration;

const PANEL_WIDTH: f32 = 320.0;
const FADE: Duration = Duration::from_millis(200);

impl RoomView {
    /// Next to the stage rather than over it.
    pub(super) fn panel_beside(&self, window: &Window) -> bool {
        self.panel_shown().is_some() && window.viewport_size().width > px(900.0)
    }

    fn side_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let panel = self.panel_shown()?;
        let theme = theme(cx);
        let beside = self.panel_beside(window);
        let (id, title, close, content) = match panel {
            Panel::Chat => (
                "chat",
                "Chat",
                "Hide chat",
                self.chat.clone().into_any_element(),
            ),
            Panel::People => (
                "people",
                "People in this room",
                "Hide people",
                self.people_list(cx).into_any_element(),
            ),
        };
        let close = round(
            format!("close-{id}"),
            close,
            Icon::X,
            Look::Plain,
            cx,
            cx.listener(move |this, _, window, cx| this.toggle_panel(panel, window, cx)),
        );
        Some(
            div()
                .id("side-panel")
                .children(places::mark("side-panel"))
                .relative()
                .role(Role::Complementary)
                .aria_label(title)
                .track_focus(&self.panel_focus)
                .w(px(PANEL_WIDTH))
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
                        .bottom(px(self.below(window) - 4.0))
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
                        .child(title)
                        .child(close),
                )
                .child(div().flex_1().min_h_0().child(content)),
        )
    }

    /// Header and dock, which fade away while a film runs and nobody moves.
    pub(super) fn controls(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let shown = self.controls_shown;
        let state = if shown { "shown" } else { "hidden" };
        let controls = div()
            .absolute()
            .inset_0()
            .children(places::mark_text("controls", state))
            .children(self.header_shown().then(|| self.header(window, cx)))
            .child(
                div()
                    .absolute()
                    .bottom_4()
                    .left_0()
                    .right_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .when(self.bars_stacked(window), |this| this.flex_col_reverse())
                    .children(self.dock_shown().then(|| self.dock(window, cx)))
                    .when(self.watching.is_some(), |this| {
                        this.child(self.film_bar(window, cx))
                    }),
            );
        if cx.reduce_motion() {
            return controls
                .opacity(if shown { 1.0 } else { 0.0 })
                .into_any_element();
        }
        controls
            .with_animation(state, Animation::new(FADE), move |controls, step| {
                controls.opacity(if shown { step } else { 1.0 - step })
            })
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

impl Render for RoomView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        self.tidy_seating();
        self.keep_out_of_captures(window);
        self.call.demand.begin(window);
        let (stage, pictures_only) = self.stage(window, cx);
        self.tell_demand();
        self.pictures_only = pictures_only;
        // The film's keys also work before anybody has clicked anything.
        let film_keys = self.watching.is_some() && self.focus.is_focused(window);
        div()
            .id("room")
            .key_context(if film_keys { "Room Film" } else { "Room" })
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .bg(if self.is_dark_stage() {
                theme.stage
            } else {
                theme.background
            })
            .text_color(theme.foreground)
            .text_size(px(14.0))
            .on_mouse_move(cx.listener(|this, _, _, cx| this.touch(cx)))
            // Without a call or its lobby nothing would show that they are on.
            .on_action(cx.listener(|this, _: &ToggleMicrophone, _, cx| {
                if this.call.is_in() || this.sheet == Some(Sheet::Lobby) {
                    this.toggle_microphone(cx);
                    this.touch(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleCamera, _, cx| {
                if this.call.is_in() || this.sheet == Some(Sheet::Lobby) {
                    this.toggle_camera(cx);
                    this.touch(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleSharing, window, cx| {
                this.toggle_sharing(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleChat, window, cx| {
                this.toggle_panel(Panel::Chat, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CopyInvitation, window, cx| {
                this.copy_invitation(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleFullscreen, window, cx| {
                this.toggle_fullscreen(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleFilmSound, _, cx| this.toggle_film_sound(cx)))
            .on_action(cx.listener(|this, _: &ToggleTheater, _, cx| this.toggle_theater(cx)))
            .on_action(cx.listener(|this, _: &ShowShortcuts, window, cx| {
                if this.sheet.is_none() {
                    this.open_sheet(Sheet::Shortcuts, window, cx);
                }
            }))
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
                    .child(stage)
                    .child(self.controls(window, cx))
                    .children(self.photo_tray(window, cx))
                    .when(self.panel_beside(window), |this| {
                        this.children(self.notices(window, cx))
                    }),
            )
            .children(self.side_panel(window, cx))
            .when(!self.panel_beside(window), |this| {
                this.children(self.notices(window, cx))
            })
            .children(self.sheet.map(|sheet| self.sheet(sheet, window, cx)))
            .when(self.leaving, |this| {
                this.child(centred().bg(theme.background).occlude().child("Leaving…"))
            })
    }
}
