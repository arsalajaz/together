"use client";

import { Button } from "@together/ui/components/button";
import { LockIcon } from "lucide-react";
import { CouchScene } from "@/components/illustrations";
import { useIsOwner } from "@/hooks/use-room";
import { useRoomStore } from "@/stores/room-store";
import { useRoomUiStore } from "@/stores/room-ui-store";
import { InviteLinkField } from "./invite-dialog";

/** The welcome for a room with one person in it: the link, front and centre. */
export function InviteCard() {
  const locked = useRoomStore((s) => s.room?.settings.locked ?? false);
  const isOwner = useIsOwner();
  const openSettings = useRoomUiStore((s) => s.open);

  return (
    <section
      className="relative overflow-hidden rounded-3xl border bg-card p-5 duration-500 animate-in fade-in slide-in-from-bottom-2 sm:p-7"
      aria-labelledby="welcome-heading"
      data-testid="welcome-invite"
    >
      <div className="absolute inset-0 bg-glow opacity-70" aria-hidden="true" />
      <div className="relative grid items-center gap-6 md:grid-cols-[1fr_15rem]">
        <div className="flex flex-col gap-4">
          <div className="flex flex-col gap-1.5">
            <h2 id="welcome-heading" className="font-display text-2xl font-semibold sm:text-3xl">
              Your room is ready
            </h2>
            <p className="text-muted-foreground">
              Send this link to the friends you want to watch with. They just open it: no account,
              no download.
            </p>
          </div>
          <InviteLinkField testIdPrefix="welcome" />
          {locked && (
            <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm text-warning">
              <LockIcon className="size-4" aria-hidden="true" /> The room is locked, so nobody new
              can come in.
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
        </div>
        <CouchScene className="hidden max-w-60 justify-self-center md:block" />
      </div>
    </section>
  );
}
