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
  CrownIcon,
  EllipsisVerticalIcon,
  MicIcon,
  MicOffIcon,
  MonitorUpIcon,
  PuzzleIcon,
} from "lucide-react";
import { toast } from "sonner";
import { useIsOwner, useRoomClient } from "@/hooks/use-room";
import { errorMessage } from "@/lib/errors";
import { formatDrift, initials } from "@/lib/format";
import { roomActions } from "@/services/room-service";
import { useConnectionStore } from "@/stores/connection-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";

export function ParticipantList() {
  const participants = useParticipantStore((s) => s.participants);
  const max = useRoomStore((s) => s.room?.settings.maxParticipants);
  return (
    <section aria-labelledby="participants-heading" className="flex flex-col gap-3">
      <h2
        id="participants-heading"
        className="flex items-center justify-between text-sm font-semibold"
      >
        People
        <span className="text-xs font-normal text-muted-foreground" data-testid="participant-count">
          {participants.length}/{max}
        </span>
      </h2>
      <ul className="flex flex-col gap-1" data-testid="participant-list">
        {participants.map((p) => (
          <ParticipantRow key={p.id} participant={p} />
        ))}
      </ul>
    </section>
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
      className="flex items-center gap-3 rounded-lg px-2 py-2 hover:bg-accent/50"
      data-testid="participant"
      data-participant-name={participant.displayName}
      data-status={participant.status}
      data-in-call={!!inCall}
    >
      <span
        className={cn(
          "relative flex size-8 shrink-0 items-center justify-center rounded-full bg-secondary text-xs font-semibold",
          !connected && "opacity-50",
        )}
        aria-hidden="true"
      >
        {initials(participant.displayName)}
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
            <Tooltip content="Room owner">
              <CrownIcon className="size-3.5 shrink-0 text-warning" aria-label="Room owner" />
            </Tooltip>
          )}
          {hasExtension && (
            <Tooltip content="Extension connected">
              <PuzzleIcon
                className="size-3.5 shrink-0 text-muted-foreground"
                aria-label="Extension connected"
              />
            </Tooltip>
          )}
          {inCall && (
            <Tooltip content={inCall.audio ? "In the call" : "In the call, muted"}>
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
            <span className="flex items-center gap-1 text-primary">
              <MonitorUpIcon className="size-3" /> Presenting
            </span>
          ) : invited ? (
            "Invited to present"
          ) : room.mode === "netflix" ? (
            <NetflixStatus playback={playback} />
          ) : (
            "Watching"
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
                    `Invited ${participant.displayName} to present`,
                  )
                }
              >
                Invite to present
              </DropdownMenuItem>
            )}
            {isOwner && (
              <>
                <DropdownMenuItem
                  onSelect={() =>
                    void run(
                      () => roomActions.transferOwnership(client, participant.id),
                      `${participant.displayName} is now the owner`,
                    )
                  }
                >
                  Make owner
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

function NetflixStatus({ playback }: { playback: Participant["playback"] }) {
  if (!playback.available) return <>Netflix not open</>;
  if (playback.buffering) return <Badge variant="warning">Buffering</Badge>;
  if (!playback.ready) return <>Loading…</>;
  return (
    <>
      Ready{" "}
      {playback.driftMs !== null && (
        <span className="tabular-nums">· {formatDrift(playback.driftMs)}</span>
      )}
    </>
  );
}
