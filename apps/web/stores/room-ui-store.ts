import { create } from "zustand";

export type RoomDialog = "settings" | "shortcuts" | "invite" | null;
export type SettingsTab = "you" | "room" | "advanced";

interface RoomUiStore {
  /** The room-wide dialog that is open, if any. */
  dialog: RoomDialog;
  settingsTab: SettingsTab;
  /** The people panel: shown or hidden by choice, or null to follow the room (usePeopleOpen). */
  peopleOpen: boolean | null;
  open: (dialog: Exclude<RoomDialog, null>, settingsTab?: SettingsTab) => void;
  close: () => void;
  setSettingsTab: (tab: SettingsTab) => void;
  setPeopleOpen: (open: boolean | null) => void;
}

/** Room dialogs and panels opened from several places (header, dock, shortcuts, invite card). */
export const useRoomUiStore = create<RoomUiStore>((set) => ({
  dialog: null,
  settingsTab: "you",
  peopleOpen: null,
  open: (dialog, settingsTab) =>
    set((s) => ({ dialog, settingsTab: settingsTab ?? s.settingsTab })),
  close: () => set({ dialog: null }),
  setSettingsTab: (settingsTab) => set({ settingsTab }),
  setPeopleOpen: (peopleOpen) => set({ peopleOpen }),
}));
