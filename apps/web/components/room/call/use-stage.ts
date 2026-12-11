"use client";

import { createContext, useContext } from "react";
import { useShallow } from "zustand/react/shallow";
import { stageContentOf, type LayoutInput, type StageContent } from "@/lib/call-layout";
import { useCallStore } from "@/stores/call-store";
import { useConnectionStore } from "@/stores/connection-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useRoomStore } from "@/stores/room-store";
import { useScreenStore } from "@/stores/screen-store";

/** What the room shows besides the call's people (see `stageContentOf`). */
export function useStageContent(): StageContent {
  const mode = useRoomStore((s) => s.room?.mode ?? "screen");
  const screen = useRoomStore((s) => s.room?.screen ?? null);
  const me = useConnectionStore((s) => s.participantId);
  const presentingHere = useScreenStore((s) => s.presenting || s.starting);
  return stageContentOf({ mode, screen, me, presentingHere });
}

/** Everything the layout depends on, or null before this participant is known. */
export function useLayoutInput(contentLive: boolean): LayoutInput | null {
  const me = useConnectionStore((s) => s.participantId);
  const members = useRoomStore(
    useShallow((s) => s.room?.call.members.map((m) => m.participantId) ?? []),
  );
  const layout = usePreferencesStore((s) => s.callLayout);
  const selfView = usePreferencesStore((s) => s.callSelfView);
  const pinned = useCallStore((s) => s.pinned);
  const activeSpeaker = useCallStore((s) => s.activeSpeaker);
  if (!me) return null;
  return { me, members, contentLive, layout, pinned, selfView, activeSpeaker };
}

/**
 * CSS custom property on the call stage: how much of its bottom the floating controls cover
 * while shown in full screen (0px otherwise). Content with its own controls along its bottom
 * edge keeps them above it.
 */
export const CONTROLS_INSET = "--call-controls-inset";

export interface CallStageControls {
  /** The call stage fills the screen. */
  fullscreen: boolean;
  /**
   * In full screen with "Fill the screen" on, the cameras (one shown big, or a grid of them)
   * cover the whole screen, without a frame, and the strip floats over them. A shared screen
   * keeps its frame.
   */
  fill: boolean;
  toggleFullscreen: () => Promise<void>;
}

/**
 * Provided by the call stage. Content inside it (the shared screen's viewer) puts the whole
 * stage in full screen instead of itself, so the cameras stay where the layout puts them.
 */
export const CallStageContext = createContext<CallStageControls | null>(null);

export function useCallStage(): CallStageControls | null {
  return useContext(CallStageContext);
}
