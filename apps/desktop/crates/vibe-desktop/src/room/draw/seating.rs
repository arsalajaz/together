//! The stage: what the room watches and the people in the call, each in their place, and the
//! menu that arranges them.

use super::faces::Slot;
use super::stage::{ABOVE, BELOW};
use super::{PANEL_WIDTH, centred};
use crate::assets::Icon;
use crate::layout::{
    Area, Arrangement, COLUMN, Corner, GAP, Item, Kind, MARGIN, Main, ROW, Room, SelfView, Strip,
    dragged, floating_size, full_grid, grid, nudged, strip_size,
};
use crate::preferences::{choose, preferences};
use crate::room::{RoomView, Sheet};
use crate::theme::theme;
use crate::ui::button::{Look, button, round};
use crate::ui::controls::{RADIOS, Segment, row_text, segments, switch};
use crate::ui::grip::{Moved, grip};
use crate::ui::parts::{caption, card};
use crate::ui::places;
use crate::words;
use gpui::{
    AnyElement, ClickEvent, Context, Div, KeyDownEvent, MouseButton, Role, Stateful, Window, div,
    prelude::*, px,
};
use vibe_protocol::ParticipantId;
use vibe_protocol::room::ViewingMode;

const TIP: &str = "Wear headphones, so that what you watch doesn’t echo through your microphone.";

pub(super) fn place(area: Area) -> Div {
    div()
        .absolute()
        .left(px(area.left))
        .top(px(area.top))
        .w(px(area.width))
        .h(px(area.height))
}

impl RoomView {
    fn stage_room(&self, window: &Window) -> Room {
        let floats = self.panel_shown().is_some() && !self.panel_beside(window);
        Room {
            width: self.stage_width(window),
            height: window.viewport_size().height.into(),
            above: if self.header_shown() { ABOVE } else { MARGIN },
            below: if self.dock_shown() || self.watching.is_some() {
                self.below(window)
            } else {
                BELOW
            },
            covered: if floats { PANEL_WIDTH + MARGIN } else { 0.0 },
        }
    }

    /// What fills the room. Also says whether that is nothing but moving pictures.
    pub(super) fn stage(&self, window: &Window, cx: &mut Context<Self>) -> (AnyElement, bool) {
        if self.call.is_in() {
            return self.seating(window, cx);
        }
        let room = self.stage_room(window);
        let film = self.is_film_main(&Main::One(Item::Content));
        let kind = if film { Kind::Film } else { Kind::Calm };
        let area = room.plan(kind, None).main;
        let content = match self.content(area, window, cx) {
            Some(content) => place(area).child(content).into_any_element(),
            None => self.nothing_on(window, cx).into_any_element(),
        };
        (content, film)
    }

    /// What the room watches, large.
    fn content(&self, area: Area, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        match self.room.mode {
            ViewingMode::Screen => {}
            ViewingMode::Netflix => return Some(self.netflix(area, cx).into_any_element()),
            ViewingMode::Unknown => return Some(self.other_mode(cx).into_any_element()),
        }
        if let Some(live) = self.sharing.live() {
            return Some(self.presenting(live, area, cx).into_any_element());
        }
        if self.shared_tab().is_some() {
            return Some(self.sharing_tab(cx).into_any_element());
        }
        let watching = self.watching.as_ref()?;
        if self.popouts.film.is_some() {
            return Some(self.film_elsewhere(cx).into_any_element());
        }
        Some(self.film(watching, area, window, cx).into_any_element())
    }

    fn is_film_main(&self, main: &Main) -> bool {
        *main == Main::One(Item::Content)
            && self.room.mode == ViewingMode::Screen
            && !self.sharing.is_live()
            && self.watching.is_some()
            && self.popouts.film.is_none()
    }

    fn seating(&self, window: &Window, cx: &mut Context<Self>) -> (AnyElement, bool) {
        let layout = self.layout(cx);
        let choices = preferences(cx).clone();
        let room = self.stage_room(window);
        let alone = self.members().len() <= 1;
        let people = match &layout.main {
            Main::One(item) => *item != Item::Content,
            Main::Grid(items) => !items.contains(&Item::Content),
            Main::Empty => false,
        };
        let film = self.is_film_main(&layout.main);
        let edge = people && choices.fill_cameras && self.is_full(window);
        let kind = match (film, edge) {
            (true, _) => Kind::Film,
            (_, true) => Kind::Everything,
            _ => Kind::Calm,
        };
        let side = room.strip(choices.strip);
        let content_main = layout.main == Main::One(Item::Content);
        // Alone with a film, the strip says that nobody else is there yet.
        let waiting_beside = alone && content_main;
        let has_strip = side != Strip::Hidden && (!layout.strip.is_empty() || waiting_beside);
        let size = self.strip_size(side, room.space(side), cx);
        let plan = room.plan(kind, has_strip.then_some((side, size)));

        let fill = choices.fill_cameras;
        let main = match &layout.main {
            Main::Empty => div()
                .size_full()
                .rounded(px(16.0))
                .bg(theme(cx).secondary)
                .into_any_element(),
            Main::One(Item::Content) => {
                let content = self.content(plan.main, window, cx);
                content.unwrap_or_else(|| div().into_any_element())
            }
            Main::One(Item::Person(id)) => {
                self.person_tile(id, Slot::Main { fill, edge }, plan.main.size(), cx)
            }
            Main::Grid(items) => self.grid(items, plan.main.size(), (fill && people, edge), cx),
        };
        let person = match &layout.main {
            Main::One(Item::Person(id)) => Some(id),
            _ => None,
        };
        let stage = div()
            .absolute()
            .inset_0()
            .bg(if edge || self.is_dark_stage() {
                theme(cx).stage
            } else {
                theme(cx).background
            })
            .child(place(plan.main).group("tile").child(main).children(
                person.filter(|_| self.controls_shown).map(|id| {
                    // Not below the header, when the picture is.
                    let top = (plan.floating.top - plan.main.top).max(0.0);
                    div()
                        .absolute()
                        .right_3()
                        .top(px(top + 12.0))
                        .flex()
                        .gap_1()
                        .children(self.shutter(id, cx))
                        .children(self.enhance_cameras_button(id, cx))
                        .child(self.pin_button(cx))
                }),
            ))
            .children(person.map(|id| {
                let aside = layout.floating.is_some()
                    && !self.seating.minimized
                    && choices.floating_corner == Corner::BottomLeft;
                // A label only: the mouse goes to what is below it.
                place(plan.floating)
                    .flex()
                    .items_end()
                    .p_3()
                    .when(aside, |this| this.justify_end())
                    .child(self.face_caption(id, cx).text_size(px(14.0)))
            }))
            .when(alone && !content_main, |this| {
                this.child(
                    place(plan.floating)
                        .flex()
                        .items_end()
                        .justify_center()
                        .p_3()
                        .child(self.waiting_note(false, cx)),
                )
            })
            .children(plan.strip.map(|area| {
                let note = waiting_beside.then(|| self.waiting_note(true, cx));
                self.strip(&layout.strip, area, side, note, cx)
            }))
            .children(plan.divider.map(|area| self.divider(area, side, size, cx)))
            .children(
                layout
                    .floating
                    .as_ref()
                    .map(|id| self.floating(id, plan.floating, choices.floating_corner, cx)),
            );
        (stage.into_any_element(), film || edge)
    }

    /// Equal tiles. `full`: they cover the whole place. `edge`: up to the edges of the screen.
    fn grid(
        &self,
        items: &[Item],
        size: (f32, f32),
        (full, edge): (bool, bool),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let gap = if edge { 2.0 } else { GAP };
        let tiles = if full {
            full_grid(items.len(), size, gap)
        } else {
            grid(items.len(), size, gap)
        };
        let rows: Vec<_> = items
            .chunks(tiles.columns)
            .map(|row| {
                let tiles: Vec<_> = row
                    .iter()
                    .map(|item| {
                        let size = (tiles.width, tiles.height);
                        self.small(item, Slot::Grid { edge }, size, cx)
                    })
                    .collect();
                div().flex().justify_center().gap(px(gap)).children(tiles)
            })
            .collect();
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(gap))
            .children(rows)
            .into_any_element()
    }

    fn small(
        &self,
        item: &Item,
        slot: Slot,
        size: (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match item {
            Item::Content => self.content_tile(slot, size, cx),
            Item::Person(id) => self.person_tile(id, slot, size, cx),
        }
    }

    /// For all cameras at once, next to the large one, where the difference is seen best.
    fn enhance_cameras_button(
        &self,
        id: &ParticipantId,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let mode = self.enhanced_camera(id, cx)?;
        let on = preferences(cx).enhance_cameras;
        let button = self.tile_button(
            "toggle-camera-enhancement",
            words::enhance_cameras(on, mode),
            Icon::Sparkles,
            on,
            cx,
            |this, _, cx| this.toggle_camera_enhancement(cx),
        );
        Some(button.aria_toggled(on.into()))
    }

    fn pin_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let pinned = self.is_pinned();
        let (label, picture) = if pinned {
            ("Stop keeping this large", Icon::PinOff)
        } else {
            ("Keep this large", Icon::Pin)
        };
        self.tile_button("toggle-pin", label, picture, pinned, cx, |this, _, cx| {
            this.toggle_pin(cx);
        })
    }

    fn waiting_note(&self, beside: bool, cx: &Context<Self>) -> Stateful<Div> {
        const TEXT: &str = "Waiting for others to join…";
        let theme = theme(cx);
        let note = div()
            .id("waiting")
            .children(places::mark("waiting"))
            .relative()
            .role(Role::Status)
            .aria_label(TEXT)
            .flex()
            .flex_col()
            .text_size(px(14.0));
        let tip = div().text_size(px(12.0)).line_height(px(16.0));
        if beside {
            let on_film = self.watching.is_some();
            let (text, muted) = if on_film {
                (gpui::white(), gpui::white().opacity(0.7))
            } else {
                (theme.foreground.into(), theme.muted.into())
            };
            return note
                .flex_none()
                .p_1()
                .text_color(text)
                .child(TEXT)
                .child(tip.text_color(muted).child(TIP));
        }
        note.child(
            caption(&theme)
                .flex_col()
                .gap_0()
                .px_4()
                .py_2()
                .rounded(px(16.0))
                .text_size(px(14.0))
                .max_w(px(420.0))
                .text_center()
                .child(TEXT)
                .child(tip.text_color(theme.muted).child(TIP)),
        )
    }

    // --- The strip -------------------------------------------------------------------------------

    fn strip_size(&self, side: Strip, space: f32, cx: &Context<Self>) -> f32 {
        let choices = preferences(cx);
        let chosen = if side.is_column() {
            choices.strip_width
        } else {
            choices.strip_height
        };
        strip_size(self.seating.draft.unwrap_or(chosen), side, space)
    }

    fn strip(
        &self,
        items: &[Item],
        area: Area,
        side: Strip,
        note: Option<Stateful<Div>>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let column = side.is_column();
        let size = if column {
            (area.width, (area.width * 9.0 / 16.0).round())
        } else {
            ((area.height * 16.0 / 9.0).round(), area.height)
        };
        let tiles: Vec<_> = items
            .iter()
            .map(|item| self.small(item, Slot::Strip, size, cx))
            .collect();
        // Margins on all sides centre the tiles while they fit, and let them scroll otherwise.
        let list = div()
            .m_auto()
            .flex()
            .flex_none()
            .gap(px(GAP))
            .when(column, |this| this.flex_col().w_full())
            .when(!column, |this| this.h_full().items_center())
            .children(tiles)
            .children(note.map(|note| {
                if column {
                    note.w_full()
                } else {
                    note.w(px(224.0))
                }
            }));
        place(area)
            .id("strip")
            .children(places::mark("strip"))
            .role(Role::Group)
            .aria_label("Small videos")
            .flex()
            .when(column, |this| this.flex_col().overflow_y_scroll())
            .when(!column, |this| this.overflow_x_scroll())
            .child(list)
    }

    /// Changes the size of the strip: with the mouse, with the arrows, and back to what it was
    /// at first with two clicks.
    fn divider(&self, area: Area, side: Strip, size: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme(cx);
        let column = side.is_column();
        let (least, most, first) = if column { COLUMN } else { ROW };
        let view = cx.entity().downgrade();
        let choices = preferences(cx);
        let before = if column {
            choices.strip_width
        } else {
            choices.strip_height
        };
        let follow = grip("strip-grip", move |moved: Moved, window, cx| {
            let _ = view.update(cx, |this, cx| {
                let space = this.stage_room(window).space(side);
                let start = strip_size(before, side, space);
                let size = strip_size(dragged(side, start, (moved.x, moved.y)), side, space);
                if moved.done {
                    this.resize_strip(side, size, cx);
                } else {
                    this.seating.draft = Some(size);
                    cx.notify();
                }
            });
        });
        let handle = div()
            .rounded_full()
            .bg(theme.muted)
            .opacity(0.0)
            .group_hover("divider", |style| style.opacity(0.7))
            .when(self.seating.draft.is_some(), |this| this.opacity(0.7))
            .when(column, |this| this.w(px(4.0)).h(px(40.0)))
            .when(!column, |this| this.w(px(40.0)).h(px(4.0)));
        place(area)
            .id("strip-divider")
            .children(places::mark_text("strip-divider", format!("{size}")))
            .group("divider")
            .role(Role::Splitter)
            .aria_label("Size of the small videos")
            .aria_numeric_value(size.into())
            .aria_min_numeric_value(least.into())
            .aria_max_numeric_value(most.into())
            .track_focus(&self.seating.divider)
            .rounded_full()
            .focus_visible(move |style| style.bg(theme.accent))
            .flex()
            .items_center()
            .justify_center()
            .map(|this| {
                if column {
                    this.cursor_ew_resize()
                } else {
                    this.cursor_ns_resize()
                }
            })
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let plain = !event.keystroke.modifiers.modified();
                if let Some(step) = nudged(side, &event.keystroke.key).filter(|_| plain) {
                    cx.stop_propagation();
                    let space = this.stage_room(window).space(side);
                    this.resize_strip(side, strip_size(size + step, side, space), cx);
                }
            }))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    this.resize_strip(side, first, cx);
                }
            }))
            .child(handle)
            .child(follow)
    }

    fn resize_strip(&mut self, side: Strip, size: f32, cx: &mut Context<Self>) {
        self.seating.draft = None;
        choose(cx, |now| {
            if side.is_column() {
                now.strip_width = size;
            } else {
                now.strip_height = size;
            }
        });
        cx.notify();
    }

    // --- The floating tile ----------------------------------------------------------------------------

    fn floating(
        &self,
        id: &ParticipantId,
        area: Area,
        corner: Corner,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme(cx);
        let own = *id == self.me;
        let name = crate::words::name_of(&self.room, id).to_owned();
        if self.seating.minimized {
            let label = if own {
                "Show your video".to_owned()
            } else {
                format!("Show {name}")
            };
            return place(area)
                .flex()
                .p_3()
                .map(|this| {
                    if corner.is_top() {
                        this.items_start()
                    } else {
                        this.items_end()
                    }
                })
                .when(!corner.is_left(), |this| this.justify_end())
                .child(
                    button(
                        "restore-floating",
                        label,
                        Some(Icon::Video),
                        Look::Secondary,
                        false,
                        cx,
                        cx.listener(|this, _, window, cx| {
                            this.seating.minimized = false;
                            window.focus(&this.seating.floating, cx);
                            cx.notify();
                        }),
                    )
                    .shadow_lg(),
                )
                .into_any_element();
        }
        let (width, height) = floating_size(area);
        let far = (
            (area.width - width - 2.0 * MARGIN).max(0.0),
            (area.height - height - 2.0 * MARGIN).max(0.0),
        );
        // From the top left, always inside of the area.
        let at = move |(x, y): (f32, f32)| {
            let home = (
                if corner.is_left() { 0.0 } else { far.0 },
                if corner.is_top() { 0.0 } else { far.1 },
            );
            (
                (home.0 + x).clamp(0.0, far.0),
                (home.1 + y).clamp(0.0, far.1),
            )
        };
        let (left, top) = at(self.seating.pulled.unwrap_or_default());
        let view = cx.entity().downgrade();
        let follow = grip("floating-grip", move |moved: Moved, _, cx| {
            let _ = view.update(cx, |this, cx| {
                if moved.done {
                    let (left, top) = at((moved.x, moved.y));
                    this.seating.pulled = None;
                    choose(cx, |now| {
                        now.floating_corner = Corner::nearest((left, top), far)
                    });
                } else {
                    this.seating.pulled = Some((moved.x, moved.y));
                }
                cx.notify();
            });
        });
        let swap = Item::Person(id.clone());
        let minimize = self.tile_button(
            "minimize-floating",
            if own {
                "Minimize your video"
            } else {
                "Minimize this video"
            },
            Icon::MinimizeSmall,
            false,
            cx,
            |this, _, cx| {
                this.seating.minimized = true;
                cx.notify();
            },
        );
        div()
            .id("floating")
            .children(places::mark_text(
                "floating",
                if own { "you" } else { &name },
            ))
            .absolute()
            .left(px(area.left + MARGIN + left))
            .top(px(area.top + MARGIN + top))
            .w(px(width))
            .h(px(height))
            .group("tile")
            .role(Role::Button)
            .aria_label(if own {
                "Your video. Click to swap, move it with the arrow keys".to_owned()
            } else {
                format!("{name}. Click to swap, move it with the arrow keys")
            })
            .track_focus(&self.seating.floating)
            .rounded(px(14.0))
            .shadow_lg()
            .border_2()
            .border_color(gpui::transparent_black())
            .focus_visible(move |style| style.border_color(theme.accent))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let key = event.keystroke.key.as_str();
                let next = corner.moved(key);
                if event.keystroke.modifiers.modified() {
                    return;
                }
                if next != corner {
                    cx.stop_propagation();
                    choose(cx, |now| now.floating_corner = next);
                    cx.notify();
                } else if key == "enter" || key == "space" {
                    cx.stop_propagation();
                    this.show_large(&swap, cx);
                }
            }))
            .child(self.person_tile(id, Slot::Floating, (width - 4.0, height - 4.0), cx))
            .child(follow)
            .child(minimize.absolute().top_1().right_1())
            .into_any_element()
    }

    // --- The menu -------------------------------------------------------------------------------------

    pub(super) fn layout_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.sheet == Some(Sheet::Layout);
        let look = if open { Look::Secondary } else { Look::Plain };
        round(
            "open-layout",
            "Layout",
            Icon::Layout,
            look,
            cx,
            cx.listener(|this, _, window, cx| this.open_sheet(Sheet::Layout, window, cx)),
        )
        .aria_expanded(open)
    }

    /// Nothing behind it goes dark: people want to see what they change.
    pub(super) fn layout_menu(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let choices = preferences(cx).clone();
        let height = f32::from(window.viewport_size().height) - self.below(window) - 16.0;
        let group = |label: &'static str, options: Stateful<Div>, cx: &Context<Self>| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(row_text(label, None, cx))
                .child(options)
        };
        let layout = segments(
            "layout",
            "Layout",
            RADIOS,
            [
                Segment::new(Arrangement::Auto, "Auto"),
                Segment::new(Arrangement::Spotlight, "Spotlight"),
                Segment::new(Arrangement::Grid, "Grid"),
            ],
            choices.call_layout,
            cx,
            |layout, _, cx| choose(cx, |now| now.call_layout = layout),
        );
        let strip = segments(
            "strip-side",
            "Small videos",
            RADIOS,
            [
                Segment::new(Strip::Right, "Right"),
                Segment::new(Strip::Left, "Left"),
                Segment::new(Strip::Top, "Top"),
                Segment::new(Strip::Bottom, "Bottom"),
                Segment::new(Strip::Hidden, "Hidden"),
            ],
            choices.strip,
            cx,
            |strip, _, cx| choose(cx, |now| now.strip = strip),
        );
        let own = segments(
            "self-view",
            "Your video",
            RADIOS,
            [
                Segment::new(SelfView::Floating, "Floating"),
                Segment::new(SelfView::Tile, "With the others"),
                Segment::new(SelfView::Hidden, "Hidden"),
            ],
            choices.self_view,
            cx,
            |view, _, cx| choose(cx, |now| now.self_view = view),
        );
        let about = match choices.call_layout {
            Arrangement::Auto => "Picks what fits.",
            Arrangement::Spotlight => "Whoever is talking is large.",
            Arrangement::Grid => "Everybody is the same size.",
        };
        centred()
            .items_end()
            .pb(px(self.below(window) - 4.0))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_sheet(window, cx)),
            )
            .child(
                card(cx)
                    .id("layout-menu")
                    .role(Role::Dialog)
                    .aria_label("Layout")
                    .track_focus(&self.sheet_focus)
                    .tab_group()
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .w(px(420.0))
                    .max_w_full()
                    .max_h(px(height))
                    .overflow_y_scroll()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(row_text("Layout", Some(about.into()), cx))
                            .child(layout),
                    )
                    .child(group("Small videos", strip, cx))
                    .child(group("Your video", own, cx))
                    .child(
                        switch(
                            "fill-cameras",
                            "Fill the space",
                            Some(
                                "Crops the edges of cameras. A shared screen is never cropped."
                                    .into(),
                            ),
                            choices.fill_cameras,
                            false,
                            cx,
                            |_, _, cx| choose(cx, |now| now.fill_cameras = !now.fill_cameras),
                        )
                        .mx(px(-10.0)),
                    )
                    .when(self.is_pinned(), |this| {
                        this.child(button(
                            "unpin",
                            "Unpin",
                            Some(Icon::PinOff),
                            Look::Secondary,
                            false,
                            cx,
                            cx.listener(|this, _, _, cx| this.toggle_pin(cx)),
                        ))
                    }),
            )
    }
}
