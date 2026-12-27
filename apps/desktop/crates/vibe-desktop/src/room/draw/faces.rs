//! One tile of the call: a person, or what the room watches.

use super::PANEL_WIDTH;
use crate::assets::{Icon, icon};
use crate::layout::Item;
use crate::preferences::preferences;
use crate::room::RoomView;
use crate::room::call::TILE_RADIUS;
use crate::room::gear::CameraState;
use crate::room::popouts;
use crate::theme::theme;
use crate::ui::button::{Look, custom};
use crate::ui::grip::is_click;
use crate::ui::parts::{avatar, caption, glass};
use crate::ui::places;
use crate::ui::video::VideoView;
use crate::words;
use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, MouseButton, Pixels, Role, SharedString, Window,
    div, prelude::*, px,
};
use vibe_media::{CallMember, CallPhase};
use vibe_protocol::ParticipantId;
use vibe_protocol::room::ViewingMode;
use vibe_render::{Fit, Purpose};

/// Where a tile is decides how it looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Slot {
    Main {
        /// Cropped, so that it covers its place.
        fill: bool,
        /// Up to the edges of the screen.
        edge: bool,
    },
    Grid {
        edge: bool,
    },
    Strip,
    Floating,
    /// In the window with nothing but the people.
    Small {
        large: bool,
    },
}

impl Slot {
    fn name(self) -> &'static str {
        match self {
            Self::Main { fill: true, .. } => "main",
            Self::Main { fill: false, .. } => "main, uncropped",
            Self::Grid { .. } => "grid",
            Self::Strip => "strip",
            Self::Floating => "floating",
            Self::Small { large: true } => "large in the small window",
            Self::Small { large: false } => "small in the small window",
        }
    }

    pub fn radius(self) -> Pixels {
        match self {
            Self::Main { edge: true, .. } | Self::Grid { edge: true } => px(0.0),
            Self::Main { .. } | Self::Grid { .. } => px(TILE_RADIUS),
            Self::Strip | Self::Floating => px(12.0),
            Self::Small { .. } => px(popouts::RADIUS),
        }
    }

    fn is_main(self) -> bool {
        matches!(self, Self::Main { .. } | Self::Small { large: true })
    }

    fn is_in_small_window(self) -> bool {
        matches!(self, Self::Small { .. })
    }
}

/// One person in the call, ready to draw.
struct Face {
    /// Finds the tile in tests.
    id: SharedString,
    name: SharedString,
    /// Whose initial stands for them: "You" has none.
    person: SharedString,
    video: Option<Entity<VideoView>>,
    muted: bool,
    speaking: bool,
    /// How loud they are played.
    level: f64,
    state: Option<&'static str>,
}

impl RoomView {
    /// `small`: in the call window, which has videos of its own.
    fn face(&self, id: &ParticipantId, small: bool) -> Face {
        let popped = self.popouts.call.as_ref().filter(|_| small);
        let person: SharedString = words::name_of(&self.room, id).to_owned().into();
        if *id == self.me {
            return Face {
                id: "my-face-0".into(),
                name: "You".into(),
                person,
                video: matches!(self.gear.camera, CameraState::InCall).then(|| match popped {
                    Some(popped) => popped.picture.me.clone(),
                    None => self.gear.preview.clone(),
                }),
                muted: !self.is_microphone_on(),
                speaking: false,
                level: 0.0,
                state: matches!(self.gear.camera, CameraState::Starting)
                    .then_some("Turning on your camera…"),
            };
        }
        let members = self.members();
        let index = members
            .iter()
            .filter(|member| **member != self.me)
            .position(|member| member == id);
        let member = self
            .call
            .view()
            .and_then(|view| view.members.iter().find(|member| member.id == *id));
        let faces = popped.map_or(&self.call.faces, |popped| &popped.picture.faces);
        Face {
            id: format!("face-{}", index.unwrap_or(0)).into(),
            name: person.clone(),
            person,
            video: faces
                .of(id)
                .filter(|_| member.is_some_and(|member| member.video && !member.paused))
                .cloned(),
            muted: member.is_some_and(|member| !member.audio),
            speaking: member.is_some_and(|member| member.speaking),
            level: self.voice_level(id),
            state: match member {
                Some(member) => call_state(member),
                None => Some("Connecting…"),
            },
        }
    }

    fn voice_level(&self, id: &ParticipantId) -> f64 {
        let now = self.call.readings_of(id);
        let audio = now.and_then(|now| now.received.audio.as_ref());
        audio.map_or(0.0, |audio| audio.level)
    }

    /// How wide the room is without a panel that stands beside it.
    pub(super) fn stage_width(&self, window: &Window) -> f32 {
        let beside = if self.panel_beside(window) {
            PANEL_WIDTH
        } else {
            0.0
        };
        f32::from(window.viewport_size().width) - beside
    }

    /// The name of somebody large, which must not be below anything that floats.
    pub(super) fn face_caption(&self, id: &ParticipantId, cx: &Context<Self>) -> Div {
        self.caption_of(&self.face(id, false), cx)
    }

    fn caption_of(&self, face: &Face, cx: &Context<Self>) -> Div {
        let theme = theme(cx);
        let enhanced = face.video.as_ref();
        let enhanced = enhanced.is_some_and(|video| video.read(cx).mode().is_enhanced());
        caption(&theme)
            .max_w_full()
            .when(enhanced, |this| {
                let id = format!("{}-enhanced", face.id);
                this.child(
                    div()
                        .relative()
                        .flex_none()
                        .children(places::mark(id))
                        .child(
                            icon(Icon::Sparkles)
                                .size(px(12.0))
                                .text_color(theme.foreground),
                        ),
                )
            })
            .when(face.muted, |this| {
                this.child(
                    icon(Icon::MicOff)
                        .size(px(12.0))
                        .text_color(theme.destructive),
                )
            })
            .child(div().min_w_0().truncate().child(match face.state {
                Some(state) => state.into(),
                None => face.name.clone(),
            }))
    }

    /// A person, in a tile of this size.
    pub(super) fn person_tile(
        &self,
        id: &ParticipantId,
        slot: Slot,
        (width, height): (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme(cx);
        let face = self.face(id, slot.is_in_small_window());
        let main = slot.is_main();
        if *id != self.me {
            self.call.demand.draw(id, main, (width, height));
        }
        let radius = slot.radius();
        if let Some(video) = &face.video {
            let whole = match slot {
                Slot::Main { fill, .. } => !fill,
                Slot::Small { large: true } => !preferences(cx).fill_cameras,
                _ => false,
            };
            let fit = if whole { Fit::Contain } else { Fit::Cover };
            // Not this person's own, and not in a small window.
            let purpose = match slot {
                _ if *id == self.me || !preferences(cx).enhance_cameras => None,
                Slot::Small { .. } => None,
                Slot::Main { .. } => Some(Purpose::Camera),
                Slot::Grid { .. } | Slot::Strip | Slot::Floating => Some(Purpose::SmallCamera),
            };
            video.update(cx, |video, cx| {
                video.set_look(fit, radius);
                video.enhance(purpose, cx);
            });
        }
        let video = face.video.as_ref().map(|video| video.read(cx));
        let showing = video.is_some_and(VideoView::is_showing);
        let pictures = video.map_or(0, VideoView::count).to_string();
        let enhanced = face.video.as_ref();
        let enhanced = enhanced.is_some_and(|video| video.read(cx).mode().is_enhanced());
        let description = format!(
            "{}{}{}{}",
            face.name,
            if face.muted { ", microphone off" } else { "" },
            if face.video.is_some() {
                ", camera on"
            } else {
                ", camera off"
            },
            if enhanced { ", enhanced" } else { "" },
        );
        // In the room, whoever is large has theirs above whatever floats there.
        // In the smallest ones there is no room for more than the picture.
        let tiny = slot.is_in_small_window() && height < 72.0;
        let caption = (!tiny && !matches!(slot, Slot::Main { .. })).then(|| {
            self.caption_of(&face, cx)
                .absolute()
                .left(px(6.0))
                .bottom(px(6.0))
                .max_w(px(width - 12.0))
        });
        let largest = if main { 128.0 } else { 88.0 };
        let content = div()
            .size_full()
            .rounded(radius)
            .bg(if showing && main {
                gpui::black()
            } else {
                theme.secondary.into()
            })
            .flex()
            .items_center()
            .justify_center()
            .when(!showing, |this| {
                this.child(avatar(&face.person, px((height * 0.42).min(largest)), cx))
            })
            // Drawn even before its first picture: drawing is what tells it its size.
            .children(
                face.video
                    .clone()
                    .map(|video| div().absolute().inset_0().child(video)),
            )
            // Two avatars on the same grey, one over the other.
            .when(
                matches!(slot, Slot::Floating | Slot::Small { large: false }) && !showing,
                |this| this.border_1().border_color(theme.border),
            )
            .when(face.speaking && !face.muted, |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(radius)
                        .border_3()
                        .border_color(theme.success),
                )
            })
            .children(caption)
            .children(self.flash_over(id, radius, cx));
        // Somebody large has theirs next to what else can be done there.
        let shutter = match slot {
            Slot::Grid { .. } => self.shutter(id, cx),
            _ => None,
        };
        let item = Item::Person(id.clone());
        let tile = self.tile(face.id.clone(), description.into(), item, slot, cx);
        tile.w(px(width))
            .h(px(height))
            .children(places::mark_text(
                face.id.clone(),
                format!("{:.3}", face.level),
            ))
            .children(places::mark_text(format!("{}-pictures", face.id), pictures))
            .child(content)
            .children(shutter.map(|shutter| shutter.absolute().top_2().right_2()))
            .into_any_element()
    }

    /// What is the same for people and for what is watched. A small one becomes large with a
    /// click, a large one the whole screen with two.
    fn tile(
        &self,
        id: SharedString,
        description: SharedString,
        item: Item,
        slot: Slot,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let theme = theme(cx);
        let radius = slot.radius();
        let tile = div()
            .id(id.clone())
            .children(places::mark_text(format!("{id}-slot"), slot.name()))
            .relative()
            .flex_none()
            .rounded(radius);
        if slot == (Slot::Small { large: true }) {
            // What the window can be moved by.
            return tile
                .role(Role::Image)
                .aria_label(description)
                .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move());
        }
        if slot.is_main() {
            return tile
                .role(Role::Image)
                .aria_label(description)
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    if event.click_count() == 2 {
                        this.toggle_fullscreen(window, cx);
                    }
                }));
        }
        let ring = div()
            .absolute()
            .inset_0()
            .rounded(radius)
            .border_3()
            .border_color(gpui::transparent_black());
        let tile = tile
            .group("tile")
            .role(Role::Button)
            .aria_label(format!("{description}. Show large"))
            .cursor_pointer()
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if !is_click(event) {
                    return;
                }
                this.show_large(&item, cx);
                // The tile is somewhere else now, or gone.
                if window.window_handle() == this.window {
                    window.focus(&this.focus, cx);
                }
            }));
        match slot {
            // The one around it has the keyboard, and moves it with the arrows.
            Slot::Floating => tile,
            _ => tile
                .tab_index(0)
                .border_2()
                .border_color(gpui::transparent_black())
                .focus_visible(move |style| style.border_color(theme.accent)),
        }
        .when(slot == Slot::Strip, |this| this.shadow_md())
        .child(ring)
    }

    /// What the room watches, small.
    pub(super) fn content_tile(
        &self,
        slot: Slot,
        (width, height): (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let picture = |icon_of: Icon| {
            icon(icon_of)
                .size(px(28.0))
                .text_color(gpui::white().opacity(0.7))
                .into_any_element()
        };
        let video = |video: &Entity<VideoView>| {
            div()
                .absolute()
                .inset_0()
                .child(video.clone())
                .into_any_element()
        };
        let (label, inside): (SharedString, _) = if self.room.mode != ViewingMode::Screen {
            (
                words::other_mode(self.room.mode).0.into(),
                picture(Icon::Film),
            )
        } else if let Some(live) = self.sharing.live() {
            let inside = if live.source.preview.is_shown() {
                video(&live.source.picture)
            } else {
                picture(Icon::Monitor)
            };
            ("Your screen".into(), inside)
        } else if self.shared_tab().is_some() {
            ("Your browser tab".into(), picture(Icon::Globe))
        } else {
            let name = self.someone_shares();
            let name = name.map_or("Someone", |id| words::name_of(&self.room, id));
            let inside = if self.popouts.film.is_some() {
                picture(Icon::PictureInPicture)
            } else {
                video(&self.stage_picture(cx))
            };
            (format!("{name}’s screen").into(), inside)
        };
        let theme = theme(cx);
        let caption = caption(&theme)
            .absolute()
            .left(px(6.0))
            .bottom(px(6.0))
            .max_w(px(width - 12.0))
            .child(
                icon(Icon::Monitor)
                    .size(px(12.0))
                    .text_color(theme.foreground),
            )
            .child(div().min_w_0().truncate().child(label.clone()));
        self.tile("content-tile".into(), label, Item::Content, slot, cx)
            .w(px(width))
            .h(px(height))
            .children(places::mark("content-tile"))
            .child(
                div()
                    .size_full()
                    .rounded(slot.radius())
                    .bg(gpui::black())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(inside)
                    .child(caption),
            )
            .into_any_element()
    }

    /// Something to do with a tile, over its corner. Seen while the mouse or the keyboard is
    /// there, or always.
    pub(super) fn tile_button(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        picture: Icon,
        always: bool,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> gpui::Stateful<Div> {
        let theme = theme(cx);
        let button = custom(
            id,
            label,
            Look::Plain,
            cx,
            cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                on_click(this, window, cx);
            }),
        );
        button
            .size(px(32.0))
            .child(
                glass(cx)
                    .size_full()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(picture).size(px(15.0)).text_color(theme.foreground)),
            )
            .when(!always, |this| {
                this.opacity(0.0)
                    .group_hover("tile", |style| style.opacity(1.0))
                    .focus_visible(|style| style.opacity(1.0))
            })
    }
}

fn call_state(member: &CallMember) -> Option<&'static str> {
    match member.phase {
        CallPhase::Connected => None,
        CallPhase::Connecting => Some("Connecting…"),
        CallPhase::Reconnecting => Some("Reconnecting…"),
        CallPhase::Failed => Some("Can’t connect"),
    }
}
