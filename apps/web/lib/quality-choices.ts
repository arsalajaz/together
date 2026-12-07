import { DEFAULT_QUALITY_SETTINGS, type QualitySettings } from "@together/shared";

export type QualityChoiceId = "saver" | "sharp" | "best";

export interface QualityChoice {
  id: QualityChoiceId;
  label: string;
  hint: string;
  settings: QualitySettings;
}

/**
 * The three choices shown by default. Each is a complete set of quality settings; anything
 * else (a codec, a bitrate cap, another resolution) is "custom" and lives under More options.
 */
export const QUALITY_CHOICES: readonly QualityChoice[] = [
  {
    id: "saver",
    label: "Data saver",
    hint: "Easy on slower internet",
    settings: { ...DEFAULT_QUALITY_SETTINGS, presetId: "720p30" },
  },
  {
    id: "sharp",
    label: "Sharp",
    hint: "Recommended for most things",
    settings: DEFAULT_QUALITY_SETTINGS,
  },
  {
    id: "best",
    label: "Best",
    hint: "For fast internet and big screens",
    settings: { ...DEFAULT_QUALITY_SETTINGS, presetId: "1440p60" },
  },
];

/** The simple choice these settings are exactly, or null when they are custom. */
export function matchQualityChoice(settings: QualitySettings): QualityChoiceId | null {
  const match = QUALITY_CHOICES.find(
    ({ settings: s }) =>
      s.presetId === settings.presetId &&
      s.priority === settings.priority &&
      s.maxBitrateKbps === settings.maxBitrateKbps &&
      s.codec === settings.codec,
  );
  return match?.id ?? null;
}
