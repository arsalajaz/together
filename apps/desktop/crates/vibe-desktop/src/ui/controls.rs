//! Switches and choices between a few things.

use crate::assets::{Icon, icon};
use crate::theme::theme;
use crate::ui::places;
use gpui::{
    App, ClickEvent, Div, FontWeight, Role, SharedString, Stateful, Toggled, Window, div,
    prelude::*, px,
};

/// Something that is on or off, with its explanation. The whole row can be clicked.
pub fn switch(
    id: impl Into<SharedString>,
    label: &'static str,
    details: Option<SharedString>,
    on: bool,
    disabled: bool,
    cx: &App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let theme = theme(cx);
    let id = id.into();
    let track = div()
        .flex_none()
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
        .child(div().size(px(20.0)).rounded_full().bg(gpui::white()));
    div()
        .id(id.clone())
        .children(places::mark(id.clone()))
        .children(
            details
                .as_ref()
                .and_then(|details| places::mark_text(format!("{id}-details"), details)),
        )
        .role(Role::Switch)
        .aria_label(label)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .when_some(details.clone(), |this, details| {
            this.aria_description(details)
        })
        .relative()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .p_2()
        .rounded(px(12.0))
        .border_2()
        .border_color(gpui::transparent_black())
        .text_size(px(14.0))
        .child(row_text(label, details, cx))
        .child(track)
        .map(|this| {
            if disabled {
                this.opacity(0.5)
            } else {
                this.tab_index(0)
                    .cursor_pointer()
                    .focus_visible(|style| style.border_color(theme.accent))
                    .on_click(on_click)
            }
        })
}

/// What a control is for, next to it.
pub fn row_text(label: &'static str, details: Option<SharedString>, cx: &App) -> Div {
    let muted = theme(cx).muted;
    div()
        .flex_1()
        .min_w_0()
        .child(div().font_weight(FontWeight::MEDIUM).child(label))
        .children(details.map(|details| {
            div()
                .text_size(px(12.0))
                .line_height(px(17.0))
                .text_color(muted)
                .child(details)
        }))
}

/// One of a list of things, of which one is taken. The list is a `Role::RadioGroup`.
pub fn option_row(
    id: impl Into<SharedString>,
    label: SharedString,
    details: Option<SharedString>,
    on: bool,
    cx: &App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let theme = theme(cx);
    let id = id.into();
    div()
        .id(id.clone())
        .children(places::mark_text(id, &label))
        .role(Role::RadioButton)
        .aria_label(label.clone())
        .aria_selected(on)
        .when_some(details.clone(), |this, details| {
            this.aria_description(details)
        })
        .relative()
        .tab_index(0)
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .py(px(6.0))
        .rounded(px(12.0))
        .border_2()
        .border_color(gpui::transparent_black())
        .cursor_pointer()
        .hover(move |style| style.bg(theme.secondary))
        .focus_visible(move |style| style.border_color(theme.accent))
        .child(
            icon(Icon::Check)
                .size(px(16.0))
                .text_color(theme.accent)
                .when(!on, |this| this.opacity(0.0)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(label))
                .children(details.map(|details| {
                    div()
                        .truncate()
                        .text_size(px(12.0))
                        .text_color(theme.muted)
                        .child(details)
                })),
        )
        .on_click(on_click)
}

/// One of several.
pub struct Segment<T> {
    pub value: T,
    pub label: SharedString,
    pub disabled: bool,
}

impl<T> Segment<T> {
    pub fn new(value: T, label: impl Into<SharedString>) -> Self {
        Self {
            value,
            label: label.into(),
            disabled: false,
        }
    }
}

/// A row of choices, of which one is taken. `id` with a number finds them in tests.
pub fn segments<T: Copy + PartialEq + 'static>(
    id: &'static str,
    label: &'static str,
    roles: (Role, Role),
    options: impl IntoIterator<Item = Segment<T>>,
    chosen: T,
    cx: &App,
    on_choose: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> Stateful<Div> {
    let theme = theme(cx);
    let options = options.into_iter().enumerate().map(|(index, option)| {
        let on = option.value == chosen;
        let on_choose = on_choose.clone();
        div()
            .id((id, index))
            .children(places::mark(format!("{id}-{index}")))
            .role(roles.1)
            .aria_label(option.label.clone())
            .aria_selected(on)
            .relative()
            .flex_1()
            .h(px(32.0))
            .px_2()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_2()
            .border_color(gpui::transparent_black())
            .text_size(px(13.0))
            .whitespace_nowrap()
            .when(on, |this| this.bg(theme.card).shadow_sm())
            .child(option.label)
            .map(|this| {
                if option.disabled {
                    this.opacity(0.4)
                } else {
                    this.tab_index(0)
                        .cursor_pointer()
                        .focus_visible(|style| style.border_color(theme.accent))
                        .on_click(move |_, window, cx| on_choose(option.value, window, cx))
                }
            })
    });
    div()
        .id(id)
        .role(roles.0)
        .aria_label(label)
        .flex()
        .p(px(3.0))
        .rounded_full()
        .bg(theme.secondary)
        .children(options.collect::<Vec<_>>())
}

/// Like [`segments`], for more values than fit into one row.
pub fn choices<T: Copy + PartialEq + 'static>(
    (id, label): (&'static str, &'static str),
    columns: u16,
    options: impl IntoIterator<Item = Segment<T>>,
    chosen: T,
    cx: &App,
    on_choose: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> Stateful<Div> {
    segments(id, label, RADIOS, options, chosen, cx, on_choose)
        .grid()
        .grid_cols(columns)
        .rounded(px(19.0))
}

/// For [`segments`] that choose a value.
pub const RADIOS: (Role, Role) = (Role::RadioGroup, Role::RadioButton);
/// For [`segments`] that choose what is shown below.
pub const TABS: (Role, Role) = (Role::TabList, Role::Tab);
