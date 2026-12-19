import { DEFAULT_QUALITY_SETTINGS, qualitySettingsSchema } from "@vibe/shared";
import { CALL_MODES } from "@vibe/webrtc";
import { z } from "zod";
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import { CALL_LAYOUTS, CORNERS, SELF_VIEWS, STRIP_PLACEMENTS, STRIP_SIZE } from "@/lib/call-layout";

const preferencesSchema = z.object({
  displayName: z.string().max(32),
  quality: qualitySettingsSchema,
  shareAudio: z.boolean(),
  showDiagnostics: z.boolean(),
  viewerVolume: z.number().min(0).max(1),
  viewerEnhancement: z.boolean(),
  /** Clean up incoming webcams on this device, independently of screen sharing. */
  callEnhancement: z.boolean(),
  /** Join calls with the microphone on. */
  callMicrophone: z.boolean(),
  /** Join calls with the camera on. */
  callCamera: z.boolean(),
  callMode: z.enum(CALL_MODES),
  /** "Reduce background noise": clean the microphone with RNNoise in calls. */
  callNoiseReduction: z.boolean(),
  /** Let others in a call take photos of you with your camera (on by default, as in FaceTime). */
  callAllowPhotos: z.boolean(),
  /** Chosen devices (null: the browser's default). Device ids are specific to this site. */
  microphoneId: z.string().max(256).nullable(),
  cameraId: z.string().max(256).nullable(),
  /** Call stage layout (lib/call-layout.ts). */
  callLayout: z.enum(CALL_LAYOUTS),
  callStripPlacement: z.enum(STRIP_PLACEMENTS),
  callSelfView: z.enum(SELF_VIEWS),
  /** Corner of the floating tile. */
  callFloatingCorner: z.enum(CORNERS),
  /** Strip size in CSS pixels: width beside the main area, height above or below it. */
  callStripWidth: z.number().int().min(STRIP_SIZE.width.min).max(STRIP_SIZE.width.max),
  callStripHeight: z.number().int().min(STRIP_SIZE.height.min).max(STRIP_SIZE.height.max),
  /**
   * "Fill the screen": cameras (the one shown big, or a grid of them) are cropped to fill their
   * area rather than shown whole, and in full screen cover the whole screen with the strip
   * floating over them. Shared screens are never cropped.
   */
  callFillScreen: z.boolean(),
});

export type Preferences = z.infer<typeof preferencesSchema>;

const defaults: Preferences = {
  displayName: "",
  quality: DEFAULT_QUALITY_SETTINGS,
  shareAudio: true,
  showDiagnostics: false,
  viewerVolume: 1,
  viewerEnhancement: false,
  callEnhancement: false,
  callMicrophone: true,
  // Off until chosen: the call lobby shows a preview before anyone sees you.
  callCamera: false,
  callMode: "auto",
  callNoiseReduction: true,
  callAllowPhotos: true,
  microphoneId: null,
  cameraId: null,
  callLayout: "auto",
  callStripPlacement: "right",
  callSelfView: "floating",
  callFloatingCorner: "bottom-right",
  callStripWidth: STRIP_SIZE.width.default,
  callStripHeight: STRIP_SIZE.height.default,
  callFillScreen: true,
};

/** Where preferences were kept before the rename to Vibe: read once, then moved. */
const LEGACY_KEY = "together:preferences";

const storage = {
  getItem: (name: string) => localStorage.getItem(name) ?? localStorage.getItem(LEGACY_KEY),
  setItem: (name: string, value: string) => {
    localStorage.setItem(name, value);
    localStorage.removeItem(LEGACY_KEY);
  },
  removeItem: (name: string) => localStorage.removeItem(name),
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
      name: "vibe:preferences",
      version: 1,
      storage: createJSONStorage(() => storage),
      partialize: ({ update: _update, ...prefs }) => prefs,
      // Ignore corrupted or outdated stored values.
      merge: (persisted, current) => {
        const parsed = preferencesSchema.partial().safeParse(persisted);
        return parsed.success ? { ...current, ...parsed.data } : current;
      },
    },
  ),
);
