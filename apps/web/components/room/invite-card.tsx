"use client";

import { Button } from "@vibe/ui/components/button";
import { LockIcon } from "lucide-react";
import { useIsOwner } from "@/hooks/use-room";
import { useRoomStore } from "@/stores/room-store";
import { useRoomUiStore } from "@/stores/room-ui-store";
import { InviteLinkField } from "./invite-dialog";

/** While someone is alone in the room: the link, front and centre. */
export function InviteCard() {
  const locked = useRoomStore((s) => s.room?.settings.locked ?? false);
  const isOwner = useIsOwner();
  const openSettings = useRoomUiStore((s) => s.open);

  return (
    <section
      className="flex w-full max-w-lg flex-col items-center gap-2 duration-500 animate-in fade-in slide-in-from-bottom-2"
      aria-label="Invite someone"
      data-testid="welcome-invite"
    >
      <InviteLinkField testIdPrefix="welcome" className="w-full" />
      {locked && (
        <p className="flex flex-wrap items-center justify-center gap-x-2 gap-y-1 text-sm text-warning">
          <LockIcon className="size-4" aria-hidden="true" /> The room is locked, so nobody new can
          come in.
          {isOwner && (
            <Button
              variant="link"
              className="h-auto p-0"
              onClick={() => openSettings("settings", "room")}
            >
              Unlock it
            </Button>
          )}
        </p>
      )}
    </section>
  );
}
