//! The settings sheet.

use super::heading;
use crate::preferences::{Appearance, choose, preferences};
use crate::room::RoomView;
use crate::room::settings::{Tab, sizes};
use crate::theme::theme;
use crate::ui::button::{Look, button};
use crate::ui::controls::{RADIOS, Segment, TABS, row_text, segments, switch};
use crate::ui::parts::{field, problem};
use crate::updates::updates;
use gpui::{App, Context, Div, FontWeight, Role, Stateful, div, prelude::*, px};

/// Light, dark, or like everything else on this computer.
pub fn appearance_choice(cx: &App) -> Stateful<Div> {
    segments(
        "appearance",
        "Appearance",
        RADIOS,
        [
            Segment::new(Appearance::System, "Match my device"),
            Segment::new(Appearance::Light, "Light"),
            Segment::new(Appearance::Dark, "Dark"),
        ],
        preferences(cx).appearance,
        cx,
        |appearance, _, cx| choose(cx, |now| now.appearance = appearance),
    )
}

impl RoomView {
    pub(super) fn settings_sheet(&self, cx: &mut Context<Self>) -> Div {
        let tab = self.settings_tab();
        let mut tabs = vec![Segment::new(Tab::You, "You")];
        if self.is_host() {
            tabs.push(Segment::new(Tab::Room, "Room"));
        }
        tabs.push(Segment::new(Tab::Advanced, "Advanced"));
        let view = cx.entity().downgrade();
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(heading(
                "Settings",
                "Make the room work the way you like.",
                &theme(cx),
            ))
            .child(segments(
                "settings-tab",
                "Settings",
                TABS,
                tabs,
                tab,
                cx,
                move |tab, _, cx| {
                    let _ = view.update(cx, |this, cx| this.show_tab(tab, cx));
                },
            ))
            .child(match tab {
                Tab::You => self.own_settings(cx),
                Tab::Room => self.room_settings(cx),
                Tab::Advanced => self.advanced_settings(cx),
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .child(self.close_button("Done", cx)),
            )
    }

    fn own_settings(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme(cx);
        let label = |text: &'static str| {
            div()
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .child(text)
        };
        div()
            .id("own-settings")
            .role(Role::TabPanel)
            .aria_label("You")
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(label("Your name"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                field("settings-name", &self.settings.name, cx)
                                    .relative()
                                    .flex_1()
                                    .min_w_0(),
                            )
                            .child(button(
                                "save-name",
                                "Save",
                                None,
                                Look::Secondary,
                                !self.may_rename(cx),
                                cx,
                                cx.listener(|this, _, _, cx| this.rename(cx)),
                            )),
                    )
                    .child(match &self.settings.problem {
                        Some(text) => {
                            problem("settings-name-problem", text.clone(), cx).into_any_element()
                        }
                        None => div()
                            .text_size(px(12.0))
                            .text_color(theme.muted)
                            .child("This is how everyone in the room sees you.")
                            .into_any_element(),
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(label("Appearance"))
                    .child(appearance_choice(cx)),
            )
    }

    fn advanced_settings(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let viewers = u32::try_from(self.others()).unwrap_or(1);
        div()
            .id("advanced-settings")
            .role(Role::TabPanel)
            .aria_label("Advanced")
            .flex()
            .flex_col()
            .gap_2()
            .child(row_text(
                "Video quality",
                Some("For your shared screen. Vibe lowers it by itself when it has to.".into()),
                cx,
            ))
            .child(self.quality_picker(viewers.max(1), cx))
            .child(
                switch(
                    "setting-connection-details",
                    "Show connection details",
                    Some(
                        "Technical numbers in the people panel, handy when something isn’t \
                         working."
                            .into(),
                    ),
                    preferences(cx).connection_details,
                    false,
                    cx,
                    |_, _, cx| {
                        choose(cx, |now| now.connection_details = !now.connection_details);
                    },
                )
                .mx(px(-10.0)),
            )
            .children(updates(cx).is_some().then(|| {
                switch(
                    "setting-updates",
                    "Keep Vibe up to date",
                    Some(
                        "Gets new versions while you’re not in a room, and installs them when \
                         you quit."
                            .into(),
                    ),
                    preferences(cx).update_by_itself,
                    false,
                    cx,
                    |_, _, cx| {
                        choose(cx, |now| now.update_by_itself = !now.update_by_itself);
                    },
                )
                .mx(px(-10.0))
            }))
    }

    fn room_settings(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme(cx);
        let settings = &self.room.settings;
        let busy = self.is_changing_room();
        let (offered, smallest) = sizes(&self.room);
        let view = cx.entity().downgrade();
        let sizes = segments(
            "room-size",
            "Room size",
            RADIOS,
            offered.map(|size| Segment {
                disabled: busy || size < smallest,
                ..Segment::new(size, size.to_string())
            }),
            settings.max_participants,
            cx,
            move |size, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.change_room(|settings| settings.max_participants = size, cx);
                });
            },
        )
        .flex_wrap();
        div()
            .id("room-settings")
            .role(Role::TabPanel)
            .aria_label("Room")
            .flex()
            .flex_col()
            .gap_2()
            .child(switch(
                "setting-lock",
                "Lock the room",
                Some("Nobody new can join. Anyone already here can still come back.".into()),
                settings.locked,
                busy,
                cx,
                cx.listener(|this, _, _, cx| this.toggle_lock(cx)),
            ))
            .child(
                div()
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(row_text(
                        "Room size",
                        Some("The most people who can be in the room at once.".into()),
                        cx,
                    ))
                    .child(sizes),
            )
            .child(switch(
                "setting-host-only",
                "Only I control what’s playing",
                Some(
                    "Others can still watch and talk, but only you can play, pause or switch."
                        .into(),
                ),
                settings.host_only_controls,
                busy,
                cx,
                cx.listener(|this, _, _, cx| {
                    this.change_room(|s| s.host_only_controls = !s.host_only_controls, cx);
                }),
            ))
            .child(
                div()
                    .mt_1()
                    .p_2()
                    .rounded(px(16.0))
                    .bg(theme.secondary)
                    .child(
                        div()
                            .px_2()
                            .pt_1()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted)
                            .child("When watching Netflix"),
                    )
                    .child(switch(
                        "setting-buffering",
                        "Wait for everyone",
                        Some("Pause the room while someone’s video is still loading.".into()),
                        settings.sync_buffering,
                        busy,
                        cx,
                        cx.listener(|this, _, _, cx| {
                            this.change_room(|s| s.sync_buffering = !s.sync_buffering, cx);
                        }),
                    ))
                    .child(switch(
                        "setting-auto-sync",
                        "Keep everyone in step",
                        Some("Quietly nudge anyone who drifts ahead or behind.".into()),
                        settings.auto_sync,
                        busy,
                        cx,
                        cx.listener(|this, _, _, cx| {
                            this.change_room(|s| s.auto_sync = !s.auto_sync, cx);
                        }),
                    )),
            )
    }
}
