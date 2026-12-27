//! `QUALITY_PRESETS` and how a preset becomes encoder limits (`packages/webrtc/src/quality.ts`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PresetId {
    #[serde(rename = "480p30")]
    P480F30,
    #[serde(rename = "720p30")]
    P720F30,
    #[serde(rename = "720p60")]
    P720F60,
    #[serde(rename = "1080p30")]
    P1080F30,
    #[serde(rename = "1080p60")]
    P1080F60,
    #[serde(rename = "1440p30")]
    P1440F30,
    #[serde(rename = "1440p60")]
    P1440F60,
    #[serde(rename = "2160p30")]
    P2160F30,
    #[serde(rename = "2160p60")]
    P2160F60,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    pub id: PresetId,
    pub label: &'static str,
    pub width: u32,
    pub height: u32,
    pub frame_rate: u32,
    pub max_bitrate_kbps: u32,
}

const fn preset(
    id: PresetId,
    label: &'static str,
    (width, height): (u32, u32),
    frame_rate: u32,
    max_bitrate_kbps: u32,
) -> Preset {
    Preset {
        id,
        label,
        width,
        height,
        frame_rate,
        max_bitrate_kbps,
    }
}

pub const PRESETS: [Preset; 9] = [
    preset(PresetId::P480F30, "480p · 30 FPS", (854, 480), 30, 1_000),
    preset(PresetId::P720F30, "720p · 30 FPS", (1280, 720), 30, 2_500),
    preset(PresetId::P720F60, "720p · 60 FPS", (1280, 720), 60, 4_000),
    preset(
        PresetId::P1080F30,
        "1080p · 30 FPS",
        (1920, 1080),
        30,
        5_000,
    ),
    preset(
        PresetId::P1080F60,
        "1080p · 60 FPS",
        (1920, 1080),
        60,
        8_000,
    ),
    preset(
        PresetId::P1440F30,
        "1440p · 30 FPS",
        (2560, 1440),
        30,
        10_000,
    ),
    preset(
        PresetId::P1440F60,
        "1440p · 60 FPS",
        (2560, 1440),
        60,
        15_000,
    ),
    preset(PresetId::P2160F30, "4K · 30 FPS", (3840, 2160), 30, 18_000),
    preset(PresetId::P2160F60, "4K · 60 FPS", (3840, 2160), 60, 25_000),
];

impl PresetId {
    pub fn preset(self) -> Preset {
        PRESETS[self as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Balanced,
    Motion,
    Clarity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    Auto,
    H264,
    Vp8,
    Vp9,
    Av1,
}

impl Priority {
    pub const ALL: [Self; 3] = [Self::Balanced, Self::Motion, Self::Clarity];
}

/// What a presenter can limit each viewer's picture to, in kbit/s. Only those below what the
/// chosen preset takes anyway make a difference.
pub const CAPS: [u32; 8] = [1_000, 2_500, 4_000, 6_000, 8_000, 12_000, 16_000, 20_000];

/// Bitrate of a film's sound: stereo, and never the first to give way.
pub const SOUND_KBPS: u32 = 192;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualitySettings {
    pub preset_id: PresetId,
    pub priority: Priority,
    pub max_bitrate_kbps: Option<u32>,
    pub codec: Codec,
}

impl Default for QualitySettings {
    fn default() -> Self {
        Self::preset(PresetId::P1080F60)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EncodingPlan {
    pub max_bitrate_bps: u64,
    pub max_framerate: f64,
    pub scale_down_by: f64,
}

impl QualitySettings {
    pub fn preset(preset_id: PresetId) -> Self {
        Self {
            preset_id,
            priority: Priority::Balanced,
            max_bitrate_kbps: None,
            codec: Codec::Auto,
        }
    }

    /// The most that the picture takes for one viewer.
    pub fn max_kbps(&self) -> u32 {
        let most = self.preset_id.preset().max_bitrate_kbps;
        self.max_bitrate_kbps.map_or(most, |cap| cap.min(most))
    }

    /// The most that this many viewers take together, with the sound: each gets a copy.
    pub fn upload_kbps(&self, viewers: u32) -> u32 {
        (self.max_kbps() + SOUND_KBPS) * viewers
    }

    /// What a share to one viewer may use while the call to them struggles, from 0 to 5: the
    /// settings, and kbit/s for its sound. The chosen settings and a lower limit stay what they
    /// are.
    pub fn under_pressure(&self, pressure: usize) -> (Self, u32) {
        const TIERS: [(u32, u32); 4] = [(2_500, 128), (1_300, 96), (650, 80), (250, 64)];
        match pressure.checked_sub(2) {
            None => (*self, SOUND_KBPS),
            Some(tier) => {
                let (picture, sound) = TIERS[tier.min(TIERS.len() - 1)];
                let most = Some(picture.min(self.max_kbps()));
                (
                    Self {
                        max_bitrate_kbps: most,
                        ..*self
                    },
                    sound,
                )
            }
        }
    }

    /// Encoder limits for a source of this size. Sources are scaled down, never up.
    pub fn plan(&self, source_width: u32, source_height: u32) -> EncodingPlan {
        let preset = self.preset_id.preset();
        let scale = (f64::from(source_height) / f64::from(preset.height))
            .max(f64::from(source_width) / f64::from(preset.width))
            .max(1.0);
        EncodingPlan {
            max_bitrate_bps: u64::from(self.max_kbps()) * 1_000,
            max_framerate: f64::from(preset.frame_rate),
            scale_down_by: (scale * 100.0).round() / 100.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_indexed_by_their_id() {
        for preset in PRESETS {
            assert_eq!(preset.id.preset(), preset);
        }
        let json = serde_json::to_value(QualitySettings::default()).expect("serializes");
        assert_eq!(
            json,
            serde_json::json!({
                "presetId": "1080p60", "priority": "balanced", "maxBitrateKbps": null, "codec": "auto"
            })
        );
    }

    #[test]
    fn upload_counts_every_viewer_and_the_sound() {
        let mut settings = QualitySettings::preset(PresetId::P1080F60);
        assert_eq!(settings.upload_kbps(3), 3 * (8_000 + 192));
        settings.max_bitrate_kbps = Some(2_500);
        assert_eq!(settings.upload_kbps(2), 2 * (2_500 + 192));
        // A limit above the preset changes nothing.
        settings.max_bitrate_kbps = Some(20_000);
        assert_eq!(settings.max_kbps(), 8_000);
    }

    #[test]
    fn a_share_makes_room_for_the_call() {
        let settings = QualitySettings::default();
        assert_eq!(settings.under_pressure(0), (settings, 192));
        assert_eq!(settings.under_pressure(1), (settings, 192));
        let kbps = |settings: &QualitySettings, pressure| {
            let (picture, sound) = settings.under_pressure(pressure);
            (picture.max_kbps(), sound)
        };
        assert_eq!(kbps(&settings, 2), (2_500, 128));
        let low = QualitySettings {
            max_bitrate_kbps: Some(700),
            ..settings
        };
        assert_eq!(kbps(&low, 3), (700, 96));
        assert_eq!(kbps(&low, 5), (250, 64));
        assert_eq!(low.under_pressure(0).0, low);
    }

    #[test]
    fn plans_scale_down_only_and_respect_the_lower_cap() {
        let settings = QualitySettings::default();
        assert_eq!(settings.plan(1280, 720).scale_down_by, 1.0);
        assert_eq!(settings.plan(3840, 2160).scale_down_by, 2.0);
        // Tall windows are limited by their height.
        assert_eq!(settings.plan(1000, 2160).scale_down_by, 2.0);
        let capped = QualitySettings {
            max_bitrate_kbps: Some(3_000),
            ..settings
        };
        assert_eq!(capped.plan(1920, 1080).max_bitrate_bps, 3_000_000);
    }
}
