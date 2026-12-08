"use client";

import { createCommandId, expectedPosition } from "@vibe/shared";
import { sendPlaybackCommand } from "@vibe/socket-client";
import { Button } from "@vibe/ui/components/button";
import { Tooltip } from "@vibe/ui/components/tooltip";
import { cn } from "@vibe/ui/lib/utils";
import {
  LoaderCircleIcon,
  MicIcon,
  PauseIcon,
  PhoneIcon,
  PlayIcon,
  RotateCcwIcon,
  RotateCwIcon,
  VideoIcon,
} from "lucide-react";
import type { ReactNode } from "react";
import { toast } from "sonner";
import { useShallow } from "zustand/react/shallow";
import { useCanControl, useRoomClient } from "@/hooks/use-room";
import { defaultErrorMessage } from "@/lib/errors";
import { joinNames } from "@/lib/format";
import { useCallStore } from "@/stores/call-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useParticipantStore, usePlaybackStore, useRoomStore } from "@/stores/room-store";
import { PeopleButton } from "./people-panel";

const SKIP_SECONDS = 10;

/** The pill the dock's controls sit in. The call's own controls use it too. */
export function DockShell({
  children,
  className,
  label,
  testId,
}: {
  children: ReactNode;
  className?: string;
  label: string;
  testId?: string;
}) {
  return (
    <div
      role="toolbar"
      aria-label={label}
      className={cn(
        "glass mx-auto flex w-fit max-w-full items-center gap-1 rounded-full p-1.5 transition-opacity duration-300 ease-out focus-within:opacity-100 hover:opacity-100",
        className,
      )}
      data-testid={testId}
    >
      {children}
    </div>
  );
}

export function DockDivider() {
  return <span className="mx-1 h-6 w-px shrink-0 bg-foreground/10" aria-hidden="true" />;
}

/**
 * The room's floating controls while not in the call: people, the microphone and camera to start
 * (or join) a call, and play, pause and skip for everyone in Netflix mode.
 */
export function RoomDock({ className }: { className?: string }) {
  return (
    <div className="pointer-events-none absolute inset-x-0 bottom-4 z-30 flex justify-center px-3 sm:bottom-5">
      <DockShell
        label="Room controls"
        className={cn("pointer-events-auto", className)}
        testId="room-dock"
      >
        <PeopleButton variant="dock" />
        <CallStarter />
        <NetflixPlayback />
      </DockShell>
    </div>
  );
}

/**
 * Starting a call is as simple as turning on the microphone or camera; with a call going on, one
 * clear "Join Sarah". Both open the call lobby first.
 */
function CallStarter() {
  const joining = useCallStore((s) => s.joining);
  const set = useCallStore((s) => s.set);
  const updatePrefs = usePreferencesStore((s) => s.update);
  const memberIds = useRoomStore(
    useShallow((s) => s.room?.call.members.map((m) => m.participantId) ?? []),
  );
  const memberNames = useParticipantStore(
    useShallow((s) =>
      memberIds.map((id) => s.participants.find((p) => p.id === id)?.displayName ?? "Someone"),
    ),
  );
  const openLobby = () => set({ lobbyOpen: true });

  if (memberNames.length > 0) {
    const who = memberNames.length <= 2 ? joinNames(memberNames) : "the call";
    return (
      <Tooltip
        content={`${joinNames(memberNames, 3)} ${memberNames.length === 1 ? "is" : "are"} talking`}
      >
        <Button
          className="h-11 px-5"
          disabled={joining}
          onClick={openLobby}
          aria-label={`Join ${who}`}
          data-testid="join-call"
          data-active="true"
        >
          {joining ? <LoaderCircleIcon className="animate-spin" /> : <PhoneIcon />}
          <span className="max-w-40 truncate">Join {who}</span>
        </Button>
      </Tooltip>
    );
  }

  return (
    <>
      <Tooltip content="Start a call">
        <Button
          variant="secondary"
          size="icon-lg"
          disabled={joining}
          onClick={openLobby}
          aria-label="Start a call"
          data-testid="join-call"
          data-active="false"
        >
          {joining ? <LoaderCircleIcon className="animate-spin" /> : <MicIcon />}
        </Button>
      </Tooltip>
      <Tooltip content="Start a video call">
        <Button
          variant="secondary"
          size="icon-lg"
          disabled={joining}
          onClick={() => {
            updatePrefs({ callCamera: true });
            openLobby();
          }}
          aria-label="Start a video call"
          data-testid="join-call-video"
        >
          <VideoIcon />
        </Button>
      </Tooltip>
    </>
  );
}

/** Back 10 seconds, play or pause, forward 10 seconds: for the whole room. */
function NetflixPlayback() {
  const client = useRoomClient();
  const mode = useRoomStore((s) => s.room?.mode);
  const playback = usePlaybackStore((s) => s.playback);
  const canControl = useCanControl();
  if (mode !== "netflix" || !playback?.mediaId || !canControl) return null;

  async function send(type: "play" | "pause" | "seek", offsetSeconds = 0) {
    if (!playback) return;
    const now = expectedPosition(playback, client.serverNow());
    const outcome = await sendPlaybackCommand(client, {
      type,
      commandId: createCommandId(),
      baseRevision: playback.revision,
      positionSeconds: Math.max(0, now + offsetSeconds),
    });
    if (!outcome.ok && outcome.code !== "STALE_REVISION")
      toast.error(defaultErrorMessage(outcome.code));
  }

  return (
    <>
      <DockDivider />
      <SkipButton direction="back" onClick={() => void send("seek", -SKIP_SECONDS)} />
      <Tooltip content={playback.playing ? "Pause for everyone" : "Play for everyone"}>
        <Button
          size="icon-lg"
          aria-label={playback.playing ? "Pause for everyone" : "Play for everyone"}
          onClick={() => void send(playback.playing ? "pause" : "play")}
          data-testid="dock-play-pause"
        >
          {playback.playing ? (
            <PauseIcon className="fill-current" />
          ) : (
            <PlayIcon className="fill-current" />
          )}
        </Button>
      </Tooltip>
      <SkipButton direction="forward" onClick={() => void send("seek", SKIP_SECONDS)} />
    </>
  );
}

function SkipButton({
  direction,
  onClick,
}: {
  direction: "back" | "forward";
  onClick: () => void;
}) {
  const label =
    direction === "back" ? `Back ${SKIP_SECONDS} seconds` : `Forward ${SKIP_SECONDS} seconds`;
  const Icon = direction === "back" ? RotateCcwIcon : RotateCwIcon;
  return (
    <Tooltip content={label}>
      <Button
        variant="ghost"
        size="icon-lg"
        className="relative"
        aria-label={label}
        onClick={onClick}
        data-testid={direction === "back" ? "dock-back" : "dock-forward"}
      >
        <Icon className="size-6" strokeWidth={1.75} />
        <span
          className="absolute inset-0 flex items-center justify-center pt-px text-[8px] font-bold tabular-nums"
          aria-hidden="true"
        >
          {SKIP_SECONDS}
        </span>
      </Button>
    </Tooltip>
  );
}
