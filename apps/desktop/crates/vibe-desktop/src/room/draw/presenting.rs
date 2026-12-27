//! What this person sees while they share.

use super::heading;
use crate::assets::Icon;
use crate::layout::Area;
use crate::room::people::Action;
use crate::room::share::{Live, Step};
use crate::room::{Panel, RoomView};
use crate::theme::theme;
use crate::ui::button::{Look, button, round};
use crate::ui::controls::switch;
use crate::ui::parts::{avatar, card};
use crate::ui::places;
use crate::words;
use gpui::{AnyElement, Context, Div, FontWeight, Role, div, prelude::*, px};
use vibe_capture::{SoundScope, SourceKind};
use vibe_media::Reception;

/// What stands below the preview, at its tallest.
const WORDS: f32 = 236.0;
const WIDTH: f32 = 680.0;

impl RoomView {
    pub(super) fn presenting(&self, live: &Live, area: Area, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let shared = &live.source.shared;
        let what = match (&shared.app, shared.kind) {
            (_, SourceKind::Display) => "your whole screen".to_owned(),
            (Some(app), SourceKind::Window) => app.clone(),
            (None, SourceKind::Window) => "a window".to_owned(),
        };
        let sound = match (shared.sound, live.view.sound, shared.kind) {
            (false, ..) => "Without sound.",
            (true, false, _) => "Its sound is paused.",
            (true, true, SourceKind::Window) => "With its sound. Nobody hears your other apps.",
            (true, true, SourceKind::Display) => {
                "With every sound this computer plays, except Vibe’s own."
            }
        };
        let viewers = self.viewers(live);
        let across = (area.width.min(WIDTH) - 64.0) * 9.0 / 16.0;
        let height = (area.height - WORDS).min(across).min(340.0);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .text_center()
                    .gap_2()
                    .max_w(px(WIDTH))
                    .px_6()
                    .children(self.preview(live, height, cx))
                    .child(
                        div()
                            .id("sharing-what")
                            .children(places::mark_text(
                                "sharing-what",
                                format!("You’re sharing {what}"),
                            ))
                            .role(Role::Status)
                            .text_size(px(24.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("You’re sharing {what}")),
                    )
                    .child(
                        div()
                            .id("shared-sound")
                            .children(places::mark_text("shared-sound", sound))
                            .text_size(px(14.0))
                            .text_color(theme.muted)
                            .child(sound),
                    )
                    .child(
                        div()
                            .id("viewers")
                            .children(places::mark_text("viewers", &viewers))
                            .role(Role::Status)
                            .text_size(px(14.0))
                            .child(viewers),
                    )
                    .child(self.presenter_actions(live, cx)),
            )
    }

    fn viewers(&self, live: &Live) -> String {
        let (viewers, watching) = (live.view.audience.len(), live.view.watching());
        let lost = live
            .view
            .audience
            .iter()
            .find(|one| one.reception == Reception::Failed)
            .map(|one| words::name_of(&self.room, &one.id));
        match (viewers, watching) {
            _ if self.others() == 0 => words::NOBODY_WATCHES_YET.to_owned(),
            (_, 0) if lost.is_none() => format!("Connecting to {}…", self.others_names()),
            (viewers, watching) if watching < viewers => match lost {
                Some(name) if viewers == 1 => format!("{name} can’t be reached. Trying again…"),
                _ => format!("{watching} of {viewers} people are watching."),
            },
            (1, _) => format!("{} is watching.", self.others_names()),
            (viewers, _) => format!("{viewers} people are watching."),
        }
    }

    /// A look at what the others see. `None` in a window that is too low for it.
    fn preview(&self, live: &Live, height: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = theme(cx);
        let toggle = cx.listener(|this, _, _, cx| this.toggle_preview(cx));
        if !live.source.preview.is_shown() {
            let show = button(
                "preview-toggle",
                "Show a preview",
                Some(Icon::Eye),
                Look::Secondary,
                false,
                cx,
                toggle,
            );
            return Some(show.mb_2().into_any_element());
        }
        if height < 80.0 {
            return None;
        }
        // The picture itself always has square corners.
        let picture = div()
            .id("own-preview")
            .children(places::mark("own-preview"))
            .role(Role::Image)
            .aria_label("What the others see")
            .relative()
            .w(px(height * 16.0 / 9.0))
            .h(px(height))
            .bg(gpui::black())
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(live.source.picture.clone()),
            )
            .child(
                div().absolute().top_2().right_2().child(
                    round(
                        "preview-toggle",
                        "Hide the preview",
                        Icon::EyeOff,
                        Look::Secondary,
                        cx,
                        toggle,
                    )
                    .shadow_md(),
                ),
            );
        let frame = card(cx)
            .p(px(6.0))
            .rounded(px(12.0))
            .mb_2()
            .border_color(theme.border)
            .child(picture);
        Some(frame.into_any_element())
    }

    fn presenter_actions(&self, live: &Live, cx: &mut Context<Self>) -> Div {
        let changing = self.sharing.step();
        let mut actions = div()
            .pt_2()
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
            ))
            .child(button(
                "change-source",
                match changing {
                    None => "Change",
                    Some(Step::Choosing) => "Choosing…",
                    Some(Step::Starting) => "Changing…",
                },
                Some(Icon::Refresh),
                Look::Secondary,
                live.stopping || changing.is_some(),
                cx,
                cx.listener(|this, _, window, cx| this.open_change(window, cx)),
            ))
            .child(button(
                "stream-settings",
                "Sound & quality",
                Some(Icon::Sliders),
                Look::Secondary,
                live.stopping,
                cx,
                cx.listener(|this, _, window, cx| this.open_stream(window, cx)),
            ));
        if live.source.shared.sound {
            actions = actions.child(button(
                "toggle-shared-sound",
                if live.view.sound {
                    "Pause its sound"
                } else {
                    "Play its sound"
                },
                Some(if live.view.sound {
                    Icon::VolumeOn
                } else {
                    Icon::VolumeOff
                }),
                Look::Secondary,
                live.stopping,
                cx,
                cx.listener(|this, _, window, cx| this.toggle_shared_sound(window, cx)),
            ));
        }
        actions.children(self.hand_over(live.stopping, cx))
    }

    /// The way to somebody else's share, which ends this one. `None` when nobody can be asked.
    pub(super) fn hand_over(&self, stopping: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mut askable = self
            .room
            .participants
            .iter()
            .filter(|person| self.actions_for(person).contains(&Action::AskToShare));
        match (askable.next(), askable.next()) {
            (Some(other), None) => {
                let to = other.id.clone();
                let button = button(
                    "hand-over",
                    format!("Let {} share", other.display_name),
                    None,
                    Look::Secondary,
                    stopping || self.is_acting(),
                    cx,
                    cx.listener(move |this, _, _, cx| this.act(Action::AskToShare, &to, cx)),
                );
                Some(button.into_any_element())
            }
            (Some(_), Some(_)) => {
                let button = button(
                    "choose-next",
                    "Let somebody else share",
                    Some(Icon::Users),
                    Look::Secondary,
                    stopping,
                    cx,
                    cx.listener(|this, _, window, cx| {
                        if this.panel != Some(Panel::People) {
                            this.toggle_panel(Panel::People, window, cx);
                        }
                    }),
                );
                Some(button.into_any_element())
            }
            _ => None,
        }
    }

    /// Everything about a share that runs.
    pub(super) fn stream_sheet(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let sheet = div().flex().flex_col().gap_5().child(heading(
            "Sound & quality",
            "Changes reach everyone watching right away.",
            &theme,
        ));
        let Some(live) = self.sharing.live() else {
            return sheet;
        };
        let viewers = u32::try_from(live.view.audience.len()).unwrap_or(1);
        sheet
            .child(self.shared_sound_switch(live, cx))
            .child(self.quality_picker(viewers, cx))
            .child(self.audience(live, cx))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .child(self.close_button("Done", cx)),
            )
    }

    fn shared_sound_switch(&self, live: &Live, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let kind = live.source.shared.kind;
        let scope = self.sound_of(kind);
        let details = match (live.source.shared.sound, live.view.sound) {
            (true, false) => "Paused. Nobody hears it now.",
            // Said before it is switched on, because it may be more than one expects.
            _ => words::sound(kind, scope),
        };
        switch(
            "stream-sound",
            "Share the sound too",
            Some(details.into()),
            live.view.sound,
            scope == SoundScope::Unavailable || self.sharing.step().is_some(),
            cx,
            cx.listener(|this, _, window, cx| this.toggle_shared_sound(window, cx)),
        )
        .mx(px(-10.0))
    }

    /// Who gets the share, whether it arrives, and what of it.
    fn audience(&self, live: &Live, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let people = live.view.audience.iter().enumerate().map(|(index, one)| {
            let name = words::name_of(&self.room, &one.id).to_owned();
            let state = words::reception(one.reception);
            let stats = live.readings_of(&one.id);
            let stats = stats.filter(|_| one.reception == Reception::Watching);
            let measured = stats.and_then(|stats| words::measured(stats.video.as_ref()?));
            let spoken = format!("{name}: {state} {}", measured.as_deref().unwrap_or(""));
            div()
                .id(("viewer", index))
                .children(places::mark_text(format!("viewer-{index}"), &spoken))
                .role(Role::ListItem)
                .aria_label(spoken)
                .relative()
                .flex()
                .items_center()
                .gap_3()
                .child(avatar(&name, px(28.0), cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
                        .children(measured.map(|measured| {
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.muted)
                                .child(measured)
                        })),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(match one.reception {
                            Reception::Watching => theme.success,
                            Reception::Failed => theme.destructive,
                            _ => theme.muted,
                        })
                        .child(state),
                )
        });
        let people: Vec<_> = people.collect();
        let nobody = people.is_empty();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child("Who’s watching"),
            )
            .when(nobody, |this| {
                this.child(
                    div()
                        .text_size(px(13.0))
                        .text_color(theme.muted)
                        .child("Nobody else is here yet. Send your friends the invitation."),
                )
            })
            .child(
                div()
                    .id("audience")
                    .role(Role::List)
                    .aria_label("Who’s watching")
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(people),
            )
    }
}
