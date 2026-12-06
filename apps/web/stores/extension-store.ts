import type { ExtensionStatus } from "@together/shared/extension-protocol";
import { create } from "zustand";

interface ExtensionStore {
  /** null until detection finished. */
  installed: boolean | null;
  status: ExtensionStatus | null;
  set: (patch: Partial<Omit<ExtensionStore, "set">>) => void;
}

export const useExtensionStore = create<ExtensionStore>((set) => ({
  installed: null,
  status: null,
  set: (patch) => set(patch),
}));
