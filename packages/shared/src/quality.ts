import { z } from "zod";

export const QUALITY_PRESET_IDS = [
  "480p30",
  "720p30",
  "720p60",
  "1080p30",
  "1080p60",
  "1440p30",
  "1440p60",
  "2160p30",
  "2160p60",
] as const;

export type QualityPresetId = (typeof QUALITY_PRESET_IDS)[number];

export interface QualityPreset {
  id: QualityPresetId;
  label: string;
  width: number;
  height: number;
  frameRate: 30 | 60;
  /** Target maximum video bitrate in kbps. A target, not a guarantee. */
  maxBitrateKbps: number;
}

export const QUALITY_PRESETS: readonly QualityPreset[] = [
  {
    id: "480p30",
    label: "480p · 30 FPS",
    width: 854,
    height: 480,
    frameRate: 30,
    maxBitrateKbps: 1_000,
  },
  {
    id: "720p30",
    label: "720p · 30 FPS",
    width: 1280,
    height: 720,
    frameRate: 30,
    maxBitrateKbps: 2_500,
  },
  {
    id: "720p60",
    label: "720p · 60 FPS",
    width: 1280,
    height: 720,
    frameRate: 60,
    maxBitrateKbps: 4_000,
  },
  {
    id: "1080p30",
    label: "1080p · 30 FPS",
    width: 1920,
    height: 1080,
    frameRate: 30,
    maxBitrateKbps: 5_000,
  },
  {
    id: "1080p60",
    label: "1080p · 60 FPS",
    width: 1920,
    height: 1080,
    frameRate: 60,
    maxBitrateKbps: 8_000,
  },
  {
    id: "1440p30",
    label: "1440p · 30 FPS",
    width: 2560,
    height: 1440,
    frameRate: 30,
    maxBitrateKbps: 10_000,
  },
  {
    id: "1440p60",
    label: "1440p · 60 FPS",
    width: 2560,
    height: 1440,
    frameRate: 60,
    maxBitrateKbps: 15_000,
  },
  {
    id: "2160p30",
    label: "4K · 30 FPS",
    width: 3840,
    height: 2160,
    frameRate: 30,
    maxBitrateKbps: 18_000,
  },
  {
    id: "2160p60",
    label: "4K · 60 FPS",
    width: 3840,
    height: 2160,
    frameRate: 60,
    maxBitrateKbps: 25_000,
  },
];

export const DEFAULT_QUALITY_PRESET_ID: QualityPresetId = "1080p60";

export function getQualityPreset(id: QualityPresetId): QualityPreset {
  const preset = QUALITY_PRESETS.find((p) => p.id === id);
  if (!preset) throw new Error(`Unknown quality preset: ${id}`);
  return preset;
}

export const VIDEO_CODECS = ["auto", "h264", "vp8", "vp9", "av1"] as const;
export type VideoCodecPreference = (typeof VIDEO_CODECS)[number];

/** motion → keep frame rate (games, video); clarity → keep resolution (text, slides). */
export const STREAM_PRIORITIES = ["balanced", "motion", "clarity"] as const;
export type StreamPriority = (typeof STREAM_PRIORITIES)[number];

export const qualitySettingsSchema = z.object({
  presetId: z.enum(QUALITY_PRESET_IDS),
  priority: z.enum(STREAM_PRIORITIES),
  /** Optional user cap below the preset bitrate, in kbps. */
  maxBitrateKbps: z.number().int().min(250).max(50_000).nullable(),
  codec: z.enum(VIDEO_CODECS),
});

export type QualitySettings = z.infer<typeof qualitySettingsSchema>;

export const DEFAULT_QUALITY_SETTINGS: QualitySettings = {
  presetId: DEFAULT_QUALITY_PRESET_ID,
  priority: "balanced",
  maxBitrateKbps: null,
  codec: "auto",
};

/** Effective bitrate cap: the lower of the preset target and the user's cap. */
export function effectiveMaxBitrateKbps(settings: QualitySettings): number {
  const preset = getQualityPreset(settings.presetId);
  return settings.maxBitrateKbps == null
    ? preset.maxBitrateKbps
    : Math.min(preset.maxBitrateKbps, settings.maxBitrateKbps);
}
