"use client";

import { cn } from "@vibe/ui/lib/utils";
import { Minimize2Icon, VideoIcon } from "lucide-react";
import { useRef, useState, type PointerEvent, type RefObject } from "react";
import { moveCorner, nearestCorner, type Corner } from "@/lib/call-layout";
import { useCallStore } from "@/stores/call-store";
import { useConnectionStore } from "@/stores/connection-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { PersonTile, usePersonName } from "./person-tile";

const CORNER_POSITIONS: Record<Corner, string> = {
  "top-left": "top-3 left-3",
  "top-right": "top-3 right-3",
  "bottom-left": "bottom-3 left-3",
  "bottom-right": "bottom-3 right-3",
};

/** Movement (CSS pixels) that turns a press into a drag rather than a click. */
const DRAG_THRESHOLD = 4;

interface Drag {
  pointerId: number;
  startX: number;
  startY: number;
  tile: DOMRect;
  area: DOMRect;
  dragging: boolean;
}

/**
 * A person floating over the main area, FaceTime style: drag it anywhere and it snaps to the
 * nearest corner (arrow keys move it too), click it to swap with the person shown big, or
 * minimize it to a small label.
 */
export function FloatingTile({
  id,
  areaRef,
  onSwap,
}: {
  id: string;
  /** The area it floats over and snaps within. */
  areaRef: RefObject<HTMLElement | null>;
  onSwap: () => void;
}) {
  const corner = usePreferencesStore((s) => s.callFloatingCorner);
  const updatePrefs = usePreferencesStore((s) => s.update);
  const minimized = useCallStore((s) => s.floatingMinimized);
  const setCall = useCallStore((s) => s.set);
  const self = useConnectionStore((s) => s.participantId) === id;
  const name = usePersonName(id);
  const [offset, setOffset] = useState<{ x: number; y: number } | null>(null);
  const drag = useRef<Drag | null>(null);
  const label = self ? "your video" : name;

  if (minimized) {
    return (
      <button
        type="button"
        className={cn(
          "pointer-events-auto absolute z-10 flex items-center gap-1.5 rounded-full bg-black/70 px-3 py-1.5 text-xs text-white shadow-lg backdrop-blur-sm hover:bg-black/85",
          CORNER_POSITIONS[corner],
        )}
        onClick={() => setCall({ floatingMinimized: false })}
        aria-label={`Show ${label}`}
        data-testid="call-floating"
        data-corner={corner}
        data-minimized="true"
      >
        <VideoIcon className="size-3.5" aria-hidden="true" /> {self ? "You" : name}
      </button>
    );
  }

  /** Offset from the tile's corner position, kept inside the area. */
  function offsetAt(state: Drag, event: PointerEvent<HTMLDivElement>) {
    const { tile, area } = state;
    const x = event.clientX - state.startX;
    const y = event.clientY - state.startY;
    return {
      x: Math.min(area.right - tile.right, Math.max(area.left - tile.left, x)),
      y: Math.min(area.bottom - tile.bottom, Math.max(area.top - tile.top, y)),
    };
  }

  function onPointerDown(event: PointerEvent<HTMLDivElement>) {
    if (event.button !== 0 || (event.target as Element).closest("button")) return;
    const area = areaRef.current?.getBoundingClientRect();
    if (!area) return;
    drag.current = {
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      tile: event.currentTarget.getBoundingClientRect(),
      area,
      dragging: false,
    };
  }

  function onPointerMove(event: PointerEvent<HTMLDivElement>) {
    const state = drag.current;
    if (!state || state.pointerId !== event.pointerId) return;
    if (!state.dragging) {
      const moved = Math.hypot(event.clientX - state.startX, event.clientY - state.startY);
      if (moved < DRAG_THRESHOLD) return;
      // Captured only once it is a drag: a plain click still reaches the tile (swap).
      state.dragging = true;
      event.currentTarget.setPointerCapture(event.pointerId);
    }
    setOffset(offsetAt(state, event));
  }

  function onPointerUp(event: PointerEvent<HTMLDivElement>) {
    const state = drag.current;
    drag.current = null;
    if (!state?.dragging) return;
    const { x, y } = offsetAt(state, event);
    const centerX = state.tile.left + x + state.tile.width / 2 - state.area.left;
    const centerY = state.tile.top + y + state.tile.height / 2 - state.area.top;
    updatePrefs({
      callFloatingCorner: nearestCorner(centerX, centerY, state.area.width, state.area.height),
    });
    setOffset(null);
  }

  return (
    <div
      className={cn(
        "group/floating pointer-events-auto absolute z-10 aspect-video w-[24%] max-w-72 min-w-28 touch-none rounded-lg shadow-xl ring-1 ring-white/15 select-none",
        CORNER_POSITIONS[corner],
        offset ? "cursor-grabbing" : "cursor-grab",
      )}
      style={offset ? { transform: `translate(${offset.x}px, ${offset.y}px)` } : undefined}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={() => {
        drag.current = null;
        setOffset(null);
      }}
      onKeyDown={(event) => {
        const next = moveCorner(corner, event.key);
        if (next === corner) return;
        event.preventDefault();
        updatePrefs({ callFloatingCorner: next });
      }}
      data-testid="call-floating"
      data-corner={corner}
      data-minimized="false"
    >
      <PersonTile
        id={id}
        slot="floating"
        onActivate={onSwap}
        hint="Click to swap · drag to move (arrow keys move it too)"
      />
      <button
        type="button"
        className="absolute top-1 right-1 rounded-full bg-black/60 p-1 text-white opacity-0 transition-opacity group-hover/floating:opacity-100 hover:bg-black/80 focus-visible:opacity-100 [@media(hover:none)]:opacity-100"
        onClick={() => setCall({ floatingMinimized: true })}
        aria-label={`Minimize ${label}`}
        title="Minimize"
        data-testid="floating-minimize"
      >
        <Minimize2Icon className="size-3.5" aria-hidden="true" />
      </button>
    </div>
  );
}
