//! Choosing how good a shared picture should be.

use crate::room::RoomView;
use crate::room::quality::Quick;
use crate::theme::theme;
use crate::ui::button::{Look, button};
use crate::ui::controls::{RADIOS, Segment, choices, segments};
use crate::ui::places;
use crate::words;
use gpui::{Context, Div, FontWeight, div, prelude::*, px};
use vibe_protocol::quality::{CAPS, Codec, PRESETS, Priority};

impl RoomView {
    /// The simple choices, and under "More options" everything they stand for.
    pub(super) fn quality_picker(&self, viewers: u32, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let quality = self.sharing.quality;
        let quick = Quick::of(&quality);
        let mut options: Vec<_> = Quick::ALL
            .into_iter()
            .map(|quick| Segment::new(Some(quick), words::quick(quick).0))
            .collect();
        if quick.is_none() {
            // Says what is chosen; choosing it would change nothing.
            options.push(Segment::new(None, "Custom"));
        }
        let hint = match quick {
            Some(quick) => words::quick(quick).1,
            None => "Your own settings, under “More options”.",
        };
        let details = self.sharing.details;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                segments(
                    "quality",
                    "Quality",
                    RADIOS,
                    options,
                    quick,
                    cx,
                    Self::quality_changer(
                        |quality, quick: Option<Quick>| {
                            if let Some(quick) = quick {
                                *quality = quick.settings();
                            }
                        },
                        cx,
                    ),
                )
                .flex_none(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("quality-hint")
                            .children(places::mark_text("quality-hint", hint))
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.0))
                            .text_color(theme.muted)
                            .child(hint),
                    )
                    .child(button(
                        "quality-details",
                        if details {
                            "Fewer options"
                        } else {
                            "More options"
                        },
                        None,
                        Look::Plain,
                        false,
                        cx,
                        cx.listener(|this, _, _, cx| this.toggle_quality_details(cx)),
                    )),
            )
            .when(details, |this| {
                this.child(self.quality_details(viewers, cx))
            })
    }

    fn quality_details(&self, viewers: u32, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let quality = self.sharing.quality;
        let part = |label: &'static str, control: gpui::AnyElement| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .child(label),
                )
                .child(control)
        };
        let most = quality.preset_id.preset().max_bitrate_kbps;
        let caps = CAPS.into_iter().filter(|cap| *cap < most);
        let limits = [Segment::new(None, "No limit")]
            .into_iter()
            .chain(caps.map(|cap| Segment::new(Some(cap), words::bitrate(cap))));
        let offered = &self.sharing.codecs;
        let codecs = [Codec::Auto]
            .into_iter()
            .chain(offered.iter().copied())
            .map(|codec| Segment::new(codec, words::codec(codec)));
        let codec = if offered.contains(&quality.codec) {
            quality.codec
        } else {
            Codec::Auto
        };
        let estimate = words::upload(&quality, viewers);
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(part(
                "Picture size & smoothness",
                choices(
                    ("quality-preset", "Picture size and smoothness"),
                    3,
                    PRESETS.map(|preset| Segment::new(preset.id, preset.label)),
                    quality.preset_id,
                    cx,
                    Self::quality_changer(|quality, preset| quality.preset_id = preset, cx),
                )
                .into_any_element(),
            ))
            .child(part(
                "When the connection struggles, keep",
                segments(
                    "quality-priority",
                    "When the connection struggles, keep",
                    RADIOS,
                    Priority::ALL
                        .map(|priority| Segment::new(priority, words::priority(priority).0)),
                    quality.priority,
                    cx,
                    Self::quality_changer(|quality, priority| quality.priority = priority, cx),
                )
                .into_any_element(),
            ))
            .child(
                div()
                    .mt(px(-10.0))
                    .text_size(px(12.0))
                    .text_color(theme.muted)
                    .child(words::priority(quality.priority).1),
            )
            .child(part(
                "Data limit per viewer",
                choices(
                    ("quality-limit", "Data limit per viewer"),
                    4,
                    limits,
                    quality.max_bitrate_kbps.filter(|cap| *cap < most),
                    cx,
                    Self::quality_changer(|quality, cap| quality.max_bitrate_kbps = cap, cx),
                )
                .into_any_element(),
            ))
            .child(part(
                "Video codec",
                segments(
                    "quality-codec",
                    "Video codec",
                    RADIOS,
                    codecs,
                    codec,
                    cx,
                    Self::quality_changer(|quality, codec| quality.codec = codec, cx),
                )
                .into_any_element(),
            ))
            .child(
                div()
                    .id("quality-estimate")
                    .children(places::mark_text("quality-estimate", &estimate))
                    .text_size(px(12.0))
                    .line_height(px(17.0))
                    .text_color(theme.muted)
                    .child(estimate),
            )
    }
}
