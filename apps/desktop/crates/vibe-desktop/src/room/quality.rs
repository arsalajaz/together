//! How good a shared picture should be.

use super::RoomView;
use crate::preferences;
use crate::words;
use gpui::{App, Context, Window};
use vibe_media::MediaError;
use vibe_protocol::quality::{PresetId, QualitySettings};

/// The choices for most people, as in the web app. Anything else is their own mixture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quick {
    Saver,
    Sharp,
    Best,
}

impl Quick {
    pub const ALL: [Self; 3] = [Self::Saver, Self::Sharp, Self::Best];

    pub fn settings(self) -> QualitySettings {
        QualitySettings::preset(match self {
            Self::Saver => PresetId::P720F30,
            Self::Sharp => PresetId::P1080F60,
            Self::Best => PresetId::P1440F60,
        })
    }

    /// The choice that these settings are exactly.
    pub fn of(settings: &QualitySettings) -> Option<Self> {
        let is = |quick: &Self| quick.settings() == *settings;
        Self::ALL.into_iter().find(is)
    }
}

impl RoomView {
    /// Changes the settings here and for later. A share that runs takes them over at once; when
    /// it cannot, everything goes back to what it uses.
    pub(super) fn choose_quality(&mut self, quality: QualitySettings, cx: &mut Context<Self>) {
        self.remember_quality(quality, cx);
        let Some(live) = self.sharing.live() else {
            return;
        };
        let changing = self.core.runtime.run(live.presenter.set_quality(quality));
        cx.spawn(async move |this, cx| {
            let result = changing.await.unwrap_or(Err(MediaError::Ended));
            let Err(error) = result else { return };
            tracing::warn!(%error, "the quality did not change");
            let _ = this.update(cx, |this, cx| {
                // Unless something else was chosen or the share is over.
                if let Some(live) = this.sharing.live()
                    && this.sharing.quality == quality
                {
                    let in_force = live.presenter.view().borrow().quality;
                    this.remember_quality(in_force, cx);
                    this.complain(words::QUALITY_STAYS, cx);
                }
            });
        })
        .detach();
    }

    fn remember_quality(&mut self, quality: QualitySettings, cx: &mut Context<Self>) {
        self.sharing.quality = quality;
        preferences::choose(cx, |now| now.quality = quality);
        cx.notify();
    }

    /// For a control that changes one part of the settings.
    pub(super) fn quality_changer<T: 'static>(
        change: impl Fn(&mut QualitySettings, T) + Clone + 'static,
        cx: &Context<Self>,
    ) -> impl Fn(T, &mut Window, &mut App) + Clone + 'static {
        let view = cx.entity().downgrade();
        move |value, _, cx| {
            let _ = view.update(cx, |this, cx| {
                let mut quality = this.sharing.quality;
                change(&mut quality, value);
                let most = quality.preset_id.preset().max_bitrate_kbps;
                // A limit that limits nothing any more.
                quality.max_bitrate_kbps = quality.max_bitrate_kbps.filter(|cap| *cap < most);
                this.choose_quality(quality, cx);
            });
        }
    }

    pub(super) fn toggle_quality_details(&mut self, cx: &mut Context<Self>) {
        self.sharing.details = !self.sharing.details;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vibe_protocol::quality::Codec;

    #[test]
    fn a_quick_choice_is_recognised_only_when_nothing_else_differs() {
        for quick in Quick::ALL {
            assert_eq!(Quick::of(&quick.settings()), Some(quick));
        }
        assert_eq!(Quick::of(&QualitySettings::default()), Some(Quick::Sharp));
        let mut own = Quick::Best.settings();
        own.codec = Codec::Vp9;
        assert_eq!(Quick::of(&own), None);
        // What "Lighter" was in an earlier version.
        assert_eq!(
            Quick::of(&QualitySettings::preset(PresetId::P1080F30)),
            None
        );
    }
}
