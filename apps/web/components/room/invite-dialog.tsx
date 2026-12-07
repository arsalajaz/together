"use client";

import { Button } from "@together/ui/components/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@together/ui/components/dialog";
import { Input } from "@together/ui/components/input";
import { CheckIcon, CopyIcon, Share2Icon, UserPlusIcon } from "lucide-react";
import { useRef } from "react";
import { useInviteLink } from "@/hooks/use-invite-link";
import { useAlone } from "@/hooks/use-room";
import { useRoomStore } from "@/stores/room-store";

/** The link, a copy button, and the share sheet where there is one. */
export function InviteLinkField({ testIdPrefix = "invite" }: { testIdPrefix?: string }) {
  const { url, copied, copy, canShare, share } = useInviteLink();
  const inputRef = useRef<HTMLInputElement>(null);
  if (!url) return null;

  async function onCopy() {
    // Clipboard unavailable: select the text so it can be copied by hand.
    if (!(await copy())) inputRef.current?.select();
  }

  return (
    <div className="flex gap-2">
      <Input
        ref={inputRef}
        readOnly
        value={url}
        aria-label="Invitation link"
        className="h-10"
        data-testid={`${testIdPrefix}-link`}
        onFocus={(e) => e.currentTarget.select()}
      />
      <Button className="h-10" onClick={() => void onCopy()} data-testid={`copy-${testIdPrefix}`}>
        {copied ? <CheckIcon /> : <CopyIcon />} {copied ? "Copied!" : "Copy link"}
      </Button>
      {canShare && (
        <Button
          variant="outline"
          size="icon"
          className="size-10"
          aria-label="Share the link"
          onClick={() => void share()}
        >
          <Share2Icon />
        </Button>
      )}
    </div>
  );
}

export function InviteDialog() {
  const roomId = useRoomStore((s) => s.room?.id);
  const locked = useRoomStore((s) => s.room?.settings.locked ?? false);
  // The headline action while nobody else is here; a quieter one once friends have arrived.
  const alone = useAlone();
  if (!roomId) return null;

  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button
          size="sm"
          variant={alone ? "default" : "outline"}
          className="max-sm:w-8 max-sm:px-0"
          data-testid="invite-button"
        >
          <UserPlusIcon /> <span className="hidden sm:inline">Invite</span>
          <span className="sr-only sm:hidden">Invite</span>
        </Button>
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Invite your friends</DialogTitle>
          <DialogDescription>
            {locked
              ? "The room is locked, so nobody new can come in. Unlock it in Settings first."
              : "Send them this link. They just open it: no account or download needed."}
          </DialogDescription>
        </DialogHeader>
        <InviteLinkField />
      </DialogContent>
    </Dialog>
  );
}
