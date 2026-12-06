"use client";

import { createCommandId, expectedPosition, type PlaybackState } from "@together/shared";
import { sendPlaybackCommand } from "@together/socket-client";
import { Badge } from "@together/ui/components/badge";
import { Button } from "@together/ui/components/button";
import { cn } from "@together/ui/lib/utils";
import {
  CheckCircle2Icon,
  CircleIcon,
  ExternalLinkIcon,
  PauseIcon,
  PlayIcon,
  RefreshCwIcon,
} from "lucide-react";
import type { ReactNode } from "react";
import { toast } from "sonner";
import { useCanControl, useMe, useRoomClient } from "@/hooks/use-room";
import { useExpectedPosition } from "@/hooks/use-server-clock";
import { defaultErrorMessage, errorMessage } from "@/lib/errors";
import { formatDrift, formatTimecode } from "@/lib/format";
import { openNetflix } from "@/services/extension-service";
import { roomActions } from "@/services/room-service";
import { useExtensionStore } from "@/stores/extension-store";
import { useParticipantStore, usePlaybackStore } from "@/stores/room-store";

export function NetflixPanel() {
  const playback = usePlaybackStore((s) => s.playback);
  if (!playback) return null;
  return (
    <div className="mx-auto flex w-full max-w-3xl flex-col gap-4 py-2" data-testid="netflix-panel">
      <NowPlaying playback={playback} />
      <Readiness />
      <SetupChecklist />
      <p className="text-xs text-muted-foreground">
        Everyone watches on their own Netflix account in their own browser tab. Together only keeps
        play, pause and position in sync: it never sees your Netflix login or the video itself.
      </p>
    </div>
  );
}

function NowPlaying({ playback }: { playback: PlaybackState }) {
  const client = useRoomClient();
  const canControl = useCanControl();
  const position = useExpectedPosition(playback);
  const participants = useParticipantStore((s) => s.participants);
  const holders =
    playback.hold?.participantIds.map(
      (id) => participants.find((p) => p.id === id)?.displayName ?? "Someone",
    ) ?? [];
  const watching = participants.filter((p) => p.playback.available);
  const ready = watching.filter((p) => p.playback.ready && !p.playback.buffering);

  async function command(type: "play" | "pause") {
    const outcome = await sendPlaybackCommand(client, {
      type,
      commandId: createCommandId(),
      baseRevision: playback.revision,
      positionSeconds: expectedPosition(playback, client.serverNow()),
    });
    if (!outcome.ok && outcome.code !== "STALE_REVISION")
      toast.error(defaultErrorMessage(outcome.code));
  }

  async function resync() {
    try {
      await roomActions.resyncEveryone(client);
      toast.success("Asked everyone to resync");
    } catch (error) {
      toast.error(errorMessage(error));
    }
  }

  const status = playback.hold ? "waiting" : playback.playing ? "playing" : "paused";

  return (
    <section
      className="flex flex-col gap-4 rounded-xl border bg-card p-5"
      aria-labelledby="now-playing-heading"
    >
      <div className="flex items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1">
          <span className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
            Now playing
          </span>
          <h2
            id="now-playing-heading"
            className="truncate text-lg font-semibold"
            data-testid="netflix-title"
          >
            {playback.mediaId ? (playback.title ?? "Netflix title") : "Nothing selected yet"}
          </h2>
          {!playback.mediaId && (
            <p className="text-sm text-muted-foreground">
              Open a title on Netflix with the extension installed, and the room follows it.
            </p>
          )}
        </div>
        <Badge
          variant={
            status === "playing" ? "success" : status === "waiting" ? "warning" : "secondary"
          }
          data-testid="netflix-status"
        >
          {status === "playing" ? "Playing" : status === "waiting" ? "Waiting" : "Paused"}
        </Badge>
      </div>

      {playback.mediaId && (
        <div className="flex flex-wrap items-center gap-3">
          <span className="font-mono text-2xl tabular-nums" data-testid="netflix-position">
            {formatTimecode(position)}
          </span>
          {playback.playbackRate !== 1 && <Badge variant="outline">{playback.playbackRate}×</Badge>}
          {holders.length > 0 && (
            <span className="text-sm text-muted-foreground">
              Waiting for {holders.join(", ")} to finish buffering…
            </span>
          )}
        </div>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <Button onClick={() => void openNetflix(playback.mediaUrl)} data-testid="open-netflix">
          <ExternalLinkIcon /> {playback.mediaUrl ? "Open on Netflix" : "Open Netflix"}
        </Button>
        {playback.mediaId && canControl && (
          <>
            {playback.playing ? (
              <Button
                variant="secondary"
                onClick={() => void command("pause")}
                data-testid="netflix-pause"
              >
                <PauseIcon /> Pause for everyone
              </Button>
            ) : (
              <Button
                variant="secondary"
                onClick={() => void command("play")}
                data-testid="netflix-play"
              >
                <PlayIcon /> Play for everyone
              </Button>
            )}
            <Button variant="ghost" onClick={() => void resync()} data-testid="netflix-resync">
              <RefreshCwIcon /> Resync everyone
            </Button>
          </>
        )}
        {watching.length > 0 && (
          <span className="ml-auto text-sm text-muted-foreground" data-testid="netflix-ready-count">
            {ready.length} of {watching.length} ready
          </span>
        )}
      </div>
    </section>
  );
}

/** Each participant's player state (also shown in the side panel, which is hidden on phones). */
function Readiness() {
  const participants = useParticipantStore((s) => s.participants);
  return (
    <section
      className="flex flex-col gap-2 rounded-xl border p-5"
      aria-labelledby="readiness-heading"
    >
      <h3 id="readiness-heading" className="text-sm font-semibold">
        Everyone
      </h3>
      <ul className="flex flex-col gap-1.5" data-testid="netflix-readiness">
        {participants.map((p) => {
          const pb = p.playback;
          const label =
            p.status !== "connected"
              ? "Reconnecting…"
              : !pb.available
                ? "Netflix not open"
                : pb.buffering
                  ? "Buffering"
                  : pb.ready
                    ? `Ready${pb.driftMs !== null ? ` · ${formatDrift(pb.driftMs)}` : ""}`
                    : "Loading…";
          return (
            <li key={p.id} className="flex items-center justify-between gap-3 text-sm">
              <span className="truncate">{p.displayName}</span>
              <span
                className={cn(
                  "shrink-0 text-xs tabular-nums",
                  pb.buffering
                    ? "text-warning"
                    : pb.ready
                      ? "text-success"
                      : "text-muted-foreground",
                )}
              >
                {label}
              </span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

function SetupChecklist() {
  const me = useMe();
  const installed = useExtensionStore((s) => s.installed);
  const extensionStatus = useExtensionStore((s) => s.status);
  const extensionConnected = me?.clients.includes("extension") ?? false;
  const netflixOpen = me?.playback.available ?? false;
  const ready = me?.playback.ready ?? false;

  return (
    <section
      className="flex flex-col gap-3 rounded-xl border p-5"
      aria-labelledby="setup-heading"
      data-testid="netflix-setup"
    >
      <h3 id="setup-heading" className="text-sm font-semibold">
        Your setup
      </h3>
      <ol className="flex flex-col gap-2.5">
        <Step
          done={installed === true}
          label="Install the Together extension"
          testId="step-extension"
        >
          {installed === false && (
            <>
              Netflix Party needs the Chrome extension. Load it from the project’s extension build
              (see the setup guide), then reload this page.
            </>
          )}
        </Step>
        <Step
          done={extensionConnected}
          label="Extension connected to this room"
          testId="step-connected"
        >
          {installed && !extensionConnected && (
            <>
              {extensionStatus?.connection === "error"
                ? "The extension couldn’t connect. Open its popup for details."
                : "The extension joins as you automatically. If this doesn’t turn green, open the extension popup."}
            </>
          )}
        </Step>
        <Step done={netflixOpen} label="Netflix open in a tab" testId="step-netflix">
          {extensionConnected &&
            !netflixOpen &&
            "Open Netflix and start a title, using your own account."}
        </Step>
        <Step done={ready} label="Player ready and in sync" testId="step-ready">
          {netflixOpen && !ready && "Waiting for the Netflix player to load…"}
        </Step>
      </ol>
    </section>
  );
}

function Step({
  done,
  label,
  children,
  testId,
}: {
  done: boolean;
  label: string;
  children?: ReactNode;
  testId: string;
}) {
  return (
    <li className="flex gap-3" data-testid={testId} data-done={done}>
      {done ? (
        <CheckCircle2Icon className="mt-0.5 size-4 shrink-0 text-success" />
      ) : (
        <CircleIcon className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
      )}
      <div className="flex flex-col gap-0.5">
        <span className={cn("text-sm", done ? "text-foreground" : "font-medium")}>{label}</span>
        {children && <span className="text-xs text-muted-foreground">{children}</span>}
      </div>
    </li>
  );
}
