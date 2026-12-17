"use client";

import { cn } from "@vibe/ui/lib/utils";
import { PAUSED, type CallPeerState } from "@vibe/webrtc";
import { LoaderCircleIcon, MicOffIcon } from "lucide-react";
import { useContext, useEffect, useRef, type KeyboardEvent, type ReactNode } from "react";
import { Avatar } from "@/components/avatar";
import { observeCallTile } from "@/services/call-service";
import { InPopoutContext } from "./hint";
import { useCallStore } from "@/stores/call-store";
import { useConnectionStore } from "@/stores/connection-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";

export type TileSlot = "main" | "strip" | "grid" | "floating";

const PEER_STATE_LABELS: Record<Exclude<CallPeerState, "connected">, string> = {
  connecting: "Connecting…",
  reconnecting: "Reconnecting…",
  failed: "Can’t connect",
};

const AVATAR_SIZES: Record<TileSlot, string> = {
  main: "size-20 text-2xl sm:size-28 sm:text-3xl",
  grid: "size-14 text-lg sm:size-20 sm:text-2xl",
  strip: "size-9 text-xs sm:size-11 sm:text-sm",
  floating: "size-9 text-xs sm:size-11 sm:text-sm",
};

/** Keyboard focus ring drawn inside the tile, so the strip's scrolling doesn't clip it. */
export const TILE_FOCUS =
  "outline-none focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring";

export function usePersonName(participantId: string): string {
  return useParticipantStore(
    (s) => s.participants.find((p) => p.id === participantId)?.displayName ?? "Someone",
  );
}

export function activateOnKey(event: KeyboardEvent<HTMLElement>, activate: () => void): void {
  if (event.target !== event.currentTarget) return;
  if (event.key !== "Enter" && event.key !== " ") return;
  event.preventDefault();
  activate();
}

/**
 * A call member: camera, or initials while the camera is off, with name, muted icon, a ring
 * while speaking and the connection state. Clickable when `onActivate` is given.
 */
export function PersonTile({
  id,
  slot,
  onActivate,
  hint,
  onDoubleClick,
  fill,
  children,
}: {
  id: string;
  slot: TileSlot;
  /**
   * "Fill the screen": the camera is cropped to fill the tile ("area"), and in full screen
   * goes without rounded corners ("screen", see `CallStageControls.fill`).
   */
  fill?: "area" | "screen";
  onActivate?: () => void;
  /** What clicking does (shown on hover). */
  hint?: string;
  onDoubleClick?: () => void;
  /** Overlays, e.g. the main tile's actions. */
  children?: ReactNode;
}) {
  const me = useConnectionStore((s) => s.participantId);
  const member = useRoomStore((s) => s.room?.call.members.find((m) => m.participantId === id));
  const name = usePersonName(id);
  const peer = useCallStore((s) => s.peers.find((p) => p.participantId === id));
  const localStream = useCallStore((s) => s.localStream);
  const speaking = useCallStore((s) => s.speaking.includes(id));
  const paused = useCallStore(
    (s) => s.network.find((n) => n.participantId === id)?.receiveLevel === PAUSED,
  );
  const ref = useRef<HTMLDivElement>(null);
  const popout = useContext(InPopoutContext);
  const present = !!member;
  useEffect(() => {
    if (id !== me && ref.current)
      return observeCallTile(ref.current, id, slot === "main" && !popout);
  }, [id, me, slot, popout, present]);
  if (!member) return null;

  const self = id === me;
  const stream = self ? localStream : (peer?.stream ?? null);
  const state: CallPeerState = self ? "connected" : (peer?.state ?? "connecting");
  const showVideo =
    !paused &&
    member.video &&
    state === "connected" &&
    !!stream &&
    stream.getVideoTracks().length > 0;
  const main = slot === "main";

  return (
    <div
      ref={ref}
      role={onActivate ? "button" : undefined}
      tabIndex={onActivate ? 0 : undefined}
      onClick={onActivate}
      onKeyDown={onActivate ? (event) => activateOnKey(event, onActivate) : undefined}
      onDoubleClick={onDoubleClick}
      title={hint}
      className={cn(
        "group/tile relative flex size-full items-center justify-center overflow-hidden",
        fill === "screen" ? "rounded-none" : slot === "floating" ? "rounded-lg" : "rounded-xl",
        showVideo ? "bg-black" : "bg-secondary",
        onActivate && "cursor-pointer",
        TILE_FOCUS,
      )}
      data-testid="call-tile"
      data-slot={slot}
      data-participant-name={name}
      data-self={self}
      data-state={state}
      data-via={self ? undefined : peer?.via}
      data-video={showVideo}
      data-muted={!member.audio}
      data-speaking={speaking}
      aria-label={`${name}${self ? " (you)" : ""}${member.audio ? "" : ", muted"}`}
    >
      {showVideo ? (
        <TileVideo
          stream={stream}
          mirrored={self}
          // Shown big, the whole picture unless asked to fill; small tiles are always filled.
          fit={main && !fill ? "contain" : "cover"}
        />
      ) : (
        <Avatar name={name} className={AVATAR_SIZES[slot]} />
      )}
      <span
        className={cn(
          "pointer-events-none absolute flex max-w-[calc(100%-0.75rem)] items-center gap-1 rounded bg-black/55 text-white",
          main ? "bottom-3 left-3 px-2 py-1 text-sm" : "bottom-1.5 left-1.5 px-1.5 py-0.5 text-xs",
        )}
      >
        {!member.audio && (
          <MicOffIcon
            className={cn("shrink-0 text-red-400", main ? "size-3.5" : "size-3")}
            aria-hidden="true"
          />
        )}
        <span className="truncate">
          {name}
          {self && " (you)"}
        </span>
      </span>
      {state !== "connected" && (
        <span
          className="pointer-events-none absolute inset-0 flex items-center justify-center gap-1.5 bg-black/50 text-xs text-white"
          role="status"
        >
          {state !== "failed" && <LoaderCircleIcon className="size-3.5 animate-spin" />}
          {PEER_STATE_LABELS[state]}
        </span>
      )}
      <span
        className={cn(
          "pointer-events-none absolute inset-0 rounded-[inherit] ring-2 ring-inset transition-shadow duration-150",
          speaking ? "ring-success" : "ring-transparent",
        )}
        aria-hidden="true"
      />
      {children}
    </div>
  );
}

/**
 * Video only: call audio plays through <CallAudio>, so voices keep playing whichever tiles
 * are shown.
 */
export function TileVideo({
  stream,
  mirrored = false,
  fit,
  testId = "call-video",
}: {
  stream: MediaStream | null;
  mirrored?: boolean;
  fit: "cover" | "contain";
  testId?: string;
}) {
  const ref = useRef<HTMLVideoElement>(null);
  useEffect(() => {
    const video = ref.current;
    if (video && video.srcObject !== stream) video.srcObject = stream;
  }, [stream]);
  return (
    <video
      ref={ref}
      autoPlay
      playsInline
      muted
      className={cn(
        "pointer-events-none size-full",
        fit === "cover" ? "object-cover" : "object-contain",
        mirrored && "-scale-x-100",
      )}
      data-testid={testId}
      data-fit={fit}
    />
  );
}
