"use client";

import { cn } from "@together/ui/lib/utils";
import { FilmIcon, LoaderCircleIcon, MonitorIcon, PuzzleIcon } from "lucide-react";
import type { ReactNode } from "react";
import { usePlaybackStore, useParticipantStore, useRoomStore } from "@/stores/room-store";
import { useScreenStore } from "@/stores/screen-store";
import { activateOnKey, TILE_FOCUS, TileVideo } from "./person-tile";
import { useStageContent } from "./use-stage";

/**
 * The room's content as a small tile (beside a person shown big, or in the grid): the shared
 * screen's picture, or what the watch party is playing. Clicking it shows it big again.
 * A shared screen's sound keeps playing through <ShareAudio> meanwhile.
 */
export function ContentTile({
  slot,
  onActivate,
}: {
  slot: "strip" | "grid";
  onActivate: () => void;
}) {
  const content = useStageContent();
  const presenterId = useRoomStore((s) => s.room?.screen.presenterId ?? null);
  const presenterName = useParticipantStore(
    (s) => s.participants.find((p) => p.id === presenterId)?.displayName ?? "Someone",
  );
  const remoteStream = useScreenStore((s) => s.remoteStream);
  const localStream = useScreenStore((s) => s.localStream);
  const playback = usePlaybackStore((s) => s.playback);
  if (!content) return null;

  let label: string;
  let icon: ReactNode;
  let body: ReactNode;
  switch (content) {
    case "netflix": {
      label = "Watch party";
      icon = <FilmIcon className="size-3 shrink-0" aria-hidden="true" />;
      const status = playback?.hold ? "Waiting" : playback?.playing ? "Playing" : "Paused";
      body = (
        <span className="flex min-w-0 flex-col items-center gap-0.5 px-3 text-center">
          <span className="line-clamp-2 text-sm font-medium" data-testid="content-title">
            {playback?.mediaId ? (playback.title ?? "Netflix title") : "Nothing selected yet"}
          </span>
          {playback?.mediaId && <span className="text-xs text-white/70">{status}</span>}
        </span>
      );
      break;
    }
    case "presenting":
      label = "Your screen";
      icon = <MonitorIcon className="size-3 shrink-0" aria-hidden="true" />;
      body = localStream ? (
        <TileVideo stream={localStream} fit="contain" testId="content-video" />
      ) : (
        <LoaderCircleIcon className="size-5 animate-spin" aria-label="Starting" />
      );
      break;
    case "viewing":
      label = `${presenterName}’s screen`;
      icon = <MonitorIcon className="size-3 shrink-0" aria-hidden="true" />;
      body = remoteStream ? (
        <TileVideo stream={remoteStream} fit="contain" testId="content-video" />
      ) : (
        <LoaderCircleIcon className="size-5 animate-spin" aria-label="Connecting" />
      );
      break;
    case "extension":
      label = "Your tab (extension)";
      icon = <PuzzleIcon className="size-3 shrink-0" aria-hidden="true" />;
      body = <MonitorIcon className="size-6 text-white/70" aria-hidden="true" />;
      break;
  }

  return (
    <div
      role="button"
      tabIndex={0}
      onClick={onActivate}
      onKeyDown={(event) => activateOnKey(event, onActivate)}
      title="Show big"
      className={cn(
        "relative flex size-full cursor-pointer items-center justify-center overflow-hidden rounded-xl bg-zinc-900 text-white",
        TILE_FOCUS,
      )}
      data-testid="content-tile"
      data-content={content}
      data-slot={slot}
      aria-label={`${label}: show big`}
    >
      {body}
      <span className="pointer-events-none absolute bottom-1.5 left-1.5 flex max-w-[calc(100%-0.75rem)] items-center gap-1 rounded bg-black/55 px-1.5 py-0.5 text-xs">
        {icon}
        <span className="truncate">{label}</span>
      </span>
    </div>
  );
}
