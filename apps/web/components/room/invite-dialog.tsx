"use client";

import { Button } from "@vibe/ui/components/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@vibe/ui/components/dialog";
import { cn } from "@vibe/ui/lib/utils";
import { CheckIcon, CopyIcon, LinkIcon, Share2Icon } from "lucide-react";
import { useRef } from "react";
import { useInviteLink } from "@/hooks/use-invite-link";
import { useRoomStore } from "@/stores/room-store";
import { useRoomUiStore } from "@/stores/room-ui-store";

/** The link in one rounded field, with copy (and the share sheet where there is one). */
export function InviteLinkField({
  testIdPrefix = "invite",
  className,
}: {
  testIdPrefix?: string;
  className?: string;
}) {
  const { url, copied, copy, canShare, share } = useInviteLink();
  const inputRef = useRef<HTMLInputElement>(null);
  if (!url) return null;

  async function onCopy() {
    // Clipboard unavailable: select the text so it can be copied by hand.
    if (!(await copy())) inputRef.current?.select();
  }

  return (
    <div
      className={cn(
        "flex h-12 items-center gap-1 rounded-full bg-card/80 pr-1.5 pl-4 ring-1 ring-foreground/10 backdrop-blur-xl focus-within:ring-2 focus-within:ring-ring/50",
        className,
      )}
    >
      <LinkIcon className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
      <input
        ref={inputRef}
        readOnly
        value={url}
        aria-label="Invitation link"
        className="min-w-0 flex-1 truncate bg-transparent px-1.5 text-sm text-muted-foreground outline-none"
        data-testid={`${testIdPrefix}-link`}
        onFocus={(e) => e.currentTarget.select()}
      />
      {canShare && (
        <Button
          variant="ghost"
          size="icon"
          aria-label="Share the link"
          onClick={() => void share()}
        >
          <Share2Icon />
        </Button>
      )}
      <Button onClick={() => void onCopy()} data-testid={`copy-${testIdPrefix}`}>
        {copied ? <CheckIcon /> : <CopyIcon />} {copied ? "Copied" : "Copy link"}
      </Button>
    </div>
  );
}

/** Opened from the header's Invite button and the people panel. */
export function InviteDialog() {
  const open = useRoomUiStore((s) => s.dialog === "invite");
  const close = useRoomUiStore((s) => s.close);
  const openSettings = useRoomUiStore((s) => s.open);
  const locked = useRoomStore((s) => s.room?.settings.locked ?? false);

  return (
    <Dialog open={open} onOpenChange={(next) => !next && close()}>
      <DialogContent data-testid="invite-dialog">
        <DialogHeader>
          <DialogTitle>Invite someone</DialogTitle>
          <DialogDescription>
            {locked
              ? "The room is locked, so nobody new can come in."
              : "Send them this link. They just open it: no account or download."}
          </DialogDescription>
        </DialogHeader>
        <InviteLinkField />
        {locked && (
          <Button
            variant="secondary"
            className="w-fit"
            onClick={() => openSettings("settings", "room")}
          >
            Unlock the room
          </Button>
        )}
      </DialogContent>
    </Dialog>
  );
}
