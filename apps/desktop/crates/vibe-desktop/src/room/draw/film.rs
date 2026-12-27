//! What somebody else shares, and the bar with its controls.

use super::stage::{ABOVE, BELOW};
use crate::assets::Icon;
use crate::layout::Area;
use crate::preferences::preferences;
use crate::room::connection::film_rows;
use crate::room::popouts::Popout;
use crate::room::{RoomView, Watching};
use crate::theme::theme;
use crate::ui::button::{Look, round, toggle};
use crate::ui::parts::glass;
use crate::ui::places;
use crate::ui::slider::slider;
use crate::ui::video::VideoView;
use crate::words;
use gpui::{ClickEvent, Context, Div, Entity, Role, Stateful, Window, div, prelude::*, px};
use vibe_render::Purpose;

/// The dock and the film's bar next to each other.
const BOTH_BARS: f32 = 960.0;
/// One bar, and what is between two.
const ROW: f32 = 64.0;

impl RoomView {
    /// The film is never cropped, whatever shape the window has. A click gives it the keyboard.
    pub(super) fn film(
        &self,
        watching: &Watching,
        area: Area,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let level = watching
            .readings
            .as_ref()
            .and_then(|now| now.audio.as_ref());
        let level = level.map_or(0.0, |audio| audio.level);
        let ring = self.film.focus.is_focused(window) && window.last_input_was_keyboard();
        div()
            .id("film")
            .children(places::mark_text("film", format!("{level:.3}")))
            .children(places::mark_text(
                "film-pictures",
                self.stage.read(cx).count().to_string(),
            ))
            .role(Role::Video)
            .aria_label(self.film_title())
            .key_context("Film")
            .track_focus(&self.film.focus)
            .absolute()
            .size_full()
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                if event.click_count() == 2 {
                    this.toggle_fullscreen(window, cx);
                }
            }))
            .child(self.stage_picture(cx))
            .when(ring, |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .border_2()
                        .border_color(theme(cx).accent),
                )
            })
            .children(self.film_state(watching.view.phase, self.stage.read(cx).is_showing(), cx))
            .children(
                self.film
                    .details
                    .then(|| self.film_details(watching, area, cx)),
            )
    }

    /// The picture of the film, enhanced if that is what the person wants.
    pub(super) fn stage_picture(&self, cx: &mut Context<Self>) -> Entity<VideoView> {
        let purpose = preferences(cx).enhance_film.then_some(Purpose::Share);
        self.stage
            .update(cx, |stage, cx| stage.enhance(purpose, cx));
        self.stage.clone()
    }

    /// Outside a call there is no use for the dock in a theater.
    pub(super) fn dock_shown(&self) -> bool {
        !self.film.theater || self.call.is_in()
    }

    /// Too narrow for the dock and the film's bar next to each other.
    pub(super) fn bars_stacked(&self, window: &Window) -> bool {
        self.watching.is_some() && self.dock_shown() && self.stage_width(window) < BOTH_BARS + 32.0
    }

    /// What the bars at the bottom cover.
    pub(super) fn below(&self, window: &Window) -> f32 {
        BELOW + if self.bars_stacked(window) { ROW } else { 0.0 }
    }

    pub(super) fn film_bar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let loudness = self.film.loudness;
        let view = cx.entity().downgrade();
        let volume = slider(
            "film-volume",
            "The film’s volume",
            loudness.gain(),
            px(112.0),
            move |level, done, _, cx| {
                let _ = view.update(cx, |this, cx| this.set_film_volume(level, done, cx));
            },
        );
        let chosen = |on| if on { Look::Secondary } else { Look::Plain };
        glass(cx)
            .key_context("Film")
            .p(px(6.0))
            .rounded_full()
            .flex()
            .items_center()
            .gap_1()
            .child(self.film_sound_button(cx))
            .child(volume)
            .child(div().w_1())
            .child(self.enhance_film_button(cx))
            .child(
                round(
                    "toggle-film-details",
                    if self.film.details {
                        "Hide connection details"
                    } else {
                        "Connection details"
                    },
                    Icon::Activity,
                    chosen(self.film.details),
                    cx,
                    cx.listener(|this, _, _, cx| this.toggle_film_details(cx)),
                )
                .aria_expanded(self.film.details),
            )
            .child(
                round(
                    "toggle-theater",
                    if self.film.theater {
                        "Show everything again"
                    } else {
                        "Theater: nothing but the film"
                    },
                    Icon::Theater,
                    chosen(self.film.theater),
                    cx,
                    cx.listener(|this, _, _, cx| this.toggle_theater(cx)),
                )
                .aria_keyshortcuts("t"),
            )
            .child(self.popout_button(Popout::Film, cx))
            .child(self.fullscreen_button(window, cx).aria_keyshortcuts("f"))
    }

    fn enhance_film_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = preferences(cx).enhance_film;
        round(
            "toggle-film-enhancement",
            words::enhance_film(on, self.stage.read(cx).mode()),
            Icon::Sparkles,
            if on { Look::Secondary } else { Look::Plain },
            cx,
            cx.listener(|this, _, _, cx| this.toggle_film_enhancement(cx)),
        )
        .aria_toggled(on.into())
    }

    pub(super) fn film_sound_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let loudness = self.film.loudness;
        toggle(
            "toggle-film-sound",
            if loudness.is_silent() {
                "Turn the film’s sound on"
            } else {
                "Turn the film’s sound off"
            },
            (
                if loudness.gain() < 0.5 {
                    Icon::VolumeLow
                } else {
                    Icon::VolumeOn
                },
                Icon::VolumeOff,
            ),
            !loudness.is_silent(),
            cx,
            cx.listener(|this, _, _, cx| this.toggle_film_sound(cx)),
        )
        .aria_keyshortcuts("m")
    }

    pub(super) fn fullscreen_button(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let full = self.is_full(window);
        round(
            "toggle-fullscreen",
            if full {
                "Leave full screen"
            } else {
                "Full screen"
            },
            if full { Icon::Minimize } else { Icon::Maximize },
            Look::Plain,
            cx,
            cx.listener(|this, _, window, cx| this.toggle_fullscreen(window, cx)),
        )
    }

    /// The numbers, over the film.
    fn film_details(
        &self,
        watching: &Watching,
        area: Area,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = theme(cx);
        let rows = match &watching.readings {
            Some(stats) => film_rows(stats, self.stage.read(cx).mode()),
            None => vec![("Connection", words::film_phase(watching.view.phase).into())],
        };
        let spoken: Vec<String> = rows
            .iter()
            .map(|(name, value)| format!("{name}: {value}"))
            .collect();
        let spoken = spoken.join(", ");
        glass(cx)
            .id("film-details")
            .children(places::mark_text("film-details", &spoken))
            .role(Role::Group)
            .aria_label("Connection details")
            .aria_description(spoken)
            .absolute()
            .left_4()
            .top(px(if self.header_shown() {
                (ABOVE - area.top).max(16.0)
            } else {
                16.0
            }))
            .w(px(264.0))
            .px_3()
            .py_2()
            .rounded(px(14.0))
            .text_size(px(12.0))
            .line_height(px(18.0))
            .children(rows.into_iter().map(|(name, value)| {
                div()
                    .flex()
                    .justify_between()
                    .gap_4()
                    .child(div().flex_none().text_color(theme.muted).child(name))
                    .child(div().min_w_0().truncate().child(value))
            }))
    }
}
