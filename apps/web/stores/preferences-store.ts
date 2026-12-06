import { DEFAULT_QUALITY_SETTINGS, qualitySettingsSchema } from "@together/shared";
import { z } from "zod";
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";

const preferencesSchema = z.object({
  displayName: z.string().max(32),
  quality: qualitySettingsSchema,
  shareAudio: z.boolean(),
  showDiagnostics: z.boolean(),
  viewerVolume: z.number().min(0).max(1),
});

export type Preferences = z.infer<typeof preferencesSchema>;

const defaults: Preferences = {
  displayName: "",
  quality: DEFAULT_QUALITY_SETTINGS,
  shareAudio: true,
  showDiagnostics: false,
  viewerVolume: 1,
};

interface PreferencesStore extends Preferences {
  update: (patch: Partial<Preferences>) => void;
}

/** Non-sensitive user preferences, persisted in localStorage. Theme is handled by next-themes. */
export const usePreferencesStore = create<PreferencesStore>()(
  persist(
    (set) => ({
      ...defaults,
      update: (patch) => set(patch),
    }),
    {
      name: "together:preferences",
      version: 1,
      storage: createJSONStorage(() => localStorage),
      partialize: ({ update: _update, ...prefs }) => prefs,
      // Ignore corrupted or outdated stored values.
      merge: (persisted, current) => {
        const parsed = preferencesSchema.partial().safeParse(persisted);
        return parsed.success ? { ...current, ...parsed.data } : current;
      },
    },
  ),
);
