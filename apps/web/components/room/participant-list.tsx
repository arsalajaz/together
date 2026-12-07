"use client";

import type { Participant } from "@together/shared";
import { Badge } from "@together/ui/components/badge";
import { Button } from "@together/ui/components/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@together/ui/components/dropdown-menu";
import { Tooltip } from "@together/ui/components/tooltip";
import { cn } from "@together/ui/lib/utils";
import {
  CheckIcon,
  CopyIcon,
  CrownIcon,
  EllipsisVerticalIcon,
  MicIcon,
  MicOffIcon,
  MonitorUpIcon,
  PuzzleIcon,
} from "lucide-react";
import { toast } from "sonner";
import { Avatar } from "@/components/avatar";
import { useInviteLink } from "@/hooks/use-invite-link";
import { useIsOwner, useRoomClient } from "@/hooks/use-room";
import { errorMessage } from "@/lib/errors";
import { formatDrift } from "@/lib/format";
import { roomActions } from "@/services/room-service";
import { useConnectionStore } from "@/stores/connection-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";

export function ParticipantList() {
  const participants = useParticipantStore((s) => s.participants);
  const max = useRoomStore((s) => s.room?.settings.maxParticipants);
  return (
    <section aria-labelledby="participants-heading" className="flex flex-col gap-3">
      <h2
        id="participants-heading"
        className="flex items-center justify-between font-display text-lg font-semibold"
      >
        People here
        <span
          className="font-sans text-xs font-normal text-muted-foreground"
          data-testid="participant-count"
        >
          {participants.length} of {max}
        </span>
      </h2>
      <ul className="flex flex-col gap-1" data-testid="participant-list">
        {participants.map((p) => (
          <ParticipantRow key={p.id} participant={p} />
        ))}
      </ul>
      {participants.length <= 1 && <InviteNudge />}
    </section>
  );
}

/** While alone: a friendly nudge with the link one click away. */
function InviteNudge() {
  const { copied, copy } = useInviteLink();
  return (
    <div className="flex flex-col gap-2 rounded-xl border border-dashed p-3 text-sm">
      <p className="text-muted-foreground">It’s just you so far. Send your friends the link.</p>
      <Button variant="outline" size="sm" onClick={() => void copy()}>
        {copied ? <CheckIcon /> : <CopyIcon />} {copied ? "Copied!" : "Copy invite link"}
      </Button>
    </div>
  );
}

function ParticipantRow({ participant }: { participant: Participant }) {
  const client = useRoomClient();
  const me = useConnectionStore((s) => s.participantId);
  const room = useRoomStore((s) => s.room);
  const isOwner = useIsOwner();
  if (!room) return null;

  const self = participant.id === me;
  const owner = participant.id === room.ownerId;
  const presenting = room.screen.status === "live" && room.screen.presenterId === participant.id;
  const invited =
    room.screen.invitedPresenterId === participant.id && room.screen.status !== "live";
  const connected = participant.status === "connected";
  const hasExtension = participant.clients.includes("extension");
  const inCall = room.call.members.find((m) => m.participantId === participant.id);
  const playback = participant.playback;
  const canInvite =
    room.mode === "screen" &&
    connected &&
    !presenting &&
    (isOwner || room.screen.presenterId === me || room.screen.status !== "live");

  async function run(action: () => Promise<unknown>, success?: string) {
    try {
      await action();
      if (success) toast.success(success);
    } catch (error) {
      toast.error(errorMessage(error));
    }
  }

  return (
    <li
      className="flex items-center gap-3 rounded-xl px-2 py-2 duration-300 animate-in fade-in slide-in-from-right-2 hover:bg-accent/50"
      data-testid="participant"
      data-participant-name={participant.displayName}
      data-status={participant.status}
      data-in-call={!!inCall}
    >
      <span className="relative shrink-0" aria-hidden="true">
        <Avatar name={participant.displayName} className="size-9" dimmed={!connected} />
        <span
          className={cn(
            "absolute -right-0.5 -bottom-0.5 size-2.5 rounded-full ring-2 ring-background",
            connected ? "bg-success" : "bg-muted-foreground",
          )}
        />
      </span>
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="flex items-center gap-1.5 truncate text-sm font-medium">
          <span className="truncate">{participant.displayName}</span>
          {self && <span className="text-xs font-normal text-muted-foreground">(you)</span>}
          {owner && (
            <Tooltip content="Host">
              <CrownIcon className="size-3.5 shrink-0 text-warning" aria-label="Host" />
            </Tooltip>
          )}
          {hasExtension && (
            <Tooltip content="Has the Together extension">
              <PuzzleIcon
                className="size-3.5 shrink-0 text-muted-foreground"
                aria-label="Extension connected"
              />
            </Tooltip>
          )}
          {inCall && (
            <Tooltip content={inCall.audio ? "In the call" : "In the call (muted)"}>
              {inCall.audio ? (
                <MicIcon className="size-3.5 shrink-0 text-success" aria-label="In the call" />
              ) : (
                <MicOffIcon
                  className="size-3.5 shrink-0 text-muted-foreground"
                  aria-label="In the call, muted"
                />
              )}
            </Tooltip>
          )}
        </span>
        <span className="truncate text-xs text-muted-foreground">
          {!connected ? (
            "Reconnecting…"
          ) : presenting ? (
            <span className="flex items-center gap-1 font-medium text-primary">
              <MonitorUpIcon className="size-3" />{" "}
              {self ? "Sharing your screen" : "Sharing their screen"}
            </span>
          ) : invited ? (
            self ? (
              "You’re invited to share"
            ) : (
              "Invited to share"
            )
          ) : room.mode === "netflix" ? (
            <NetflixStatus playback={playback} />
          ) : (
            "Here"
          )}
        </span>
      </div>
      {!self && (isOwner || canInvite) && (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={`Actions for ${participant.displayName}`}
              data-testid="participant-actions"
            >
              <EllipsisVerticalIcon />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            {canInvite && (
              <DropdownMenuItem
                onSelect={() =>
                  void run(
                    () => roomActions.invitePresenter(client, participant.id),
                    `Asked ${participant.displayName} to share their screen`,
                  )
                }
              >
                Ask to share their screen
              </DropdownMenuItem>
            )}
            {isOwner && (
              <>
                <DropdownMenuItem
                  onSelect={() =>
                    void run(
                      () => roomActions.transferOwnership(client, participant.id),
                      `${participant.displayName} is now the host`,
                    )
                  }
                >
                  Make them the host
                </DropdownMenuItem>
                <DropdownMenuItem
                  variant="destructive"
                  data-testid="remove-participant"
                  onSelect={() =>
                    void run(() => roomActions.removeParticipant(client, participant.id))
                  }
                >
                  Remove from room
                </DropdownMenuItem>
              </>
            )}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
    </li>
  );
}

/** Drift beyond this reads as "catching up" rather than "in sync". */
export const IN_SYNC_MS = 1_000;

function NetflixStatus({ playback }: { playback: Participant["playback"] }) {
  const details = usePreferencesStore((s) => s.showDiagnostics);
  if (!playback.available) return <>Hasn’t opened Netflix yet</>;
  if (playback.buffering) return <Badge variant="warning">Loading video…</Badge>;
  if (!playback.ready) return <>Getting ready…</>;
  const behind = playback.driftMs !== null && Math.abs(playback.driftMs) > IN_SYNC_MS;
  return (
    <span className={behind ? "text-warning" : "text-success"}>
      {behind ? "Catching up" : "In sync"}
      {details && playback.driftMs !== null && (
        <span className="text-muted-foreground tabular-nums">
          {" "}
          · {formatDrift(playback.driftMs)}
        </span>
      )}
    </span>
  );
}
