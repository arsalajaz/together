//! Netflix night: getting ready, what plays, and how everyone is doing.

use crate::assets::{Icon, icon};
use crate::layout::Area;
use crate::preferences::preferences;
use crate::room::RoomView;
use crate::room::netflix::{Control, Progress, SKIP};
use crate::theme::theme;
use crate::ui::button::{Look, button, custom, round};
use crate::ui::parts::{avatar, card};
use crate::ui::places;
use crate::words::{self, Player};
use gpui::{
    AnyElement, Context, Div, FontWeight, Role, SharedString, Stateful, div, prelude::*, px,
};
use vibe_protocol::room::Participant;

const WIDTH: f32 = 720.0;

impl RoomView {
    /// The film itself is in the browser. This is everything around it.
    pub(super) fn netflix(&self, area: Area, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let narrow = area.width < 560.0;
        let ready = self.progress() == Progress::Ready;
        let title = div()
            .flex()
            .flex_col()
            .items_start()
            .gap_1()
            .child(
                div()
                    .text_size(px(24.0))
                    .font_weight(FontWeight::BOLD)
                    .child("Netflix night."),
            )
            .child(div().line_height(px(20.0)).text_color(theme.muted).child(
                "Everyone watches on their own account. Vibe keeps play, pause and \
                         skipping in step.",
            ))
            // Below the words, where no notice covers it.
            .child(
                div()
                    .mt_2()
                    .child(self.return_to_screen(Look::Secondary, cx)),
            );
        let setup = if ready {
            self.all_set(cx).into_any_element()
        } else {
            self.setup(cx).into_any_element()
        };
        let (before, after) = if ready {
            (None, Some(setup))
        } else {
            (Some(setup), None) // Getting ready comes first.
        };
        let page = div().id("netflix").size_full().overflow_y_scroll().child(
            div()
                .w_full()
                .max_w(px(WIDTH))
                .mx_auto()
                .px_2()
                .py_4()
                .flex()
                .flex_col()
                .gap_4()
                .child(title)
                .children(before)
                .child(self.now_playing(narrow, cx))
                .child(self.readiness(cx))
                .children(after)
                .child(
                    div()
                        .text_center()
                        .text_size(px(13.0))
                        .text_color(theme.muted)
                        .child("Vibe never sees your Netflix login or the video."),
                ),
        );
        div()
            .relative()
            .size_full()
            .children(places::mark("netflix"))
            .child(page)
    }

    fn now_playing(&self, narrow: bool, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let playback = &self.room.playback;
        let on = playback.media_id.is_some();
        let title: SharedString = match (&playback.title, on) {
            (Some(title), true) => title.clone().into(),
            (None, true) => "Something on Netflix".into(),
            (_, false) => "Nothing picked yet".into(),
        };
        let waiting = words::waiting_for(&self.room);
        let (state, colour) = if waiting.is_some() {
            ("Waiting", theme.warning)
        } else if playback.playing {
            ("Playing", theme.success)
        } else {
            ("Paused", theme.muted)
        };
        let badge = on.then(|| {
            div()
                .id("netflix-status")
                .children(places::mark_text("netflix-status", state))
                .relative()
                .role(Role::Status)
                .flex_none()
                .px_3()
                .py(px(3.0))
                .rounded_full()
                .bg(theme.secondary)
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colour)
                .child(state)
        });
        let time = words::timecode(self.position());
        let rate = playback.playback_rate;
        let clock = on.then(|| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .children(places::mark_text("netflix-position", &time))
                        .relative()
                        .text_size(px(28.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(time),
                )
                .when((rate - 1.0).abs() > 0.001, |this| {
                    this.child(
                        div()
                            .text_color(theme.muted)
                            .child(format!("{rate}× speed")),
                    )
                })
                .children(waiting.map(|text| {
                    div()
                        .children(places::mark_text("netflix-waiting", &text))
                        .relative()
                        .text_color(theme.muted)
                        .child(text)
                }))
        });
        let open = button(
            "open-netflix",
            if on {
                "Open it on Netflix"
            } else {
                "Open Netflix"
            },
            Some(Icon::External),
            // The next thing to do, until the player is there.
            if self.progress() == Progress::NoPlayer {
                Look::Primary
            } else {
                Look::Secondary
            },
            false,
            cx,
            cx.listener(|this, _, _, cx| this.open_netflix(cx)),
        );
        let in_step = button(
            "netflix-resync",
            "Get everyone in step",
            Some(Icon::Refresh),
            Look::Plain,
            self.is_getting_in_step(),
            cx,
            cx.listener(|this, _, _, cx| this.get_in_step(cx)),
        );
        let mut controls = div().flex().flex_wrap().items_center().gap_2();
        if self.can_play() {
            controls = controls
                .children(self.playback_buttons("netflix", cx))
                .child(in_step);
        } else if on {
            controls = controls.child(
                div()
                    .id("why-not-play")
                    .children(places::mark("why-not-play"))
                    .relative()
                    .text_color(theme.muted)
                    .child(words::only_host_plays(&self.room)),
            );
        }
        card(cx)
            .p_5()
            .when(narrow, |this| this.p_4())
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(small_heading("Now playing", theme.muted.into()))
                            .child(
                                div()
                                    .id("netflix-title")
                                    .children(places::mark_text("netflix-title", &title))
                                    .relative()
                                    .role(Role::Heading)
                                    .aria_label(title.clone())
                                    .truncate()
                                    .text_size(px(20.0))
                                    .font_weight(FontWeight::BOLD)
                                    .child(title),
                            )
                            .when(!on, |this| {
                                this.child(div().text_color(theme.muted).child(
                                    "Open Netflix and start something. The whole room follows.",
                                ))
                            }),
                    )
                    .children(badge),
            )
            .children(clock)
            .child(controls.child(open))
    }

    /// Back, play or pause, and ahead: for everyone.
    pub(super) fn playback_buttons(
        &self,
        place: &'static str,
        cx: &mut Context<Self>,
    ) -> [AnyElement; 3] {
        let playing = self.room.playback.playing;
        let skip = |(id, label, picture, by), cx: &mut Context<Self>| {
            let click = cx.listener(move |this, _, _, cx| this.control(Control::Skip(by), cx));
            custom(format!("{place}-{id}"), label, Look::Plain, cx, click)
                .size(px(44.0))
                .relative()
                .child(
                    icon(picture)
                        .size(px(26.0))
                        .text_color(theme(cx).foreground),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .pt(px(1.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(9.0))
                        .font_weight(FontWeight::BOLD)
                        .child("10"),
                )
                .into_any_element()
        };
        let (label, picture, control) = if playing {
            ("Pause for everyone", Icon::Pause, Control::Pause)
        } else {
            ("Play for everyone", Icon::Play, Control::Play)
        };
        [
            skip(("back", "Back 10 seconds", Icon::SkipBack, -SKIP), cx),
            round(
                format!("{place}-play-pause"),
                label,
                picture,
                Look::Primary,
                cx,
                cx.listener(move |this, _, _, cx| this.control(control, cx)),
            )
            .into_any_element(),
            skip(("ahead", "Forward 10 seconds", Icon::SkipAhead, SKIP), cx),
        ]
    }

    fn readiness(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let details = preferences(cx).connection_details;
        let (ready, all) = self.ready_players();
        let count = (all > 0).then(|| format!("{ready} of {all} ready"));
        let row = |(index, person): (usize, &Participant)| {
            let (text, player) = words::readiness(person, details);
            let colour = match player {
                Player::Away => theme.muted,
                Player::Behind => theme.warning,
                Player::InStep => theme.success,
            };
            let name = &person.display_name;
            div()
                .id(("readiness", index))
                .children(places::mark_text(format!("readiness-{index}"), &text))
                .relative()
                .role(Role::ListItem)
                .aria_label(format!("{name}: {text}"))
                .flex()
                .items_center()
                .gap_3()
                .child(avatar(name, px(26.0), cx))
                .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(13.0))
                        .text_color(colour)
                        .child(text),
                )
        };
        let rows: Vec<_> = self.room.participants.iter().enumerate().map(row).collect();
        card(cx)
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(small_heading("Who’s ready", theme.foreground.into()))
                    .children(count.map(|count| {
                        div()
                            .children(places::mark_text("netflix-ready-count", &count))
                            .relative()
                            .text_size(px(13.0))
                            .text_color(theme.muted)
                            .child(count)
                    })),
            )
            .child(
                div()
                    .id("readiness")
                    .role(Role::List)
                    .aria_label("Who is ready")
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(rows),
            )
    }

    /// What this person has to do before they can watch with the others.
    fn setup(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let progress = self.progress();
        let accent = theme(cx).accent;
        let text = |text: &'static str| div().line_height(px(20.0)).child(text).into_any_element();
        let connect = match progress {
            Progress::NoExtension => self.connect_extension(cx).into_any_element(),
            _ => div()
                .flex()
                .ml(px(-18.0)) // Its picture begins where the words above do.
                .child(self.disconnect_button(cx))
                .into_any_element(),
        };
        card(cx)
            .id("netflix-setup")
            .children(places::mark("netflix-setup"))
            .relative()
            .role(Role::Group)
            .aria_label("Get set up for Netflix")
            .border_color(accent)
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::BOLD)
                    .child("Get set up for Netflix"),
            )
            .child(step(
                "step-extension",
                "Connect the Vibe extension in your browser",
                progress > Progress::NoExtension,
                Some(connect),
                cx,
            ))
            .child(step(
                "step-netflix",
                "Open Netflix in that browser",
                progress > Progress::NoPlayer,
                (progress == Progress::NoPlayer).then(|| {
                    text("With your own account. Pick something to watch, or join what is on.")
                }),
                cx,
            ))
            .child(step(
                "step-ready",
                "Ready to watch together",
                progress == Progress::Ready,
                (progress == Progress::Loading)
                    .then(|| text("Waiting for Netflix’s player to load…")),
                cx,
            ))
    }

    fn all_set(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        card(cx)
            .pl_5()
            .pr_2()
            .py_2()
            .flex()
            .items_center()
            .gap_2()
            .children(places::mark("netflix-all-set"))
            .relative()
            .child(icon(Icon::CircleCheck).text_color(theme.success))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.success)
                    .child("You’re all set"),
            )
            .child(self.disconnect_button(cx))
    }
}

fn small_heading(text: &'static str, colour: gpui::Hsla) -> Div {
    div()
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colour)
        .child(text)
}

fn step(
    id: &'static str,
    label: &'static str,
    done: bool,
    more: Option<AnyElement>,
    cx: &Context<RoomView>,
) -> Stateful<Div> {
    let theme = theme(cx);
    let state = if done { "done" } else { "not done yet" };
    let mark = if done {
        icon(Icon::CircleCheck)
            .size(px(20.0))
            .text_color(theme.success)
            .into_any_element()
    } else {
        div()
            .flex_none()
            .size(px(20.0))
            .rounded_full()
            .border_2()
            .border_color(theme.muted)
            .into_any_element()
    };
    div()
        .id(id)
        .children(places::mark_text(id, state))
        .relative()
        .role(Role::Group)
        .aria_label(format!("{label}: {state}"))
        .flex()
        .gap_3()
        .child(mark)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_size(px(15.0))
                        .when(done, |this| this.text_color(theme.muted))
                        .when(!done, |this| this.font_weight(FontWeight::MEDIUM))
                        .child(label),
                )
                .children(more.map(|more| div().text_color(theme.muted).child(more))),
        )
}
