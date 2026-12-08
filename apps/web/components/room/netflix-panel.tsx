"use client";

import { createCommandId, expectedPosition, type PlaybackState } from "@vibe/shared";
import { sendPlaybackCommand } from "@vibe/socket-client";
import { Badge } from "@vibe/ui/components/badge";
import { Button } from "@vibe/ui/components/button";
import { cn } from "@vibe/ui/lib/utils";
import {
  ArrowRightIcon,
  CheckCircle2Icon,
  ChevronDownIcon,
  ExternalLinkIcon,
  PauseIcon,
  PlayIcon,
  RefreshCwIcon,
} from "lucide-react";
import Link from "next/link";
import type { ReactNode } from "react";
import { toast } from "sonner";
import { Avatar } from "@/components/avatar";
import { useAlone, useCanControl, useMe, useRoomClient } from "@/hooks/use-room";
import { useExpectedPosition } from "@/hooks/use-server-clock";
import { defaultErrorMessage, errorMessage } from "@/lib/errors";
import { formatDrift, formatTimecode } from "@/lib/format";
import { openNetflix } from "@/services/extension-service";
import { roomActions } from "@/services/room-service";
import { useExtensionStore } from "@/stores/extension-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useParticipantStore, usePlaybackStore } from "@/stores/room-store";
import { InviteCard } from "./invite-card";
import { useModeChange } from "./mode-switch";
import { IN_SYNC_MS } from "./participant-list";
import { Greeting } from "./share-picker";

export function NetflixPanel() {
  const playback = usePlaybackStore((s) => s.playback);
  const ready = useMe()?.playback.ready ?? false;
  const alone = useAlone();
  const canControl = useCanControl();
  const { changeMode, dialog } = useModeChange();
  if (!playback) return null;
  return (
    <div
      className="mx-auto flex w-full max-w-3xl flex-1 flex-col justify-end gap-4 pt-[18dvh] sm:pt-[26dvh]"
      data-testid="netflix-panel"
    >
      <div className="flex flex-col items-center gap-5 pb-2 text-center">
        <Greeting
          title="Netflix night."
          text="Everyone watches on their own account. Vibe keeps play, pause and skipping in step."
        />
        {alone && <InviteCard />}
      </div>
      {/* Until this person is set up, getting set up comes first. */}
      {!ready && <SetupChecklist ready={false} />}
      <NowPlaying playback={playback} />
      <Readiness />
      {ready && <SetupChecklist ready />}
      <p className="text-center text-sm text-muted-foreground">
        Vibe never sees your Netflix login or the video.
        {canControl && (
          <>
            {" "}
            <Button
              variant="link"
              className="h-auto p-0"
              onClick={() => changeMode("screen")}
              data-testid="switch-to-screen"
            >
              Share your screen instead
            </Button>
          </>
        )}
      </p>
      {dialog}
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
      toast.success("Bringing everyone back in step");
    } catch (error) {
      toast.error(errorMessage(error));
    }
  }

  const status = playback.hold ? "waiting" : playback.playing ? "playing" : "paused";

  return (
    <section
      className="glass relative flex flex-col gap-5 overflow-hidden rounded-3xl p-5 sm:p-6"
      aria-labelledby="now-playing-heading"
    >
      <div className="relative flex items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1">
          <span className="text-xs font-semibold text-muted-foreground">Now playing</span>
          <h2
            id="now-playing-heading"
            className="truncate font-display text-2xl font-bold"
            data-testid="netflix-title"
          >
            {playback.mediaId ? (playback.title ?? "Something on Netflix") : "Nothing picked yet"}
          </h2>
          {!playback.mediaId && (
            <p className="text-muted-foreground">
              Open Netflix and start something. The whole room follows along.
            </p>
          )}
        </div>
        {playback.mediaId && (
          <Badge
            variant={
              status === "playing" ? "success" : status === "waiting" ? "warning" : "secondary"
            }
            data-testid="netflix-status"
          >
            {status === "playing" ? "Playing" : status === "waiting" ? "Waiting" : "Paused"}
          </Badge>
        )}
      </div>

      {playback.mediaId && (
        <div className="relative flex flex-wrap items-center gap-3">
          <span className="font-mono text-3xl tabular-nums" data-testid="netflix-position">
            {formatTimecode(position)}
          </span>
          {playback.playbackRate !== 1 && <Badge variant="outline">{playback.playbackRate}×</Badge>}
          {holders.length > 0 && (
            <span className="text-sm text-muted-foreground">
              Waiting for {holders.join(", ")} to catch up…
            </span>
          )}
        </div>
      )}

      <div className="relative flex flex-wrap items-center gap-2">
        <Button onClick={() => void openNetflix(playback.mediaUrl)} data-testid="open-netflix">
          <ExternalLinkIcon /> {playback.mediaUrl ? "Open it on Netflix" : "Open Netflix"}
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
              <RefreshCwIcon /> Get everyone in step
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
  const details = usePreferencesStore((s) => s.showDiagnostics);
  return (
    <section
      className="glass flex flex-col gap-3 rounded-2xl p-5"
      aria-labelledby="readiness-heading"
    >
      <h3 id="readiness-heading" className="text-sm font-semibold">
        Who’s ready
      </h3>
      <ul className="flex flex-col gap-2" data-testid="netflix-readiness">
        {participants.map((p) => {
          const pb = p.playback;
          const behind = pb.driftMs !== null && Math.abs(pb.driftMs) > IN_SYNC_MS;
          const label =
            p.status !== "connected"
              ? "Reconnecting…"
              : !pb.available
                ? "Hasn’t opened Netflix yet"
                : pb.buffering
                  ? "Loading video…"
                  : pb.ready
                    ? `${behind ? "Catching up" : "In sync"}${details && pb.driftMs !== null ? ` · ${formatDrift(pb.driftMs)}` : ""}`
                    : "Getting ready…";
          return (
            <li key={p.id} className="flex items-center justify-between gap-3 text-sm">
              <span className="flex min-w-0 items-center gap-2">
                <Avatar name={p.displayName} className="size-6 text-[10px]" />
                <span className="truncate">{p.displayName}</span>
              </span>
              <span
                className={cn(
                  "shrink-0 text-xs tabular-nums",
                  pb.buffering || (pb.ready && behind)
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

/** This person's steps to join in. Collapsed to one line once they're done. */
function SetupChecklist({ ready }: { ready: boolean }) {
  const me = useMe();
  const installed = useExtensionStore((s) => s.installed);
  const extensionStatus = useExtensionStore((s) => s.status);
  const extensionConnected = me?.clients.includes("extension") ?? false;
  const netflixOpen = me?.playback.available ?? false;

  const steps = (
    <ol className="flex flex-col gap-3">
      <Step done={installed === true} label="Get the Vibe extension" testId="step-extension">
        {installed === false && (
          <>
            Watching Netflix together needs a small Chrome extension.{" "}
            <Link
              href="/extension"
              className="inline-flex items-center gap-0.5 font-medium text-primary underline-offset-4 hover:underline"
            >
              How to get it <ArrowRightIcon className="size-3" />
            </Link>{" "}
            Reload this page once it’s installed.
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
              ? "The extension couldn’t connect. Click its button in the browser toolbar to see why."
              : "This happens by itself in a moment. If it doesn’t turn green, click the extension’s button in the toolbar."}
          </>
        )}
      </Step>
      <Step done={netflixOpen} label="Netflix open in a tab" testId="step-netflix">
        {extensionConnected &&
          !netflixOpen &&
          "Open Netflix with your own account and pick something to watch."}
      </Step>
      <Step done={ready} label="Ready to watch together" testId="step-ready">
        {netflixOpen && !ready && "Waiting for Netflix’s player to load…"}
      </Step>
    </ol>
  );

  if (ready) {
    return (
      <details className="glass group rounded-2xl p-4" data-testid="netflix-setup">
        <summary className="flex cursor-pointer list-none items-center justify-between gap-2 text-sm font-medium [&::-webkit-details-marker]:hidden">
          <span className="flex items-center gap-2 text-success">
            <CheckCircle2Icon className="size-4" aria-hidden="true" /> You’re all set
          </span>
          <ChevronDownIcon
            className="size-4 text-muted-foreground transition-transform group-open:rotate-180"
            aria-hidden="true"
          />
        </summary>
        <div className="pt-4">{steps}</div>
      </details>
    );
  }
  return (
    <section
      className="glass flex flex-col gap-4 rounded-3xl p-5 ring-2 ring-primary/25 sm:p-6"
      aria-labelledby="setup-heading"
      data-testid="netflix-setup"
    >
      <div className="flex flex-col gap-1">
        <h2 id="setup-heading" className="font-display text-xl font-bold">
          Get set up for Netflix
        </h2>
        <p className="text-sm text-muted-foreground">
          A few quick steps, and you’ll be watching in step with everyone.
        </p>
      </div>
      {steps}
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
        <CheckCircle2Icon className="mt-0.5 size-5 shrink-0 text-success" aria-label="Done" />
      ) : (
        <span
          className="mt-0.5 size-5 shrink-0 rounded-full border-2 border-muted-foreground/40"
          aria-label="Not done yet"
        />
      )}
      <div className="flex flex-col gap-0.5">
        <span className={cn("text-sm", done ? "text-muted-foreground" : "font-medium")}>
          {label}
        </span>
        {children && <span className="text-sm text-muted-foreground">{children}</span>}
      </div>
    </li>
  );
}
