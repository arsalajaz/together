//! A bar that follows the microphone, so that people see that it works.

use crate::assets::{Icon, icon};
use crate::theme::theme;
use crate::ui::parts::caption;
use crate::ui::places;
use gpui::{Context, Render, Role, Task, Window, div, prelude::*, px};
use std::time::Duration;
use vibe_media::Engine;

const PAUSE: Duration = Duration::from_millis(50);
const WIDTH: f32 = 64.0;

pub struct LevelMeter {
    level: f32,
    _follow: Task<()>,
}

/// How much of the bar is filled. Speech is around a tenth, which should fill most of it.
fn filled(level: f32) -> f32 {
    (level * 6.0).clamp(0.04, 1.0)
}

impl LevelMeter {
    pub fn new(engine: Engine, cx: &mut Context<Self>) -> Self {
        Self {
            level: 0.0,
            _follow: cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(PAUSE).await;
                    // Up at once, and down a little slower, as people expect it.
                    let now = engine.microphone_level();
                    let shown = this.update(cx, |this, cx| {
                        let level = now.max(this.level * 0.6);
                        if filled(level) != filled(this.level) {
                            cx.notify();
                        }
                        this.level = level;
                    });
                    if shown.is_err() {
                        return;
                    }
                }
            }),
        }
    }
}

impl Render for LevelMeter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let filled = filled(self.level);
        caption(&theme)
            .id("microphone-level")
            .children(places::mark_text(
                "microphone-level",
                format!("{filled:.2}"),
            ))
            .relative()
            .role(Role::Meter)
            .aria_label("Microphone level")
            .gap_2()
            .py(px(5.0))
            .child(icon(Icon::Mic).size(px(13.0)).text_color(theme.foreground))
            .child(
                div()
                    .w(px(WIDTH))
                    .h(px(6.0))
                    .rounded_full()
                    .bg(theme.secondary_hover)
                    .child(
                        div()
                            .w(px(WIDTH * filled))
                            .h_full()
                            .rounded_full()
                            .bg(theme.success),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::filled;

    #[test]
    fn speech_fills_most_of_the_bar_and_silence_still_shows_one() {
        assert_eq!(filled(0.0), 0.04);
        assert!((0.5..0.9).contains(&filled(0.12)));
        assert_eq!(filled(1.0), 1.0);
    }
}
