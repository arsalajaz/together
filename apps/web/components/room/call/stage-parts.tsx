"use client";

import { cn } from "@vibe/ui/lib/utils";
import { useRef, type PointerEvent, type ReactNode } from "react";
import { useElementSize } from "@/hooks/use-element-size";
import {
  fillGridSize,
  gridSize,
  itemKey,
  type StageItem,
  type StripPlacement,
} from "@/lib/call-layout";

/**
 * Equal tiles, as large as the area allows (rows are centered, like Meet's tiled layout). With
 * `fill` the tiles cover the whole area, their cameras cropped to fit (`fillGridSize`).
 */
export function TileGrid({
  items,
  fill = false,
  gap = 8,
  renderItem,
}: {
  items: StageItem[];
  fill?: boolean;
  gap?: number;
  renderItem: (item: StageItem) => ReactNode;
}) {
  const { ref, width, height } = useElementSize<HTMLDivElement>();
  const { columns, tileWidth, tileHeight } = (fill ? fillGridSize : gridSize)(
    items.length,
    width,
    height,
    gap,
  );
  const rows: StageItem[][] = [];
  for (let i = 0; i < items.length; i += columns) rows.push(items.slice(i, i + columns));

  return (
    <div
      ref={ref}
      className="flex min-h-0 min-w-0 flex-1 flex-col items-center justify-center overflow-hidden"
      style={{ gap }}
      data-testid="call-grid"
      data-columns={columns}
      data-fill={fill}
    >
      {tileWidth > 0 &&
        rows.map((row) => (
          <div key={row.map(itemKey).join()} className="flex justify-center" style={{ gap }}>
            {row.map((item) => (
              <div
                key={itemKey(item)}
                className="shrink-0"
                style={{ width: tileWidth, height: tileHeight }}
              >
                {renderItem(item)}
              </div>
            ))}
          </div>
        ))}
    </div>
  );
}

/**
 * The smaller tiles beside the main area: a column on the left or right, a row above or below.
 * `floating` over a picture that fills the screen, only the tiles themselves take the pointer.
 */
export function TileStrip({
  items,
  placement,
  size,
  floating = false,
  renderItem,
  footer,
}: {
  items: StageItem[];
  placement: Exclude<StripPlacement, "hidden">;
  /** Width of a column, or height of a row (CSS pixels). */
  size: number;
  floating?: boolean;
  renderItem: (item: StageItem) => ReactNode;
  footer?: ReactNode;
}) {
  const vertical = placement === "left" || placement === "right";
  return (
    <div
      className={cn(
        "flex shrink-0 overflow-auto",
        vertical ? "flex-col" : "flex-row",
        floating && "pointer-events-none",
      )}
      style={vertical ? { width: size } : { height: size }}
      data-testid="call-strip"
      data-placement={placement}
      data-floating={floating}
    >
      {/* Auto margins center the tiles while they fit, and let them scroll when they don't. */}
      <ul className={cn("m-auto flex gap-2", vertical ? "w-full flex-col" : "h-full flex-row")}>
        {items.map((item) => (
          <li
            key={itemKey(item)}
            className={cn(
              "pointer-events-auto aspect-video shrink-0",
              vertical ? "w-full" : "h-full",
              floating && "rounded-xl shadow-xl ring-1 ring-white/15",
            )}
          >
            {renderItem(item)}
          </li>
        ))}
        {footer && (
          <li
            className={cn("pointer-events-auto shrink-0", vertical ? "w-full" : "w-56 self-center")}
          >
            {footer}
          </li>
        )}
      </ul>
    </div>
  );
}

const STEP = 16;

/** Grow and shrink keys for each placement: the arrow points where the divider moves. */
const KEYS: Record<Exclude<StripPlacement, "hidden">, { grow: string; shrink: string }> = {
  right: { grow: "ArrowLeft", shrink: "ArrowRight" },
  left: { grow: "ArrowRight", shrink: "ArrowLeft" },
  top: { grow: "ArrowDown", shrink: "ArrowUp" },
  bottom: { grow: "ArrowUp", shrink: "ArrowDown" },
};

/**
 * Divider between the main area and the strip: drag it (or use the arrow keys) to resize the
 * strip; double-click resets it.
 */
export function StripResizer({
  placement,
  size,
  min,
  max,
  container,
  inset = 0,
  onDrag,
  onCommit,
  onReset,
}: {
  placement: Exclude<StripPlacement, "hidden">;
  size: number;
  min: number;
  max: number;
  /** The element holding the main area and the strip. */
  container: HTMLElement | null;
  /** Space between the container's edge and the strip (CSS pixels). */
  inset?: number;
  onDrag: (size: number | null) => void;
  onCommit: (size: number) => void;
  onReset: () => void;
}) {
  const dragging = useRef(false);
  const vertical = placement === "left" || placement === "right";

  function sizeAt(event: PointerEvent<HTMLDivElement>): number {
    const box = container?.getBoundingClientRect();
    if (!box) return size;
    if (placement === "right") return box.right - inset - event.clientX;
    if (placement === "left") return event.clientX - box.left - inset;
    if (placement === "top") return event.clientY - box.top - inset;
    return box.bottom - inset - event.clientY;
  }

  return (
    <div
      role="separator"
      aria-orientation={vertical ? "vertical" : "horizontal"}
      aria-label="Resize the tile strip"
      aria-valuenow={size}
      aria-valuemin={min}
      aria-valuemax={max}
      tabIndex={0}
      className={cn(
        "group/resizer pointer-events-auto flex shrink-0 touch-none items-center justify-center rounded-full outline-none focus-visible:bg-ring/20",
        vertical ? "w-2 cursor-col-resize" : "h-2 cursor-row-resize",
      )}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.preventDefault();
        event.currentTarget.setPointerCapture(event.pointerId);
        dragging.current = true;
      }}
      onPointerMove={(event) => {
        if (dragging.current) onDrag(sizeAt(event));
      }}
      onPointerUp={(event) => {
        if (!dragging.current) return;
        dragging.current = false;
        onCommit(sizeAt(event));
      }}
      onPointerCancel={() => {
        dragging.current = false;
        onDrag(null);
      }}
      onDoubleClick={onReset}
      onKeyDown={(event) => {
        const keys = KEYS[placement];
        if (event.key === keys.grow) onCommit(size + STEP);
        else if (event.key === keys.shrink) onCommit(size - STEP);
        else return;
        event.preventDefault();
      }}
      data-testid="strip-resizer"
    >
      <span
        className={cn(
          "rounded-full bg-muted-foreground/40 opacity-0 transition-opacity group-hover/resizer:opacity-100 group-focus-visible/resizer:opacity-100 group-active/resizer:opacity-100",
          vertical ? "h-10 w-1" : "h-1 w-10",
        )}
        aria-hidden="true"
      />
    </div>
  );
}

/** Shown while you are the only one in the call. */
export function WaitingNote({ variant }: { variant: "overlay" | "inline" }) {
  return (
    <div
      className={cn(
        "flex flex-col gap-0.5",
        variant === "overlay"
          ? "pointer-events-none absolute top-3 left-1/2 z-10 w-max max-w-[calc(100%-1.5rem)] -translate-x-1/2 rounded-lg bg-black/65 px-3 py-2 text-center text-white backdrop-blur-sm sm:max-w-md"
          : "p-1 text-muted-foreground",
      )}
      role="status"
      data-testid="call-waiting"
    >
      <span className="text-sm">Waiting for others to join the call…</span>
      <span className="text-xs opacity-80">
        Tip: wear headphones, so what you’re watching doesn’t echo through your microphone.
      </span>
    </div>
  );
}
