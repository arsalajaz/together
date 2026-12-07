"use client";

import { Button } from "@together/ui/components/button";
import { cn } from "@together/ui/lib/utils";
import { MaximizeIcon, MinimizeIcon, PinIcon, PinOffIcon } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";
import { useElementSize } from "@/hooks/use-element-size";
import {
  clampStripSize,
  isPinValid,
  pinFor,
  STRIP_SIZE,
  type LayoutInput,
  type ResolvedLayout,
  type StageItem,
  type StripPlacement,
} from "@/lib/call-layout";
import { useCallStore } from "@/stores/call-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { ContentTile } from "./content-tile";
import { FloatingTile } from "./floating-tile";
import { Hint } from "./hint";
import { PersonTile } from "./person-tile";
import { StripResizer, TileGrid, TileStrip, WaitingNote } from "./stage-parts";
import { useCallStage } from "./use-stage";

/** Main area first in the markup; the direction puts the strip on the chosen side. */
const DIRECTIONS: Record<StripPlacement, string> = {
  right: "flex-row",
  left: "flex-row-reverse",
  top: "flex-col-reverse",
  bottom: "flex-col",
  hidden: "flex-row",
};

const POPOUT_STRIP_HEIGHT = 64;

/** Visible on hover or keyboard focus, and always on touch screens. */
const ON_HOVER =
  "opacity-0 transition-opacity group-hover/tile:opacity-100 focus-visible:opacity-100 [@media(hover:none)]:opacity-100";

/**
 * The stage's main area, strip and floating tile for a resolved layout. Used by the page
 * (with the room's content and a resizable strip) and by the picture-in-picture window.
 */
export function StageBody({
  input,
  layout,
  placement,
  variant,
  content,
}: {
  input: LayoutInput;
  layout: ResolvedLayout;
  placement: StripPlacement;
  variant: "page" | "popout";
  /** The room's content (shared screen or watch party), when it is the main item. */
  content?: ReactNode;
}) {
  const page = variant === "page";
  const stage = useCallStage();
  const setCall = useCallStore((s) => s.set);
  const stripWidth = usePreferencesStore((s) => s.callStripWidth);
  const stripHeight = usePreferencesStore((s) => s.callStripHeight);
  const updatePrefs = usePreferencesStore((s) => s.update);
  const { ref: bodyRef, element: body, width, height } = useElementSize<HTMLDivElement>();
  const mainRef = useRef<HTMLDivElement>(null);
  const [draft, setDraft] = useState<number | null>(null);

  const vertical = placement === "left" || placement === "right";
  const axis = vertical ? "width" : "height";
  const space = vertical ? width : height;
  const stripSize = page
    ? clampStripSize(draft ?? (vertical ? stripWidth : stripHeight), axis, space)
    : POPOUT_STRIP_HEIGHT;

  const alone = input.members.length <= 1;
  const contentMain = layout.main.kind === "content";
  const pinned = isPinValid(input) ? input.pinned : null;
  const show = (item: StageItem) => setCall({ pinned: pinFor(item, input) });

  function commitStrip(size: number) {
    setDraft(null);
    const clamped = clampStripSize(size, axis, space);
    updatePrefs(vertical ? { callStripWidth: clamped } : { callStripHeight: clamped });
  }

  function renderTile(item: StageItem, slot: "strip" | "grid") {
    return item.kind === "content" ? (
      <ContentTile slot={slot} onActivate={() => show(item)} />
    ) : (
      <PersonTile id={item.id} slot={slot} onActivate={() => show(item)} hint="Show big" />
    );
  }

  function renderMain() {
    const main = layout.main;
    switch (main.kind) {
      case "content":
        return (
          <div className="flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto">{content}</div>
        );
      case "grid":
        return <TileGrid items={main.items} renderItem={(item) => renderTile(item, "grid")} />;
      case "empty":
        return <div className="flex-1 rounded-xl bg-secondary/40" />;
      case "person": {
        const isPinned = pinned?.kind === "person" && pinned.id === main.id;
        const fullscreen = page ? stage : null;
        return (
          <PersonTile
            id={main.id}
            slot="main"
            onDoubleClick={fullscreen ? () => void fullscreen.toggleFullscreen() : undefined}
          >
            <div
              className="absolute top-2 right-2 z-10 flex gap-1"
              onDoubleClick={(event) => event.stopPropagation()}
            >
              {isPinned ? (
                <Hint label="Stop keeping this big">
                  <Button
                    variant="overlay"
                    size="sm"
                    onClick={() => setCall({ pinned: null })}
                    data-testid="tile-unpin"
                  >
                    <PinOffIcon /> Unpin
                  </Button>
                </Hint>
              ) : (
                <Hint label="Keep this big">
                  <Button
                    variant="overlay"
                    size="icon-sm"
                    className={ON_HOVER}
                    aria-label="Pin"
                    onClick={() => setCall({ pinned: main })}
                    data-testid="tile-pin"
                  >
                    <PinIcon />
                  </Button>
                </Hint>
              )}
              {fullscreen && (
                <Hint label={fullscreen.fullscreen ? "Exit full screen" : "Full screen"}>
                  <Button
                    variant="overlay"
                    size="icon-sm"
                    className={ON_HOVER}
                    aria-label={fullscreen.fullscreen ? "Exit full screen" : "Full screen"}
                    aria-pressed={fullscreen.fullscreen}
                    onClick={() => void fullscreen.toggleFullscreen()}
                    data-testid="tile-fullscreen"
                  >
                    {fullscreen.fullscreen ? <MinimizeIcon /> : <MaximizeIcon />}
                  </Button>
                </Hint>
              )}
            </div>
          </PersonTile>
        );
      }
    }
  }

  const strip =
    placement !== "hidden" && (layout.strip.length > 0 || (alone && contentMain))
      ? placement
      : null;
  const floating = layout.floating;

  return (
    <div ref={bodyRef} className={cn("flex min-h-0 min-w-0 flex-1", DIRECTIONS[strip ?? "hidden"])}>
      <div
        ref={mainRef}
        className="relative flex min-h-0 min-w-0 flex-1"
        data-testid="call-main"
        data-kind={layout.main.kind}
        data-pinned={pinned !== null}
      >
        {renderMain()}
        {alone && !contentMain && <WaitingNote variant="overlay" />}
        {floating && (
          <FloatingTile
            key={floating}
            id={floating}
            areaRef={mainRef}
            onSwap={() => show({ kind: "person", id: floating })}
          />
        )}
      </div>
      {strip && (
        <>
          {page ? (
            <StripResizer
              placement={strip}
              size={stripSize}
              min={STRIP_SIZE[axis].min}
              max={clampStripSize(Number.MAX_SAFE_INTEGER, axis, space)}
              container={body}
              onDrag={setDraft}
              onCommit={commitStrip}
              onReset={() => commitStrip(STRIP_SIZE[axis].default)}
            />
          ) : (
            <div className="h-1.5 shrink-0" />
          )}
          <TileStrip
            items={layout.strip}
            placement={strip}
            size={stripSize}
            renderItem={(item) => renderTile(item, "strip")}
            footer={alone && contentMain ? <WaitingNote variant="inline" /> : undefined}
          />
        </>
      )}
    </div>
  );
}
