//! Vibe's colours (docs/DECISIONS.md, D32), the same in light and dark as in the web app.

use crate::preferences::Appearance;
use gpui::{App, Global, Hsla, Rgba, WindowAppearance, rgb, rgba};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub background: Rgba,
    pub foreground: Rgba,
    pub card: Rgba,
    pub secondary: Rgba,
    pub secondary_hover: Rgba,
    pub muted: Rgba,
    pub border: Rgba,
    pub accent: Rgba,
    pub accent_hover: Rgba,
    pub accent_soft: Rgba,
    pub destructive: Rgba,
    pub success: Rgba,
    pub warning: Rgba,
    pub stage: Rgba,
    /// Floating controls. GPUI cannot blur what is behind an element, so they are a little less
    /// transparent than on the web.
    pub glass: Rgba,
    pub glass_hover: Rgba,
}

/// Text and icons on the accent, the destructive colour and on video.
pub const ON_ACCENT: u32 = 0xffffff;

impl Theme {
    pub fn light() -> Self {
        Self {
            dark: false,
            background: rgb(0xfaf6f4),
            foreground: rgb(0x1d1d1f),
            card: rgb(0xffffff),
            secondary: rgb(0xefeae7),
            secondary_hover: rgb(0xe5dfdb),
            muted: rgb(0x6e6e73),
            border: rgba(0x1d1d1f1a),
            accent: rgb(0x007aff),
            accent_hover: rgb(0x0a6fe0),
            accent_soft: rgba(0x007aff1f),
            destructive: rgb(0xd92d20),
            success: rgb(0x1f8a3b),
            warning: rgb(0xb25000),
            stage: rgb(0x0b0b0c),
            glass: rgba(0xffffffe6),
            glass_hover: rgba(0x1d1d1f12),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            background: rgb(0x101012),
            foreground: rgb(0xf5f5f7),
            card: rgb(0x1c1c1e),
            secondary: rgb(0x2c2c2e),
            secondary_hover: rgb(0x3a3a3c),
            muted: rgb(0x98989d),
            border: rgba(0xf5f5f71f),
            accent: rgb(0x0a84ff),
            accent_hover: rgb(0x2f97ff),
            accent_soft: rgba(0x0a84ff33),
            destructive: rgb(0xff453a),
            success: rgb(0x30d158),
            warning: rgb(0xffd60a),
            stage: rgb(0x000000),
            glass: rgba(0x1c1c1ee6),
            glass_hover: rgba(0xf5f5f71a),
        }
    }

    pub fn of(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
        }
    }

    /// What the person wants, with what the computer looks like for whoever has no wish.
    pub fn chosen(wish: Appearance, system: WindowAppearance) -> Self {
        match wish {
            Appearance::System => Self::of(system),
            Appearance::Light => Self::light(),
            Appearance::Dark => Self::dark(),
        }
    }

    pub fn faded(colour: Rgba, alpha: f32) -> Hsla {
        Hsla::from(colour).opacity(alpha)
    }
}

impl Global for Theme {}

/// The colours to draw with now.
pub fn theme(cx: &App) -> Theme {
    *cx.global::<Theme>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whoever_has_no_wish_follows_the_computer() {
        use WindowAppearance::{Dark, Light};
        for (wish, by_day, by_night) in [
            (Appearance::System, false, true),
            (Appearance::Light, false, false),
            (Appearance::Dark, true, true),
        ] {
            assert_eq!(Theme::chosen(wish, Light).dark, by_day);
            assert_eq!(Theme::chosen(wish, Dark).dark, by_night);
        }
    }
}
