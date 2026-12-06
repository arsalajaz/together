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
import { CheckIcon, CopyIcon, UserPlusIcon } from "lucide-react";
import { useRef, useState } from "react";
import { useRuntimeConfig } from "@/components/providers";
import { inviteUrl } from "@/services/room-service";
import { useRoomStore } from "@/stores/room-store";

export function InviteDialog() {
  const config = useRuntimeConfig();
  const roomId = useRoomStore((s) => s.room?.id);
  const locked = useRoomStore((s) => s.room?.settings.locked ?? false);
  const [copied, setCopied] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  if (!roomId) return null;
  const url = inviteUrl(config.webUrl, roomId);

  async function copy() {
    try {
      await navigator.clipboard.writeText(url);
      setCopied(true);
      setTimeout(() => setCopied(false), 2_000);
    } catch {
      // Clipboard unavailable (permissions/insecure context): select the text for manual copy.
      inputRef.current?.select();
    }
  }

  return (
    <Dialog onOpenChange={() => setCopied(false)}>
      <DialogTrigger asChild>
        <Button size="sm" data-testid="invite-button">
          <UserPlusIcon /> <span className="hidden sm:inline">Invite</span>
        </Button>
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Invite people</DialogTitle>
          <DialogDescription>
            {locked
              ? "The room is locked. Unlock it in settings so new people can join."
              : "Anyone with this link can join while the room has space."}
          </DialogDescription>
        </DialogHeader>
        <div className="flex gap-2">
          <Input
            ref={inputRef}
            readOnly
            value={url}
            aria-label="Invitation link"
            data-testid="invite-link"
            onFocus={(e) => e.currentTarget.select()}
          />
          <Button onClick={() => void copy()} data-testid="copy-invite">
            {copied ? <CheckIcon /> : <CopyIcon />} {copied ? "Copied" : "Copy"}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
