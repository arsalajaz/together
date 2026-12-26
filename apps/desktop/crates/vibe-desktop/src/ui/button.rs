//! Buttons: reachable with the keyboard, named for screen readers, and drawn in one style.

use crate::assets::{Icon, icon};
use crate::theme::{ON_ACCENT, Theme, theme};
use crate::ui::places;
use gpui::{
    AnyView, App, ClickEvent, Context, Div, Hsla, Render, Role, SharedString, Stateful, Toggled,
    Window, div, prelude::*, px, rgb,
};
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The one thing to do here.
    Primary,
    Secondary,
    /// Ends something.
    Destructive,
    /// Floats on glass, without a background of its own.
    Plain,
}

thread_local! {
    /// What the round buttons are called now. A tooltip that is open while its button changes
    /// would otherwise go on offering what has just been done.
    static NAMES: RefCell<HashMap<&'static str, SharedString>> = RefCell::default();
}

struct Tooltip(&'static str);

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        div()
            .px_2()
            .py_1()
            .rounded(px(8.0))
            .bg(theme.card)
            .border_1()
            .border_color(theme.border)
            .shadow_md()
            .text_size(px(12.0))
            .text_color(theme.foreground)
            .children(NAMES.with_borrow(|names| names.get(self.0).cloned()))
    }
}

fn colours(look: Look, theme: &Theme) -> (Hsla, Hsla, Hsla) {
    let white = rgb(ON_ACCENT).into();
    match look {
        Look::Primary => (theme.accent.into(), theme.accent_hover.into(), white),
        Look::Secondary => (
            theme.secondary.into(),
            theme.secondary_hover.into(),
            theme.foreground.into(),
        ),
        Look::Destructive => (
            theme.destructive.into(),
            Theme::faded(theme.destructive, 0.85),
            white,
        ),
        Look::Plain => (
            gpui::transparent_black(),
            theme.glass_hover.into(),
            theme.foreground.into(),
        ),
    }
}

/// What all buttons share. `id` also finds the button in tests.
fn base(id: &'static str, look: Look, disabled: bool, cx: &App) -> Stateful<Div> {
    let theme = theme(cx);
    let (background, hover, text) = colours(look, &theme);
    div()
        .id(id)
        .children(places::mark(id))
        .role(Role::Button)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .bg(background)
        .text_color(text)
        // Always there, so that the focus ring moves nothing.
        .border_2()
        .border_color(gpui::transparent_black())
        .when(disabled, |this| this.opacity(0.5))
        .when(!disabled, |this| {
            this.tab_index(0)
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .focus_visible(move |style| style.border_color(theme.foreground))
        })
}

pub fn button(
    id: &'static str,
    label: impl Into<SharedString>,
    picture: Option<Icon>,
    look: Look,
    disabled: bool,
    cx: &App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label = label.into();
    let (_, _, text) = colours(look, &theme(cx));
    base(id, look, disabled, cx)
        .aria_label(label.clone())
        .h(px(40.0))
        .px_4()
        .gap_2()
        .rounded_full()
        .text_size(px(14.0))
        .font_weight(gpui::FontWeight::MEDIUM)
        .whitespace_nowrap()
        .children(picture.map(|picture| icon(picture).text_color(text)))
        .child(label)
        .when(!disabled, |this| this.on_click(on_click))
}

/// A round button with a picture only. Its name appears as a tooltip.
pub fn round(
    id: &'static str,
    label: impl Into<SharedString>,
    picture: Icon,
    look: Look,
    cx: &App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label = label.into();
    let (_, _, text) = colours(look, &theme(cx));
    NAMES.with_borrow_mut(|names| names.insert(id, label.clone()));
    base(id, look, false, cx)
        .aria_label(label)
        .size(px(44.0))
        .rounded_full()
        .tooltip(move |_, cx| AnyView::from(cx.new(|_| Tooltip(id))))
        .child(icon(picture).text_color(text))
        .on_click(on_click)
}

/// A round button for something that is on or off.
pub fn toggle(
    id: &'static str,
    label: impl Into<SharedString>,
    (when_on, when_off): (Icon, Icon),
    on: bool,
    cx: &App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (picture, look) = if on {
        (when_on, Look::Plain)
    } else {
        (when_off, Look::Secondary)
    };
    round(id, label, picture, look, cx, on_click).aria_toggled(if on {
        Toggled::True
    } else {
        Toggled::False
    })
}
