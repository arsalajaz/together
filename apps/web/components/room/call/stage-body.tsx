"use client";

import { Button } from "@vibe/ui/components/button";
import { cn } from "@vibe/ui/lib/utils";
import { MaximizeIcon, MinimizeIcon, PinIcon, PinOffIcon } from "lucide-react";
import { useRef, useState, type CSSProperties, type ReactNode } from "react";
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
import { SnapButton } from "./photos";
import { StripResizer, TileGrid, TileStrip, WaitingNote } from "./stage-parts";
import { CONTROLS_INSET, useCallStage } from "./use-stage";

/** Main area first in the markup; the direction puts the strip on the chosen side. */
const DIRECTIONS: Record<StripPlacement, string> = {
  right: "flex-row",
  left: "flex-row-reverse",
  top: "flex-col-reverse",
  bottom: "flex-col",
  hidden: "flex-row",
};

/** Where the strip floats over the picture when it fills the screen. */
const OVER_SIDES: Record<Exclude<StripPlacement, "hidden">, string> = {
  right: "inset-y-0 right-0 flex-row",
  left: "inset-y-0 left-0 flex-row-reverse",
  top: "inset-x-0 top-0 flex-col-reverse",
  bottom: "inset-x-0 bottom-0 flex-col",
};

/** The floating strip's distance from the screen's edges (p-3), and the resizer's width (w-2). */
const OVER_PADDING = 12;
const RESIZER_SIZE = 8;

const POPOUT_STRIP_HEIGHT = 64;

/** With the strip below, the floating controls cover the strip: the main area is clear of them. */
const CLEAR_OF_CONTROLS = { [CONTROLS_INSET]: "0px" } as CSSProperties;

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
  // The picture-in-picture window keeps its own layout, whatever the page does.
  const fill = page && stage?.fill === true;
  // "Fill the screen" also fills the area with cameras outside full screen: the one shown big,
  // or the grid.
  const fillScreen = usePreferencesStore((s) => s.callFillScreen);
  const floatingCorner = usePreferencesStore((s) => s.callFloatingCorner);
  const setCall = useCallStore((s) => s.set);
  const stripWidth = usePreferencesStore((s) => s.callStripWidth);
  const stripHeight = usePreferencesStore((s) => s.callStripHeight);
  const updatePrefs = usePreferencesStore((s) => s.update);
  const { ref: bodyRef, element: body, width, height } = useElementSize<HTMLDivElement>();
  const floatingAreaRef = useRef<HTMLDivElement>(null);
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
      <PersonTile
        id={item.id}
        slot={slot}
        fill={slot === "grid" && fill ? "screen" : undefined}
        onActivate={() => show(item)}
        hint="Show big"
      >
        {page && slot === "grid" && (
          <div
            className="absolute top-2 right-2 z-10"
            onDoubleClick={(event) => event.stopPropagation()}
          >
            <SnapButton id={item.id} className={ON_HOVER} />
          </div>
        )}
      </PersonTile>
    );
  }

  function renderMain() {
    const main = layout.main;
    switch (main.kind) {
      case "content":
        return (
          <div className="flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto">{content}</div>
        );
      case "grid": {
        // "Fill the screen": a grid of cameras covers its area, edge to edge in full screen. A
        // shared screen in the grid is never cropped, so that grid keeps its 16:9 tiles.
        const cameras = main.items.every((item) => item.kind === "person");
        return (
          <TileGrid
            items={main.items}
            fill={page && fillScreen && cameras}
            gap={fill ? 2 : undefined}
            renderItem={(item) => renderTile(item, "grid")}
          />
        );
      }
      case "empty":
        return <div className="flex-1 rounded-xl bg-secondary/40" />;
      case "person": {
        const isPinned = pinned?.kind === "person" && pinned.id === main.id;
        const fullscreen = page ? stage : null;
        return (
          <PersonTile
            id={main.id}
            slot="main"
            fill={fill ? "screen" : page && fillScreen ? "area" : undefined}
            labelStyle={{
              marginBottom: over && strip === "bottom" ? overExtent : `var(${CONTROLS_INSET}, 0px)`,
              marginLeft: over && strip === "left" ? overExtent : undefined,
              marginRight: over && strip === "right" ? overExtent : undefined,
              justifyContent: floating && floatingCorner === "bottom-left" ? "flex-end" : undefined,
            }}
            onDoubleClick={fullscreen ? () => void fullscreen.toggleFullscreen() : undefined}
          >
            <div
              className="absolute top-2 right-2 z-10 flex gap-1"
              onDoubleClick={(event) => event.stopPropagation()}
            >
              {page && <SnapButton id={main.id} className={ON_HOVER} />}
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
  // Filling the screen, the picture takes all of it and the strip floats over its side.
  const over = fill && strip !== null;
  /** From the screen's edge to the floating strip's inner side. */
  const overExtent = stripSize + RESIZER_SIZE + OVER_PADDING;

  const stripParts = strip && (
    <>
      {page ? (
        <StripResizer
          placement={strip}
          size={stripSize}
          min={STRIP_SIZE[axis].min}
          max={clampStripSize(Number.MAX_SAFE_INTEGER, axis, space)}
          container={body}
          inset={over ? OVER_PADDING : 0}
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
        floating={over}
        renderItem={(item) => renderTile(item, "strip")}
        footer={alone && contentMain ? <WaitingNote variant="inline" /> : undefined}
      />
    </>
  );

  return (
    <div
      ref={bodyRef}
      className={cn(
        "relative flex min-h-0 min-w-0 flex-1",
        DIRECTIONS[(over ? null : strip) ?? "hidden"],
      )}
    >
      <div
        className="relative flex min-h-0 min-w-0 flex-1"
        style={strip === "bottom" ? CLEAR_OF_CONTROLS : undefined}
        data-testid="call-main"
        data-kind={layout.main.kind}
        data-pinned={pinned !== null}
        data-fill={fill}
      >
        {renderMain()}
        {alone && !contentMain && <WaitingNote variant="overlay" />}
        {floating && (
          // Where the floating tile goes: the main area, less a strip floating over its side.
          <div
            ref={floatingAreaRef}
            className="pointer-events-none absolute inset-0"
            style={over && strip ? { [strip]: overExtent } : undefined}
          >
            <FloatingTile
              key={floating}
              id={floating}
              areaRef={floatingAreaRef}
              onSwap={() => show({ kind: "person", id: floating })}
            />
          </div>
        )}
      </div>
      {over && strip ? (
        <div className={cn("pointer-events-none absolute flex p-3", OVER_SIDES[strip])}>
          {stripParts}
        </div>
      ) : (
        stripParts
      )}
    </div>
  );
}
