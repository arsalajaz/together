//! What the small windows show.

use super::faces::Slot;
use crate::assets::Icon;
use crate::layout::{GAP, Item, Main, full_grid};
use crate::native_window::show_buttons;
use crate::preferences::preferences;
use crate::room::RoomView;
use crate::room::popouts::Popout;
use crate::theme::theme;
use crate::ui::button::{Look, button, round};
use crate::ui::parts::glass;
use crate::ui::places;
use gpui::{AnyElement, Context, Div, MouseButton, Role, Stateful, Window, div, prelude::*, px};

/// Around the people, and between them and the controls.
const EDGE: f32 = 6.0;
const CONTROLS: f32 = 48.0;
/// The people who are not large.
const ROW: f32 = 56.0;

impl RoomView {
    // --- The film -------------------------------------------------------------------------------

    /// Nothing but the film. The controls appear with the mouse, or with the keyboard.
    pub(in crate::room) fn film_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.keep_out_of_captures(window);
        let (Some(watching), Some(popped)) = (&self.watching, &self.popouts.film) else {
            return div().into_any_element();
        };
        let showing = popped.picture.read(cx).is_showing();
        let level = watching.readings.as_ref();
        let level = level.and_then(|now| now.audio.as_ref());
        let level = level.map_or(0.0, |audio| audio.level);
        let bar = glass(cx)
            .p(px(4.0))
            .rounded_full()
            .flex()
            .gap_1()
            .child(self.film_sound_button(cx))
            .child(self.return_button(Popout::Film, cx))
            .occlude();
        let keyboard = window.last_input_was_keyboard();
        div()
            .id("film-window")
            .group("tile")
            .relative()
            .size_full()
            .bg(gpui::black())
            .on_hover(|over, window, _| show_buttons(window, *over))
            .child(
                div()
                    .id("small-film")
                    .children(places::mark_text("small-film", format!("{level:.3}")))
                    .role(Role::Video)
                    .aria_label(self.film_title())
                    .size_full()
                    // The picture is what it can be moved by.
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                    .child(popped.picture.clone()),
            )
            .children(self.film_state(watching.view.phase, showing, cx))
            .child(
                div()
                    .absolute()
                    .bottom_3()
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .when(!keyboard, |this| {
                        this.opacity(0.0)
                            .group_hover("tile", |style| style.opacity(1.0))
                    })
                    .child(bar),
            )
            .into_any_element()
    }

    /// A film goes on black, wherever it is.
    pub(super) fn is_dark_stage(&self) -> bool {
        self.watching.is_some() && self.popouts.film.is_none()
    }

    /// In the place of the film, while that is in its own window.
    pub(super) fn film_elsewhere(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let text = format!("{} is in a small window.", self.film_title());
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .child(
                crate::assets::icon(Icon::PictureInPicture)
                    .size(px(32.0))
                    .text_color(theme.muted),
            )
            .child(
                div()
                    .id("film-elsewhere")
                    .children(places::mark_text("film-elsewhere", &text))
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .text_size(px(16.0))
                    .child(text),
            )
            .child(button(
                "bring-film-back",
                "Show it here",
                None,
                Look::Secondary,
                false,
                cx,
                cx.listener(|this, _, _, cx| this.close_popout(Popout::Film, cx)),
            ))
    }

    /// Opens one of the small windows, or closes it.
    pub(super) fn popout_button(&self, which: Popout, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.popouts.has(which);
        let (id, label) = match which {
            Popout::Film => ("toggle-film-window", "Keep the film on top of other apps"),
            Popout::Call => ("toggle-call-window", "Keep the call on top of other apps"),
        };
        round(
            id,
            if open {
                "Close the small window"
            } else {
                label
            },
            Icon::PictureInPicture,
            if open { Look::Secondary } else { Look::Plain },
            cx,
            cx.listener(move |this, _, window, cx| this.toggle_popout(which, window, cx)),
        )
        .aria_expanded(open)
    }

    fn return_button(&self, which: Popout, cx: &mut Context<Self>) -> Stateful<Div> {
        round(
            "return-to-room",
            "Back to the room",
            Icon::Return,
            Look::Plain,
            cx,
            cx.listener(move |this, _, _, cx| this.return_from(which, cx)),
        )
    }

    // --- The call -------------------------------------------------------------------------------

    /// The people as they would be arranged with nothing to watch, and what a call needs.
    pub(in crate::room) fn call_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.keep_out_of_captures(window);
        self.call.demand.begin(window);
        let size = window.viewport_size();
        let area = (
            f32::from(size.width) - 2.0 * EDGE,
            f32::from(size.height) - 3.0 * EDGE - CONTROLS,
        );
        let people = self.people_only(area, cx);
        self.tell_demand();
        let controls = div()
            .h(px(CONTROLS))
            .flex()
            .items_center()
            .justify_center()
            .gap_1()
            .child(self.microphone_button(cx))
            .child(self.camera_button(cx))
            .child(self.return_button(Popout::Call, cx))
            .child(round(
                "leave-call",
                "Leave the call",
                Icon::PhoneOff,
                Look::Destructive,
                cx,
                cx.listener(|this, _, _, cx| this.leave_call(cx)),
            ));
        div()
            .id("call-window")
            .children(places::mark("call-window"))
            .role(Role::Group)
            .aria_label("The people in the call")
            .relative()
            .size_full()
            .p(px(EDGE))
            .flex()
            .flex_col()
            .gap(px(EDGE))
            .bg(theme(cx).background)
            .child(people)
            .child(controls)
            .children(self.photo_notice(cx).map(|notice| {
                let place = div().absolute().top_3().left_0().right_0();
                place.flex().justify_center().child(notice)
            }))
            .into_any_element()
    }

    fn people_only(&self, (width, height): (f32, f32), cx: &mut Context<Self>) -> Div {
        let layout = self.layout_of_people(cx);
        let corner = preferences(cx).floating_corner;
        let small = !layout.strip.is_empty();
        let tall = if small { height - ROW - EDGE } else { height };
        let person = |item: &Item, slot, size, cx: &mut Context<Self>| match item {
            Item::Person(id) => Some(self.person_tile(id, slot, size, cx)),
            Item::Content => None,
        };
        let main = match &layout.main {
            Main::Empty => None,
            Main::One(item) => person(item, Slot::Small { large: true }, (width, tall), cx),
            Main::Grid(items) => {
                let tiles = full_grid(items.len(), (width, tall), GAP / 2.0);
                let mut rows = Vec::new();
                for row in items.chunks(tiles.columns) {
                    let size = (tiles.width, tiles.height);
                    let slot = Slot::Small { large: false };
                    let row = row.iter().filter_map(|item| person(item, slot, size, cx));
                    let row: Vec<_> = row.collect();
                    rows.push(
                        div()
                            .flex()
                            .justify_center()
                            .gap(px(GAP / 2.0))
                            .children(row),
                    );
                }
                let grid = div().flex().flex_col().gap(px(GAP / 2.0)).children(rows);
                Some(grid.into_any_element())
            }
        };
        let floating = layout.floating.map(|id| {
            let wide = (width * 0.3).clamp(72.0, 176.0).floor();
            let size = (wide, (wide * 9.0 / 16.0).floor());
            div()
                .absolute()
                .map(|this| {
                    if corner.is_left() {
                        this.left(px(EDGE))
                    } else {
                        this.right(px(EDGE))
                    }
                })
                .map(|this| {
                    if corner.is_top() {
                        this.top(px(EDGE))
                    } else {
                        this.bottom(px(EDGE))
                    }
                })
                .rounded(px(10.0))
                .shadow_lg()
                .child(self.person_tile(&id, Slot::Small { large: false }, size, cx))
        });
        let mut strip = Vec::new();
        for item in &layout.strip {
            let size = ((ROW * 16.0 / 9.0).floor(), ROW);
            strip.extend(person(item, Slot::Small { large: false }, size, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(EDGE))
            .child(
                div()
                    .relative()
                    .w(px(width))
                    .h(px(tall))
                    .children(main)
                    .children(floating),
            )
            .when(small, |this| {
                this.child(
                    div()
                        .id("small-strip")
                        .h(px(ROW))
                        .flex()
                        .gap(px(EDGE))
                        .overflow_x_scroll()
                        .children(strip),
                )
            })
    }
}
