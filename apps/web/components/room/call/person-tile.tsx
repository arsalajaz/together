"use client";

import { Button } from "@vibe/ui/components/button";
import { cn } from "@vibe/ui/lib/utils";
import { PAUSED, type CallPeerState } from "@vibe/webrtc";
import { LoaderCircleIcon, MicOffIcon, SparklesIcon } from "lucide-react";
import {
  useContext,
  useEffect,
  useRef,
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
} from "react";
import { Avatar } from "@/components/avatar";
import { cameraEnhancementLabels, useVideoEnhancement } from "@/hooks/use-video-enhancement";
import { observeCallTile } from "@/services/call-service";
import { useCallStore } from "@/stores/call-store";
import { useConnectionStore } from "@/stores/connection-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { Hint, InPopoutContext } from "./hint";
import { ShutterFlash } from "./photos";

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
  labelStyle,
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
  /** Keep the main camera's label and controls clear of floating panels. */
  labelStyle?: CSSProperties;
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
  const videoRef = useRef<HTMLVideoElement>(null);
  const enhance = usePreferencesStore((s) => s.callEnhancement);
  const updatePrefs = usePreferencesStore((s) => s.update);
  const self = id === me;
  const stream = self ? localStream : (peer?.stream ?? null);
  const state: CallPeerState = self ? "connected" : (peer?.state ?? "connecting");
  const showVideo =
    !paused &&
    member?.video &&
    state === "connected" &&
    !!stream &&
    stream.getVideoTracks().length > 0;
  const main = slot === "main";
  const fit = main && !fill ? "contain" : "cover";
  const incoming = !!showVideo && !self && !popout;
  const { canvasRef, mode, visible } = useVideoEnhancement(videoRef, stream, {
    enabled: incoming && enhance,
    profile: main ? "camera" : "secondary-camera",
    fit,
  });
  if (!member) return null;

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
        <TileVideo videoRef={videoRef} stream={stream} mirrored={self} fit={fit} />
      ) : (
        <Avatar name={name} className={AVATAR_SIZES[slot]} />
      )}
      {incoming && enhance && (
        <canvas
          ref={canvasRef}
          aria-hidden="true"
          className={cn(
            "pointer-events-none absolute inset-0 size-full",
            fit === "cover" ? "object-cover" : "object-contain",
            !visible && "invisible",
          )}
          data-testid="enhanced-camera"
          data-mode={mode}
        />
      )}
      <div
        style={labelStyle}
        className={cn(
          "pointer-events-none absolute flex items-center gap-2 text-white",
          main ? "inset-x-3 bottom-3" : "bottom-1.5 left-1.5 max-w-[calc(100%-0.75rem)]",
        )}
      >
        <span
          className={cn(
            "flex min-w-0 items-center gap-1 rounded bg-black/55",
            main ? "px-2 py-1 text-sm" : "px-1.5 py-0.5 text-xs",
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
          {!main && visible && <SparklesIcon className="size-3 shrink-0" aria-label="Enhanced" />}
        </span>
        {incoming && main && (
          <Hint
            label={
              enhance
                ? `Turn off camera enhancement · ${cameraEnhancementLabels[mode]}`
                : "Improve lighting and reduce noise on incoming cameras"
            }
          >
            <Button
              variant="overlay"
              size="sm"
              className={cn(
                "pointer-events-auto bg-black/55 px-3",
                visible && "bg-white text-black hover:bg-white/90",
              )}
              aria-label="Enhance incoming cameras"
              aria-pressed={enhance}
              onClick={() => updatePrefs({ callEnhancement: !enhance })}
              onDoubleClick={(event) => event.stopPropagation()}
              data-testid="call-enhancement-toggle"
            >
              {mode === "starting" ? (
                <LoaderCircleIcon className="animate-spin" />
              ) : (
                <SparklesIcon />
              )}
              {mode === "native" ? "Original" : visible ? "Enhanced" : "Enhance"}
              <span className="sr-only" role="status">
                {cameraEnhancementLabels[mode]}
              </span>
            </Button>
          </Hint>
        )}
      </div>
      {state !== "connected" && (
        <span
          className="pointer-events-none absolute inset-0 flex items-center justify-center gap-1.5 bg-black/50 text-xs text-white"
          role="status"
        >
          {state !== "failed" && <LoaderCircleIcon className="size-3.5 animate-spin" />}
          {PEER_STATE_LABELS[state]}
        </span>
      )}
      {!self && <ShutterFlash id={id} />}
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
  videoRef,
  stream,
  mirrored = false,
  fit,
  testId = "call-video",
}: {
  videoRef?: RefObject<HTMLVideoElement | null>;
  stream: MediaStream | null;
  mirrored?: boolean;
  fit: "cover" | "contain";
  testId?: string;
}) {
  const ownRef = useRef<HTMLVideoElement>(null);
  const ref = videoRef ?? ownRef;
  useEffect(() => {
    const video = ref.current;
    if (video && video.srcObject !== stream) video.srcObject = stream;
  }, [stream, ref]);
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
