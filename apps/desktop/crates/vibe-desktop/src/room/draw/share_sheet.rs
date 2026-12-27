//! Choosing what to share, and how.

use super::heading;
use crate::assets::{Icon, icon};
use crate::room::RoomView;
use crate::room::share::Step;
use crate::theme::theme;
use crate::ui::button::{Look, button};
use crate::ui::controls::switch;
use crate::ui::places;
use crate::words;
use gpui::{
    App, ClickEvent, Context, Div, FontWeight, Role, Stateful, Window, div, prelude::*, px,
};
use vibe_capture::{SoundScope, SourceKind};

impl RoomView {
    pub(super) fn share_sheet(&self, cx: &mut Context<Self>) -> Div {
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
                                cx.listener(|this, _, _, cx| this.end_share(cx)),
                            ))
                        }),
                );
        }
        if self.sharing.hears_more {
            return self.hear_more_question(cx);
        }
        if self.sharing.tab {
            return self.tab_page(cx);
        }
        let live = self.sharing.is_live();
        sheet = sheet.child(if live {
            heading(
                "Share something else",
                "What you share now goes on until the new one is ready.",
                &theme,
            )
        } else {
            let who = if self.others() == 1 {
                self.others_names()
            } else {
                "Everyone in the room".into()
            };
            heading(
                "Share your screen",
                format!("{who} sees and hears only what you choose here."),
                &theme,
            )
        });
        #[cfg(target_os = "windows")]
        if !self.sharing.sources.is_empty() {
            return sheet.child(self.source_list(cx));
        }
        let step = self.sharing.step();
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
            let sound = if self.sharing.with_sound {
                words::sound(kind, self.sound_of(kind))
            } else {
                "Only the picture, without sound."
            };
            let choose = cx.listener(move |this, _, window, cx| {
                this.choose_source(kind, window, cx);
            });
            sheet = sheet.child(source(
                id,
                picture,
                (title, sound),
                step.is_some(),
                cx,
                choose,
            ));
        }
        sheet = sheet.child(source(
            "share-tab",
            Icon::Globe,
            (
                "A browser tab",
                "Only that tab and its sound, with the Vibe extension for Chrome.",
            ),
            step.is_some(),
            cx,
            cx.listener(|this, _, _, cx| this.offer_tab(true, cx)),
        ));
        let can_share_sound = [SourceKind::Window, SourceKind::Display]
            .into_iter()
            .any(|kind| self.sound_of(kind) != SoundScope::Unavailable);
        sheet
            .when(can_share_sound, |this| this.child(self.sound_choice(cx)))
            // A share that runs has this under "Sound & quality".
            .when(!live, |this| {
                let viewers = u32::try_from(self.others()).unwrap_or(1);
                this.child(self.quality_picker(viewers.max(1), cx))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(theme.muted)
                            .children(step.map(|step| match step {
                                Step::Choosing => "Choose in the window your system opened…",
                                Step::Starting => "Starting…",
                            })),
                    )
                    .child(self.close_button(if live { "Cancel" } else { "Not now" }, cx)),
            )
    }

    /// A window's sound is one app's. A display's is that of the whole computer, which nobody
    /// should give away without noticing.
    fn hear_more_question(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(heading(
                "Share every sound too?",
                "Until now nobody heard more than one app. With your whole screen, everyone hears \
                 everything this computer plays, notifications too. Not Vibe’s own sound, and not \
                 your microphone.",
                &theme(cx),
            ))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(button(
                        "sound-back",
                        "Back",
                        None,
                        Look::Plain,
                        false,
                        cx,
                        cx.listener(|this, _, _, cx| this.ask_no_more(cx)),
                    ))
                    .child(button(
                        "picture-only",
                        "Only the picture",
                        None,
                        Look::Secondary,
                        false,
                        cx,
                        cx.listener(|this, _, window, cx| this.let_hear_more(false, window, cx)),
                    ))
                    .child(button(
                        "every-sound",
                        "Share every sound",
                        None,
                        Look::Primary,
                        false,
                        cx,
                        cx.listener(|this, _, window, cx| this.let_hear_more(true, window, cx)),
                    )),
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
                                    this.chosen(crate::devices::Choice::Real(pick), window, cx);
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
        switch(
            "with-sound",
            "Share the sound too",
            None,
            self.sharing.with_sound,
            false,
            cx,
            cx.listener(|this, _, _, cx| this.toggle_sound_choice(cx)),
        )
    }
}

/// Something that can be shared: what it is, and what of it the others get.
fn source(
    id: &'static str,
    picture: Icon,
    (title, details): (&'static str, &'static str),
    busy: bool,
    cx: &App,
    choose: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let theme = theme(cx);
    div()
        .id(id)
        .children(places::mark(id))
        .role(Role::Button)
        .aria_label(title)
        .aria_description(details)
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
                .on_click(choose)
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
                        .child(details),
                ),
        )
}
