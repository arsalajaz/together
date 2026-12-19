"use client";

import { PAUSED } from "@vibe/webrtc";
import { PortalContainer } from "@vibe/ui/components/portal-container";
import { cn } from "@vibe/ui/lib/utils";
import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { useMediaQuery } from "@/hooks/use-media-query";
import { resolveCallLayout } from "@/lib/call-layout";
import { enableAutoPopout } from "@/services/call-popout-service";
import { useCallStore } from "@/stores/call-store";
import { useRoomStore } from "@/stores/room-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { CallControls } from "./call-controls";
import { CallPopout } from "./call-popout";
import { PhotoNotice, PhotoTray } from "./photos";
import { ShareAudio } from "./share-audio";
import { StageBody } from "./stage-body";
import { useOverlayControls } from "./use-overlay-controls";
import { CallStageContext, CONTROLS_INSET, useLayoutInput, useStageContent } from "./use-stage";

/**
 * The room's main area while this tab is in the call: people and the room's content arranged
 * by lib/call-layout.ts, with the call's controls. It is also what goes full screen, so the
 * layout (cameras beside a shared screen, a floating self view) stays in full screen. There the
 * controls float over the bottom of the picture, coming up only when wanted (see
 * use-overlay-controls.ts), instead of taking a strip of the screen; and with "Fill the screen"
 * on, a camera shown big covers all of it, without a frame, with the strip floating over it.
 */
export function CallStage({ content, resting = false }: { content: ReactNode; resting?: boolean }) {
  const stageContent = useStageContent();
  const input = useLayoutInput(stageContent !== null);
  const preferredPlacement = usePreferencesStore((s) => s.callStripPlacement);
  const fillScreen = usePreferencesStore((s) => s.callFillScreen);
  const transport = useCallStore((s) => s.transport);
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
  const layout = input ? resolveCallLayout(input) : null;
  const contentShown = layout?.main.kind === "content";
  // Only cameras fill the screen: one shown big, or a grid of them. A shared screen is never
  // cropped, and the watch party's panel isn't a picture: they keep their frame.
  const main = layout?.main;
  const camerasShown =
    main?.kind === "person" ||
    (main?.kind === "grid" && main.items.every((item) => item.kind === "person"));
  const fill = fullscreen && fillScreen && camerasShown;
  const controls = useMemo(
    () => ({ fullscreen, fill, toggleFullscreen }),
    [fullscreen, fill, toggleFullscreen],
  );
  const {
    ref: controlsRef,
    shown: controlsShown,
    inset: controlsInset,
  } = useOverlayControls(stage, fullscreen);

  // Lets the browser open the call's picture-in-picture window when switching tabs.
  useEffect(() => enableAutoPopout(), []);

  if (!input || !layout) return null;

  return (
    <CallStageContext value={controls}>
      {/* In full screen only the stage is visible: its menus and tooltips must render inside it. */}
      <PortalContainer container={fullscreen ? stage : null}>
        <section
          ref={setStage}
          aria-label="Call"
          className={cn(
            "relative flex min-h-80 flex-1 flex-col gap-3",
            fullscreen && (fill ? "bg-black" : "bg-background p-3"),
          )}
          style={{ [CONTROLS_INSET]: `${controlsInset}px` } as CSSProperties}
          data-testid="call-stage"
          data-transport={transport}
          data-fullscreen={fullscreen}
          data-fill={fill}
        >
          <div className="pointer-events-none absolute inset-x-0 top-3 z-20 flex flex-col items-center gap-2 px-3">
            <NetworkNotice />
            <PhotoNotice />
          </div>
          <PhotoTray className="absolute top-3 left-3" />
          <StageBody
            input={input}
            layout={layout}
            placement={placement}
            variant="page"
            content={content}
          />
          {/* The same element in and out of full screen, so the controls keep focus and menus. */}
          <div
            ref={controlsRef}
            className={cn(
              fullscreen
                ? "pointer-events-none absolute inset-x-0 bottom-0 z-30 flex justify-center px-3 transition-opacity duration-200 ease-out hover:opacity-100"
                : "shrink-0",
              fullscreen && !controlsShown && "opacity-0",
            )}
            data-testid="call-controls-overlay"
            data-shown={fullscreen ? controlsShown : undefined}
          >
            <CallControls
              variant="page"
              className={cn(
                fullscreen
                  ? [
                      "mb-3",
                      // Out of sight they ignore taps, so none is pressed by mistake. With a
                      // mouse they stay hoverable: hovering brings them up first.
                      controlsShown
                        ? "pointer-events-auto"
                        : "[@media(hover:hover)]:pointer-events-auto",
                    ]
                  : resting && "opacity-0",
              )}
            />
          </div>
        </section>
      </PortalContainer>
      {stageContent === "viewing" && !contentShown && <ShareAudio />}
      <CallPopout />
    </CallStageContext>
  );
}

function NetworkNotice() {
  const mode = usePreferencesStore((s) => s.callMode);
  const level = useCallStore((s) => Math.max(0, ...s.network.map((n) => n.congestion)));
  const hasVideo = useRoomStore((s) => s.room?.call.members.some((m) => m.video));
  if (mode === "audio" || !hasVideo || !level) return null;
  return (
    <div className="flex justify-center" role="status" data-testid="call-network-notice">
      <span className="rounded-full bg-black/75 px-3 py-1.5 text-center text-xs text-white">
        {level === PAUSED
          ? "Weak connection. Video paused to keep audio clear."
          : "Weak connection. Reducing video quality to keep audio clear."}
      </span>
    </div>
  );
}
