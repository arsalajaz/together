//! The button that takes a photo of somebody, the photos that were taken, and one of them large.

use super::heading;
use crate::assets::{Icon, icon};
use crate::photos::Version;
use crate::preferences::preferences;
use crate::room::RoomView;
use crate::room::photos::{Shot, State};
use crate::theme::theme;
use crate::ui::button::{Look, button, custom};
use crate::ui::controls::{Segment, TABS, segments, switch};
use crate::ui::parts::{glass, problem, spinner};
use crate::ui::places;
use gpui::{
    Animation, AnimationExt, AnyElement, App, Context, Div, ObjectFit, Pixels, Role, Size,
    Stateful, Window, div, ease_out_quint, img, linear_color_stop, linear_gradient, prelude::*, px,
};
use std::time::Duration;
use vibe_protocol::ParticipantId;

const TRAY: f32 = 192.0;
const EDGE: f32 = 12.0;
/// What the heading, the buttons and the gaps of a photo's sheet need.
const REST: f32 = 124.0;

impl RoomView {
    // --- On somebody's tile ---------------------------------------------------------------------------

    /// `None` when no photo can be taken of them now.
    pub(super) fn shutter(
        &self,
        id: &ParticipantId,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.can_photograph(id) {
            return None;
        }
        let others = self.members();
        let mut others = others.iter().filter(|member| **member != self.me);
        let index = others.position(|member| member == id)?;
        let name = crate::words::name_of(&self.room, id);
        let (label, of) = (format!("Take a photo of {name}"), id.clone());
        let button_id = format!("take-photo-{index}");
        if self.photos.is_taking(id) {
            let waiting = glass(cx)
                .id(button_id)
                .role(Role::Button)
                .aria_label(label)
                .size(px(32.0))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .child(spinner(px(15.0), cx));
            return Some(waiting);
        }
        let shutter = self.tile_button(
            button_id,
            label,
            Icon::Camera,
            false,
            cx,
            move |this, _, cx| this.take_photo(&of, cx),
        );
        Some(shutter)
    }

    /// White for a moment over somebody of whom a photo is taken.
    pub(super) fn flash_over(
        &self,
        id: &ParticipantId,
        radius: Pixels,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let number = self.photos.flash_of(id)?;
        if cx.reduce_motion() {
            return None;
        }
        let white = div()
            .absolute()
            .inset_0()
            .rounded(radius)
            .bg(gpui::white())
            .children(places::mark("flash"));
        let fading = Animation::new(Duration::from_millis(500)).with_easing(ease_out_quint());
        let flash = white.with_animation(("flash", number as usize), fading, |white, step| {
            white.opacity(1.0 - step)
        });
        Some(flash.into_any_element())
    }

    // --- The tray ---------------------------------------------------------------------------------------

    /// What was taken, the newest first. It stays until it is saved or thrown away, also after
    /// the call.
    pub(super) fn photo_tray(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if self.photos.shots.is_empty() {
            return None;
        }
        let top = if self.header_shown() {
            super::stage::ABOVE
        } else {
            EDGE
        };
        let below = self.below(window);
        let shots = self.photos.shots.iter().enumerate();
        let shots: Vec<_> = shots
            .map(|(index, shot)| self.shot(index, shot, cx))
            .collect();
        let height = f32::from(window.viewport_size().height) - top - below;
        Some(
            div()
                .id("photo-tray")
                .children(places::mark("photo-tray"))
                .role(Role::Group)
                .aria_label("Photos you took")
                .absolute()
                .left(px(EDGE))
                .top(px(top))
                .w(px(TRAY))
                .max_h(px(height.max(120.0)))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_2()
                .children(shots),
        )
    }

    fn shot(&self, index: usize, shot: &Shot, cx: &mut Context<Self>) -> AnyElement {
        let id = shot.id;
        let note = |cx: &App| {
            glass(cx)
                .rounded(px(12.0))
                .flex()
                .flex_none()
                .gap_2()
                .text_size(px(12.0))
                .line_height(px(16.0))
                .occlude()
        };
        let discard = cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.discard_photo(id, cx);
        });
        let photo = match &shot.state {
            State::Taking => {
                let text = format!("Taking a photo of {}…", shot.name);
                return note(cx)
                    .id(("shot", id as usize))
                    .children(places::mark_text(format!("taking-photo-{index}"), &text))
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .items_center()
                    .px_3()
                    .py_2()
                    .child(spinner(px(14.0), cx))
                    .child(div().flex_1().min_w_0().child(text))
                    .into_any_element();
            }
            State::Failed(text) => {
                return note(cx)
                    .id(("shot", id as usize))
                    .children(places::mark_text(format!("no-photo-{index}"), text))
                    .role(Role::Alert)
                    .aria_label(text.clone())
                    .items_start()
                    .pl_3()
                    .pr_1()
                    .py_1()
                    .child(div().flex_1().min_w_0().py(px(5.0)).child(text.clone()))
                    .child(mini(
                        format!("discard-photo-{index}"),
                        "Dismiss",
                        Icon::X,
                        cx,
                        discard,
                    ))
                    .into_any_element();
            }
            State::Ready(photo) => photo,
        };
        let theme = theme(cx);
        let (width, height) = photo.size;
        let tall = ((TRAY - 4.0) * height as f32 / width as f32).clamp(48.0, 320.0);
        let caption = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .pl_2()
            .pr_1()
            .pt_4()
            .pb_1()
            .flex()
            .items_end()
            .gap_1()
            .rounded_b(px(10.0))
            .bg(linear_gradient(
                0.0,
                linear_color_stop(gpui::black().opacity(0.75), 0.0),
                linear_color_stop(gpui::black().opacity(0.0), 1.0),
            ))
            .text_size(px(12.0))
            .text_color(gpui::white())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pb(px(5.0))
                    .truncate()
                    .child(shot.name.clone()),
            )
            .child(mini(
                format!("save-photo-{index}"),
                if shot.saved {
                    "Saved. Save it again".to_owned()
                } else {
                    format!("Save the photo of {}", shot.name)
                },
                if shot.saved {
                    Icon::Check
                } else {
                    Icon::Download
                },
                cx,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.save_photo(id, cx);
                }),
            ))
            .child(mini(
                format!("discard-photo-{index}"),
                format!("Discard the photo of {}", shot.name),
                Icon::X,
                cx,
                discard,
            ));
        div()
            .id(("shot", id as usize))
            .children(places::mark_text(
                format!("photo-{index}"),
                format!("{width} × {height}, {}", photo.shown.name()),
            ))
            .role(Role::Button)
            .aria_label(format!("See the photo of {}", shot.name))
            .relative()
            .flex_none()
            .w_full()
            .h(px(tall))
            .rounded(px(12.0))
            .bg(gpui::black())
            .border_2()
            .border_color(gpui::white().opacity(0.15))
            .shadow_lg()
            .occlude()
            .tab_index(0)
            .cursor_pointer()
            .focus_visible(move |style| style.border_color(theme.accent))
            .on_click(cx.listener(move |this, _, window, cx| this.open_photo(id, window, cx)))
            .children(photo.print().map(|print| {
                img(print.small.clone())
                    .size_full()
                    .aspect_ratio((TRAY - 4.0) / tall)
                    .rounded(px(10.0))
                    .object_fit(ObjectFit::Cover)
            }))
            .child(caption)
            .into_any_element()
    }

    // --- One of them, large -------------------------------------------------------------------------------

    pub(super) fn photo_sheet(&self, id: u64, space: Size<Pixels>, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let shot = self.photos.shots.iter().find(|shot| shot.id == id);
        let Some((shot, photo)) = shot.and_then(|shot| Some((shot, shot.photo()?))) else {
            return div();
        };
        let (across, down) = photo.size;
        let shown = photo.shown;
        // Everything fits on the window without scrolling.
        let rest = REST + if shot.problem.is_some() { 36.0 } else { 0.0 };
        let tall = (f32::from(space.width) * down as f32 / across as f32)
            .min(f32::from(space.height) - rest)
            .max(120.0);
        // An image keeps its own proportions, even outside its frame, unless it is told others.
        let picture = self.photos.picture(shot).map(|picture| {
            img(picture)
                .size_full()
                .aspect_ratio(f32::from(space.width) / tall)
                .rounded(px(16.0))
                .object_fit(ObjectFit::Contain)
        });
        let view = cx.weak_entity();
        let tabs = (photo.prints.len() > 1).then(|| {
            segments(
                "photo-version",
                "Look",
                TABS,
                Version::ALL.map(|version| Segment::new(version, version.name())),
                shown,
                cx,
                move |version, _, cx| {
                    let _ = view.update(cx, |this, cx| this.show_version(id, version, cx));
                },
            )
        });
        let about = format!("{across} × {down}, {}", shown.note());
        let name = format!("Photo of {}", shot.name);
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(heading(name.clone(), about.clone(), &theme))
            .child(
                div()
                    .id("photo-picture")
                    .children(places::mark_text("photo-picture", &about))
                    .relative()
                    .flex_none()
                    .role(Role::Image)
                    .aria_label(name)
                    .w_full()
                    .h(px(tall))
                    .rounded(px(16.0))
                    .bg(gpui::black())
                    .children(picture),
            )
            .children(
                shot.problem
                    .clone()
                    .map(|text| problem("photo-problem", text, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .children(tabs.map(|tabs| div().w(px(320.0)).mr_auto().child(tabs)))
                    .child(button(
                        "discard-photo",
                        "Discard",
                        None,
                        Look::Plain,
                        false,
                        cx,
                        cx.listener(move |this, _, window, cx| {
                            this.close_sheet(window, cx);
                            this.discard_photo(id, cx);
                        }),
                    ))
                    .child(self.close_button("Close", cx))
                    .child(button(
                        "save-photo",
                        if shot.saved { "Saved" } else { "Save photo" },
                        Some(if shot.saved {
                            Icon::Check
                        } else {
                            Icon::Download
                        }),
                        Look::Primary,
                        false,
                        cx,
                        cx.listener(move |this, _, _, cx| this.save_photo(id, cx)),
                    )),
            )
    }

    // --- Photos of this person ------------------------------------------------------------------------------

    pub(super) fn photo_switch(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        switch(
            "allow-photos",
            "Let others take photos of you",
            Some("A still from your camera goes to them only. You’ll see who took it.".into()),
            preferences(cx).call_allow_photos,
            false,
            cx,
            cx.listener(|this, _, _, cx| this.toggle_photos_allowed(cx)),
        )
        .mx(px(-10.0))
    }

    /// Wherever this person looks: in the room, and in the small window of the call.
    pub(super) fn photo_notice(&self, cx: &App) -> Option<Stateful<Div>> {
        let text = format!("{} took a photo of you", self.photos.taken_by.as_ref()?);
        let theme = theme(cx);
        Some(
            glass(cx)
                .id("photo-notice")
                .children(places::mark_text("photo-notice", &text))
                .role(Role::Status)
                .aria_label(text.clone())
                .mx_4()
                .px_3()
                .py(px(6.0))
                .rounded_full()
                .flex()
                .items_center()
                .gap_2()
                .text_size(px(12.0))
                .child(
                    icon(Icon::Camera)
                        .size(px(14.0))
                        .text_color(theme.foreground),
                )
                .child(text),
        )
    }
}

/// A small round button on a photo.
fn mini(
    id: String,
    label: impl Into<gpui::SharedString>,
    picture: Icon,
    cx: &App,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let text = theme(cx).foreground;
    custom(id, label, Look::Plain, cx, on_click)
        .size(px(28.0))
        .child(
            glass(cx)
                .size_full()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .child(icon(picture).size(px(14.0)).text_color(text)),
        )
}
