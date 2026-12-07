import { create } from "zustand";

export type RoomDialog = "settings" | "shortcuts" | null;
export type SettingsTab = "you" | "room" | "advanced";

interface RoomUiStore {
  /** The room-wide dialog that is open, if any. */
  dialog: RoomDialog;
  settingsTab: SettingsTab;
  open: (dialog: Exclude<RoomDialog, null>, settingsTab?: SettingsTab) => void;
  close: () => void;
  setSettingsTab: (tab: SettingsTab) => void;
}

/** Room dialogs opened from several places (the header menu, shortcuts, the invite card). */
export const useRoomUiStore = create<RoomUiStore>((set) => ({
  dialog: null,
  settingsTab: "you",
  open: (dialog, settingsTab) =>
    set((s) => ({ dialog, settingsTab: settingsTab ?? s.settingsTab })),
  close: () => set({ dialog: null }),
  setSettingsTab: (settingsTab) => set({ settingsTab }),
}));
