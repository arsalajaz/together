"use client";

import { PortalContainer } from "@vibe/ui/components/portal-container";
import { cn } from "@vibe/ui/lib/utils";
import { useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import { useMediaQuery } from "@/hooks/use-media-query";
import { resolveCallLayout } from "@/lib/call-layout";
import { enableAutoPopout } from "@/services/call-popout-service";
import { usePreferencesStore } from "@/stores/preferences-store";
import { CallControls } from "./call-controls";
import { CallPopout } from "./call-popout";
import { ShareAudio } from "./share-audio";
import { StageBody } from "./stage-body";
import { CallStageContext, useLayoutInput, useStageContent } from "./use-stage";

/**
 * The room's main area while this tab is in the call: people and the room's content arranged
 * by lib/call-layout.ts, with the call's controls. It is also what goes full screen, so the
 * layout (cameras beside a shared screen, a floating self view) stays in full screen.
 */
export function CallStage({ content, resting = false }: { content: ReactNode; resting?: boolean }) {
  const stageContent = useStageContent();
  const input = useLayoutInput(stageContent !== null);
  const preferredPlacement = usePreferencesStore((s) => s.callStripPlacement);
  // No room for a column of tiles on phones: they go below instead.
  const wide = useMediaQuery("(min-width: 768px)");
  const placement =
    !wide && (preferredPlacement === "left" || preferredPlacement === "right")
      ? "bottom"
      : preferredPlacement;

  const [stage, setStage] = useState<HTMLElement | null>(null);
  const [fullscreen, setFullscreen] = useState(false);
  useEffect(() => {
    if (!stage) return;
    const onChange = () => setFullscreen(document.fullscreenElement === stage);
    document.addEventListener("fullscreenchange", onChange);
    return () => document.removeEventListener("fullscreenchange", onChange);
  }, [stage]);
  const toggleFullscreen = useCallback(async () => {
    try {
      if (document.fullscreenElement) await document.exitFullscreen();
      else await stage?.requestFullscreen();
    } catch {
      // Refused (no user gesture, or not allowed here): nothing changes.
    }
  }, [stage]);
  const controls = useMemo(
    () => ({ fullscreen, toggleFullscreen }),
    [fullscreen, toggleFullscreen],
  );

  // Lets the browser open the call's picture-in-picture window when switching tabs.
  useEffect(() => enableAutoPopout(), []);

  if (!input) return null;
  const layout = resolveCallLayout(input);
  const contentShown = layout.main.kind === "content";

  return (
    <CallStageContext value={controls}>
      {/* In full screen only the stage is visible: its menus and tooltips must render inside it. */}
      <PortalContainer container={fullscreen ? stage : null}>
        <section
          ref={setStage}
          aria-label="Call"
          className={cn("flex min-h-80 flex-1 flex-col gap-3", fullscreen && "bg-background p-3")}
          data-testid="call-stage"
          data-fullscreen={fullscreen}
        >
          <StageBody
            input={input}
            layout={layout}
            placement={placement}
            variant="page"
            content={content}
          />
          <CallControls variant="page" className={cn(resting && "opacity-0")} />
        </section>
      </PortalContainer>
      {stageContent === "viewing" && !contentShown && <ShareAudio />}
      <CallPopout />
    </CallStageContext>
  );
}
