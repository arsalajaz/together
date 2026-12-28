//! The bar at the top: which room this is, who is here, and the way out.

use crate::assets::{Icon, icon};
use crate::room::{Panel, RoomView, Sheet};
use crate::theme::{ON_ACCENT, theme};
use crate::ui::button::{Look, button, custom, hint, round};
use crate::ui::parts::{avatar, card, glass};
use crate::ui::places;
use crate::words;
use gpui::{
    AnyElement, Context, Div, FontWeight, Role, SharedString, Stateful, Window, div, prelude::*,
    px, rgb,
};
use vibe_protocol::room::ViewingMode;

/// More faces than this only take room.
const FACES: usize = 3;
const LOCKED: &str = "Locked: nobody new can join";

impl RoomView {
    pub(super) fn header(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let wide = self.stage_width(window) > 680.0;
        let leave = round(
            "leave-room",
            "Leave the room",
            Icon::LogOut,
            Look::Plain,
            cx,
            cx.listener(|this, _, window, cx| {
                this.ask_to_leave(false, window, cx);
            }),
        );
        let more = round(
            "room-menu",
            "More",
            Icon::Ellipsis,
            if self.sheet == Some(Sheet::Menu) {
                Look::Secondary
            } else {
                Look::Plain
            },
            cx,
            cx.listener(|this, _, window, cx| this.open_sheet(Sheet::Menu, window, cx)),
        )
        .aria_expanded(self.sheet == Some(Sheet::Menu));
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
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(div().min_w_0().truncate().child(self.title()))
                    .when(self.room.settings.locked, |this| {
                        this.child(
                            div()
                                .id("room-locked")
                                .children(places::mark("room-locked"))
                                .relative()
                                .flex_none()
                                .role(Role::Image)
                                .aria_label(LOCKED)
                                .tooltip(hint(LOCKED))
                                .child(icon(Icon::Lock).size(px(14.0)).text_color(theme.muted)),
                        )
                    }),
            )
            .child(self.connection_indicator(wide, cx))
            .child(self.invite_button(wide, cx))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .child(self.people_button(wide, cx))
                    .child(self.chat_button(cx))
                    .child(leave)
                    .child(more),
            )
    }

    fn invite_button(&self, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let copied = self.invitation.is_copied();
        let label = if copied { "Link copied" } else { "Invite" };
        let picture = if copied { Icon::Check } else { Icon::UserPlus };
        let invite = cx.listener(|this, _, window, cx| this.invite(window, cx));
        let invite = if wide {
            button(
                "invite",
                label,
                Some(picture),
                Look::Secondary,
                false,
                cx,
                invite,
            )
        } else {
            round("invite", label, picture, Look::Secondary, cx, invite)
        };
        invite
            .aria_description("Copies the link and shows it")
            .into_any_element()
    }

    /// Faces when there is room for them.
    fn people_button(&self, wide: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme(cx);
        let people = &self.room.participants;
        let open = self.panel_shown() == Some(Panel::People);
        let faces = people
            .iter()
            .take(FACES)
            .enumerate()
            .map(|(index, person)| {
                avatar(&person.display_name, px(28.0), cx)
                    .border_2()
                    .border_color(theme.card)
                    .when(index > 0, |this| this.ml(px(-8.0)))
                    .when(!person.is_reachable(), |this| this.opacity(0.5))
            });
        custom(
            "toggle-people",
            format!("People in this room: {}", people.len()),
            if open { Look::Secondary } else { Look::Plain },
            cx,
            cx.listener(|this, _, window, cx| this.toggle_panel(Panel::People, window, cx)),
        )
        .track_focus(&self.people_button)
        .aria_expanded(open)
        .h(px(44.0))
        .px_2()
        .gap(px(6.0))
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .map(|this| {
            if wide {
                this.children(faces)
            } else {
                this.child(icon(Icon::Users).text_color(theme.foreground))
            }
        })
        .when(!wide || people.len() > FACES, |this| {
            this.child(people.len().to_string())
        })
    }

    fn chat_button(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let unread = self.unread;
        let open = self.panel_shown() == Some(Panel::Chat);
        div()
            .relative()
            .child(
                round(
                    "toggle-chat",
                    match (open, unread) {
                        (true, _) => "Hide chat".to_owned(),
                        (false, 0) => "Chat".to_owned(),
                        (false, 1) => "Chat, 1 new message".to_owned(),
                        (false, n) => format!("Chat, {n} new messages"),
                    },
                    Icon::MessageCircle,
                    if open { Look::Secondary } else { Look::Plain },
                    cx,
                    cx.listener(|this, _, window, cx| this.toggle_panel(Panel::Chat, window, cx)),
                )
                .children(places::mark_text("unread", unread.to_string()))
                .track_focus(&self.chat_button)
                .aria_expanded(open),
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
            })
    }

    /// What is under "More". Behaves like a sheet: one at a time, and Escape closes it.
    pub(super) fn menu(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let right = f32::from(window.viewport_size().width) - self.stage_width(window);
        let mut items = Vec::new();
        let (id, label, picture, mode) = match self.room.mode {
            ViewingMode::Screen => (
                "menu-netflix",
                "Watch Netflix instead",
                Icon::Film,
                ViewingMode::Netflix,
            ),
            _ => (
                "menu-screen",
                "Share a screen instead",
                Icon::MonitorUp,
                ViewingMode::Screen,
            ),
        };
        let why = (!self.can_control()).then(|| words::only_host_switches(&self.room));
        items.push(self.menu_item(
            id,
            label,
            picture,
            why.map(Into::into),
            cx,
            move |this, window, cx| {
                this.finish_sheet(window, cx);
                this.change_mode(mode, window, cx);
            },
        ));
        items.push(self.menu_item(
            "menu-settings",
            "Settings",
            Icon::Settings,
            None,
            cx,
            |this, window, cx| this.open_settings(window, cx),
        ));
        items.push(self.menu_item(
            "menu-shortcuts",
            "Keyboard shortcuts",
            Icon::Keyboard,
            None,
            cx,
            |this, window, cx| this.open_sheet(Sheet::Shortcuts, window, cx),
        ));
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_sheet(window, cx)),
            )
            .child(
                card(cx)
                    .id("menu")
                    .key_context("Menu")
                    .role(Role::Menu)
                    .aria_label("More")
                    .track_focus(&self.sheet_focus)
                    .tab_group()
                    .occlude()
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .absolute()
                    .top(px(74.0))
                    .right(px(right + 16.0))
                    .w(px(248.0))
                    .p(px(6.0))
                    .flex()
                    .flex_col()
                    .children(items),
            )
    }

    fn menu_item(
        &self,
        id: &'static str,
        label: &'static str,
        picture: Icon,
        disabled: Option<SharedString>,
        cx: &mut Context<Self>,
        choose: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let theme = theme(cx);
        div()
            .id(id)
            .children(places::mark(id))
            .role(Role::MenuItem)
            .aria_label(label)
            .relative()
            .h(px(40.0))
            .px_3()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(12.0))
            .border_2()
            .border_color(gpui::transparent_black())
            .child(icon(picture).text_color(theme.muted))
            .child(label)
            .map(|this| match disabled {
                Some(why) => this
                    .opacity(0.5)
                    .aria_description(why.clone())
                    .tooltip(hint(why)),
                None => this
                    .tab_index(0)
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.secondary))
                    .focus_visible(|style| style.border_color(theme.accent))
                    .on_click(cx.listener(move |this, _, window, cx| choose(this, window, cx))),
            })
    }
}
