//! The first screen: a name, then a new room or somebody's invitation.

use crate::assets::{Icon, icon, living_room};
use crate::core::Core;
use crate::links;
use crate::preferences::preferences;
use crate::room::appearance_choice;
use crate::theme::theme;
use crate::ui::button::{Look as ButtonLook, button, custom};
use crate::ui::parts::{card, field, problem, spinner};
use crate::ui::places;
use crate::ui::text_input::{TextInput, TextInputEvent};
use crate::updates::{State, updates};
use crate::words;
use gpui::{
    App, Context, Div, Entity, EventEmitter, Focusable, ObjectFit, Role, SharedString, Task,
    Window, div, img, prelude::*, px,
};
use std::time::Duration;
use vibe_protocol::invite::{InviteError, parse_invite};
use vibe_protocol::limits::DISPLAY_NAME_MAX;
use vibe_protocol::room::{RoomPreview, ViewingMode};
use vibe_protocol::{AppError, ErrorCode, RoomId, validate_display_name};

/// Longer than any invitation.
const INVITE_MAX: usize = 300;
const PREVIEW_DELAY: Duration = Duration::from_millis(350);
/// What is known about a room is worth this long: people come, go and start calls.
const FRESH: Duration = Duration::from_secs(15);

pub enum HomeEvent {
    /// The session is there: show the room.
    Entered,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Busy {
    No,
    Creating,
    Joining,
}

/// Which field a message belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Problem {
    Name(SharedString),
    Create(SharedString),
    Join(SharedString),
}

/// What is known about the room of the invitation.
enum Look {
    /// There is no invitation yet.
    Nowhere,
    Asking(#[allow(dead_code)] Task<()>),
    Seen {
        room: RoomPreview,
        is_old: bool,
        _aging: Task<()>,
    },
    /// The server did not say. The reason is the problem below the invitation.
    Failed,
}

pub struct Home {
    core: Core,
    name: Entity<TextInput>,
    invite: Entity<TextInput>,
    look: Look,
    busy: Busy,
    problem: Option<Problem>,
    /// Why the last room is gone.
    notice: Option<SharedString>,
}

impl EventEmitter<HomeEvent> for Home {}

impl Home {
    pub fn new(
        core: Core,
        invite: &str,
        notice: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = preferences(cx).display_name.clone();
        let name_field = cx.new(|cx| {
            let mut input =
                TextInput::new("What friends call you", "Your name", DISPLAY_NAME_MAX, cx);
            input.set_text(name.clone(), cx);
            input
        });
        let invite_field = cx.new(|cx| {
            let mut input =
                TextInput::new("Paste an invitation", "Invitation link", INVITE_MAX, cx);
            input.set_text(invite.to_owned(), cx);
            input
        });
        cx.subscribe_in(
            &name_field,
            window,
            |this, _, event, window, cx| match event {
                TextInputEvent::Changed => this.forgive(cx),
                // Whoever pasted an invitation wants to join.
                TextInputEvent::Submitted if this.invite.read(cx).text().trim().is_empty() => {
                    this.create(window, cx);
                }
                TextInputEvent::Submitted => this.join(window, cx),
            },
        )
        .detach();
        cx.subscribe_in(
            &invite_field,
            window,
            |this, _, event, window, cx| match event {
                TextInputEvent::Changed => {
                    this.forgive(cx);
                    this.look(PREVIEW_DELAY, cx);
                }
                TextInputEvent::Submitted => this.join(window, cx),
            },
        )
        .detach();
        let first = if name.is_empty() {
            &name_field
        } else {
            &invite_field
        };
        window.focus(&first.focus_handle(cx), cx);
        if let Some(updates) = updates(cx) {
            cx.observe(&updates, |_, _, cx| cx.notify()).detach();
        }
        let mut this = Self {
            core,
            name: name_field,
            invite: invite_field,
            look: Look::Nowhere,
            busy: Busy::No,
            problem: None,
            notice: notice.map(Into::into),
        };
        this.look(PREVIEW_DELAY, cx);
        // Back from the chat where the invitation came from, perhaps minutes later.
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() && matches!(this.look, Look::Seen { is_old: true, .. }) {
                this.look(Duration::ZERO, cx);
            }
        })
        .detach();
        this
    }

    pub fn name(&self, cx: &gpui::App) -> String {
        self.name.read(cx).text().trim().to_owned()
    }

    fn forgive(&mut self, cx: &mut Context<Self>) {
        self.problem = None;
        cx.notify();
    }

    fn room(&self, cx: &Context<Self>) -> Result<RoomId, InviteError> {
        let web = &self.core.client.config().web_url;
        parse_invite(self.invite.read(cx).text(), web)
    }

    /// Asks who is in the room, once the invitation is complete.
    fn look(&mut self, delay: Duration, cx: &mut Context<Self>) {
        self.look = Look::Nowhere;
        cx.notify();
        let Ok(room) = self.room(cx) else {
            return;
        };
        let (client, runtime) = (self.core.client.clone(), self.core.runtime.clone());
        self.look = Look::Asking(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let result = runtime
                .run(async move { client.preview(&room).await })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.look = match result {
                    Some(Ok(room)) => Look::Seen {
                        room,
                        is_old: false,
                        _aging: cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(FRESH).await;
                            let _ = this.update(cx, |this, cx| {
                                if let Look::Seen { is_old, .. } = &mut this.look {
                                    *is_old = true;
                                    cx.notify();
                                }
                            });
                        }),
                    },
                    Some(Err(error)) => {
                        this.problem = Some(Problem::Join(error.user_message().into()));
                        Look::Failed
                    }
                    None => Look::Failed,
                };
                cx.notify();
            });
        }));
    }

    fn look_again(&mut self, cx: &mut Context<Self>) {
        self.problem = None;
        self.look(Duration::ZERO, cx);
    }

    fn valid_name(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        let checked = validate_display_name(self.name.read(cx).text());
        match checked {
            Ok(name) => Some(name),
            Err(message) => {
                self.problem = Some(Problem::Name(message.into()));
                window.focus(&self.name.focus_handle(cx), cx);
                cx.notify();
                None
            }
        }
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.valid_name(window, cx) else {
            return;
        };
        let client = self.core.client.clone();
        self.enter(Busy::Creating, Problem::Create, cx, async move {
            client.create(&name).await
        });
    }

    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let room = match self.room(cx) {
            Ok(room) => room,
            Err(error) => {
                self.problem = Some(Problem::Join(error.to_string().into()));
                window.focus(&self.invite.focus_handle(cx), cx);
                cx.notify();
                return;
            }
        };
        let Some(name) = self.valid_name(window, cx) else {
            return;
        };
        let client = self.core.client.clone();
        self.enter(Busy::Joining, Problem::Join, cx, async move {
            client.join(&room, &name).await
        });
    }

    fn enter(
        &mut self,
        busy: Busy,
        problem: fn(SharedString) -> Problem,
        cx: &mut Context<Self>,
        entering: impl Future<Output = Result<(), AppError>> + Send + 'static,
    ) {
        if self.busy != Busy::No {
            return;
        }
        self.busy = busy;
        self.problem = None;
        self.notice = None;
        cx.notify();
        let entering = self.core.runtime.run(entering);
        cx.spawn(async move |this, cx| {
            let result = entering.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = Busy::No;
                match result {
                    Some(Ok(())) => cx.emit(HomeEvent::Entered),
                    Some(Err(error)) => {
                        this.problem = Some(problem(error.user_message().into()));
                        // It is not the way it looked.
                        if matches!(error.code, ErrorCode::RoomLocked | ErrorCode::RoomFull) {
                            this.look(Duration::ZERO, cx);
                        }
                    }
                    None => {
                        let text = ErrorCode::InternalError.message();
                        this.problem = Some(problem(text.into()));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Who is there, and a way to ask again when it may be different by now.
    fn invitation_state(&self, cx: &mut Context<Self>) -> Option<Div> {
        let muted = theme(cx).muted;
        let row = div().flex().items_center().gap_2().text_color(muted);
        let (text, again) = match &self.look {
            Look::Nowhere => return None,
            Look::Asking(_) => {
                return Some(
                    row.child(spinner(px(14.0), cx))
                        .child("Looking for the room…"),
                );
            }
            Look::Seen { room, is_old, .. } => {
                let text = describe(room);
                if *is_old {
                    (Some(format!("Earlier: {text}")), true)
                } else {
                    (Some(text), room.locked || room.full)
                }
            }
            Look::Failed => (None, true),
        };
        let again = again.then(|| {
            custom(
                "look-again",
                "Look again who is there",
                ButtonLook::Plain,
                cx,
                cx.listener(|this, _, _, cx| this.look_again(cx)),
            )
            .h(px(28.0))
            .px_2()
            .gap(px(6.0))
            .child(icon(Icon::Refresh).size(px(14.0)).text_color(muted))
            .child("Check again")
        });
        Some(
            row.children(text.map(|text| {
                div()
                    .id("room-preview")
                    .children(places::mark_text("room-preview", &text))
                    .relative()
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .flex_1()
                    .min_w_0()
                    .child(text)
            }))
            .children(again),
        )
    }
}

/// Which version this is, and whether there is a newer one.
fn version_state(cx: &App) -> Option<Div> {
    let updates = updates(cx)?;
    let state = updates.read(cx).state();
    let text = words::update(state);
    let theme = theme(cx);
    let plain = |id: &'static str, label: &'static str| {
        let updates = updates.clone();
        button(
            id,
            label,
            None,
            ButtonLook::Plain,
            false,
            cx,
            move |_, _, cx| updates.update(cx, |updates, cx| updates.ask(cx)),
        )
        .h(px(28.0))
        .px_2()
        .text_size(px(13.0))
    };
    let next = match state {
        State::Asking | State::Getting(_) | State::Newest | State::NeedsNewerSystem(_) => None,
        State::Quiet => Some(plain("check-for-updates", "Check for updates")),
        State::Failed => Some(plain("check-for-updates", "Try again")),
        State::Ready(_) => {
            let updates = updates.clone();
            Some(button(
                "restart-to-update",
                "Restart to update",
                Some(Icon::Refresh),
                ButtonLook::Secondary,
                false,
                cx,
                move |_, _, cx| updates.update(cx, |updates, cx| updates.restart(cx)),
            ))
        }
        State::ByHand { installer, .. } => {
            let installer = installer.clone();
            Some(button(
                "download-update",
                "Download",
                Some(Icon::Download),
                ButtonLook::Secondary,
                false,
                cx,
                move |_, _, cx| links::open(&installer, cx),
            ))
        }
    };
    let waits = matches!(state, State::Asking | State::Getting(_));
    Some(
        div()
            .max_w(px(400.0))
            .min_h(px(40.0))
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .text_size(px(13.0))
            .text_color(theme.muted)
            .children(waits.then(|| spinner(px(14.0), cx)))
            .child(
                div()
                    .id("version")
                    .children(places::mark_text("version", &text))
                    .relative()
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .min_w_0()
                    .child(text),
            )
            .children(next),
    )
}

fn describe(room: &RoomPreview) -> String {
    let mut parts = vec![
        match &room.host_name {
            Some(host) => format!("{host}’s room"),
            None => "An open room".into(),
        },
        format!(
            "{} of {} here",
            room.participant_count, room.max_participants
        ),
    ];
    if room.locked {
        parts.push("locked".into());
    }
    if room.full {
        parts.push("full".into());
    }
    if room.in_call > 0 {
        parts.push(format!("{} in the call", room.in_call));
    }
    if room.mode != ViewingMode::Screen {
        parts.push("watching Netflix".into());
    } else if room.sharing {
        parts.push("watching now".into());
    }
    parts.join(" · ")
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let wide = window.viewport_size().width > px(860.0);
        let label = |text: &'static str| {
            div()
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(text)
        };
        let (name_problem, create_problem, join_problem) = match &self.problem {
            Some(Problem::Name(text)) => (Some(text.clone()), None, None),
            Some(Problem::Create(text)) => (None, Some(text.clone()), None),
            Some(Problem::Join(text)) => (None, None, Some(text.clone())),
            None => (None, None, None),
        };
        let create = button(
            "create-room",
            if self.busy == Busy::Creating {
                "Starting…"
            } else {
                "Start a room"
            },
            None,
            ButtonLook::Primary,
            self.busy != Busy::No,
            cx,
            cx.listener(|this, _, window, cx| this.create(window, cx)),
        );
        let join = button(
            "join-room",
            if self.busy == Busy::Joining {
                "Joining…"
            } else {
                "Join"
            },
            Some(Icon::ArrowRight),
            ButtonLook::Secondary,
            self.busy != Busy::No,
            cx,
            cx.listener(|this, _, window, cx| this.join(window, cx)),
        );
        let line = || div().flex_1().h(px(1.0)).bg(theme.border);
        let form = card(cx)
            .w(px(400.0))
            .flex_none()
            .p(px(28.0))
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(26.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Watch together, anywhere"),
                    )
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(theme.muted)
                            .child("Share your screen, talk and see each other while you watch."),
                    ),
            )
            .children(
                self.notice
                    .clone()
                    .map(|text| problem("room-ended", text, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(label("Your name"))
                    .child(field("name", &self.name, cx))
                    .children(name_problem.map(|text| problem("name-problem", text, cx))),
            )
            .child(create.w_full().h(px(44.0)))
            .children(create_problem.map(|text| problem("create-problem", text, cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_size(px(12.0))
                    .text_color(theme.muted)
                    .child(line())
                    .child("or join a room")
                    .child(line()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(field("invitation", &self.invite, cx).flex_1().min_w_0())
                            .child(join),
                    )
                    .child(
                        div()
                            .min_h(px(28.0))
                            .flex()
                            .flex_col()
                            .justify_center()
                            .gap_1()
                            .text_size(px(13.0))
                            .children(join_problem.map(|text| problem("join-problem", text, cx)))
                            .children(self.invitation_state(cx)),
                    ),
            );
        let content = div()
            .min_h_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(48.0))
            .p_6()
            .when(wide, |this| {
                this.child(div().flex_1().max_w(px(560.0)).h(px(330.0)).children(
                    living_room().map(|picture| {
                        img(picture)
                            .size_full()
                            .rounded(px(24.0))
                            .object_fit(ObjectFit::Cover)
                    }),
                ))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .items_center()
                    .gap_4()
                    .child(form)
                    .child(appearance_choice(cx).w(px(320.0)))
                    .children(version_state(cx)),
            );
        // Higher than the smallest window.
        div()
            .id("home")
            .size_full()
            .overflow_y_scroll()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guest_reads_whether_they_can_come_in_and_what_is_on() {
        let mut room = RoomPreview {
            host_name: Some("Sarah".into()),
            participant_count: 1,
            max_participants: 2,
            mode: ViewingMode::Screen,
            locked: false,
            full: false,
            sharing: false,
            in_call: 0,
        };
        assert_eq!(describe(&room), "Sarah’s room · 1 of 2 here");
        (room.in_call, room.sharing) = (1, true);
        assert_eq!(
            describe(&room),
            "Sarah’s room · 1 of 2 here · 1 in the call · watching now"
        );
        (room.locked, room.full) = (true, true);
        assert!(describe(&room).contains("here · locked · full · 1 in the call"));
    }
}
