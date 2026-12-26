//! The first screen: a name, then a new room or somebody's invitation.

use crate::assets::{Icon, living_room};
use crate::core::Core;
use crate::theme::theme;
use crate::ui::button::{Look, button};
use crate::ui::parts::{card, field, problem, spinner};
use crate::ui::text_input::{TextInput, TextInputEvent};
use gpui::{
    Context, Entity, EventEmitter, Focusable, ObjectFit, Role, SharedString, Task, Window, div,
    img, prelude::*, px,
};
use std::time::Duration;
use vibe_protocol::invite::{InviteError, parse_invite};
use vibe_protocol::limits::DISPLAY_NAME_MAX;
use vibe_protocol::room::{RoomPreview, ViewingMode};
use vibe_protocol::{AppError, RoomId, validate_display_name};

/// Longer than any invitation.
const INVITE_MAX: usize = 300;
const PREVIEW_DELAY: Duration = Duration::from_millis(350);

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

pub struct Home {
    core: Core,
    name: Entity<TextInput>,
    invite: Entity<TextInput>,
    preview: Option<RoomPreview>,
    looking: Option<Task<()>>,
    busy: Busy,
    problem: Option<Problem>,
    /// Why the last room is gone.
    notice: Option<SharedString>,
}

impl EventEmitter<HomeEvent> for Home {}

impl Home {
    pub fn new(
        core: Core,
        name: &str,
        invite: &str,
        notice: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name_field = cx.new(|cx| {
            let mut input =
                TextInput::new("What friends call you", "Your name", DISPLAY_NAME_MAX, cx);
            input.set_text(name.to_owned(), cx);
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
                    this.look(cx);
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
        let mut this = Self {
            core,
            name: name_field,
            invite: invite_field,
            preview: None,
            looking: None,
            busy: Busy::No,
            problem: None,
            notice: notice.map(Into::into),
        };
        this.look(cx);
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
    fn look(&mut self, cx: &mut Context<Self>) {
        self.preview = None;
        self.looking = None;
        let Ok(room) = self.room(cx) else {
            return;
        };
        let (client, runtime) = (self.core.client.clone(), self.core.runtime.clone());
        self.looking = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PREVIEW_DELAY).await;
            let result = runtime
                .run(async move { client.preview(&room).await })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.looking = None;
                match result {
                    Some(Ok(preview)) => this.preview = Some(preview),
                    Some(Err(error)) => {
                        this.problem = Some(Problem::Join(error.user_message().into()));
                    }
                    None => {}
                }
                cx.notify();
            });
        }));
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
                    Some(Err(error)) => this.problem = Some(problem(error.user_message().into())),
                    None => {
                        let text = vibe_protocol::ErrorCode::InternalError.message();
                        this.problem = Some(problem(text.into()));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn invitation_state(&self, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        let muted = theme(cx).muted;
        if self.looking.is_some() {
            let row = div()
                .flex()
                .items_center()
                .gap_2()
                .text_color(muted)
                .child(spinner(px(14.0), cx))
                .child("Looking for the room…");
            return Some(row.into_any_element());
        }
        let preview = self.preview.as_ref()?;
        Some(
            div()
                .id("room-preview")
                .role(Role::Status)
                .text_color(muted)
                .child(describe(preview))
                .into_any_element(),
        )
    }
}

fn describe(preview: &RoomPreview) -> String {
    let mut text = match &preview.host_name {
        Some(host) => format!("{host}’s room"),
        None => "An open room".into(),
    };
    text += &format!(
        " · {} of {} here",
        preview.participant_count, preview.max_participants
    );
    if preview.full {
        text += " · full";
    } else if preview.locked {
        text += " · locked";
    } else if preview.mode != ViewingMode::Screen {
        text += " · watching Netflix, which works in the browser";
    } else if preview.sharing {
        text += " · watching now";
    }
    text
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
            Look::Primary,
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
            Look::Secondary,
            self.busy != Busy::No,
            cx,
            cx.listener(|this, _, window, cx| this.join(window, cx)),
        );
        let line = || div().flex_1().h(px(1.0)).bg(theme.border);
        let form =
            card(cx)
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
                                .child("Watch together"),
                        )
                        .child(div().text_size(px(14.0)).text_color(theme.muted).child(
                            "Share your screen, talk and see each other, wherever you are.",
                        )),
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
                        .child(div().min_h(px(20.0)).text_size(px(13.0)).children(
                            match join_problem {
                                Some(text) => {
                                    Some(problem("join-problem", text, cx).into_any_element())
                                }
                                None => self.invitation_state(cx),
                            },
                        )),
                );
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(48.0))
            .p_6()
            .bg(theme.background)
            .text_color(theme.foreground)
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
            .child(form)
    }
}
