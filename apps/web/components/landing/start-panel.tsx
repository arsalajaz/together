"use client";

import { Button } from "@together/ui/components/button";
import { Input } from "@together/ui/components/input";
import { Label } from "@together/ui/components/label";
import { Separator } from "@together/ui/components/separator";
import { ArrowRightIcon, LoaderCircleIcon, PlusIcon } from "lucide-react";
import { useRouter } from "next/navigation";
import { useState, type FormEvent } from "react";
import { toast } from "sonner";
import { useRuntimeConfig } from "@/components/providers";
import { errorMessage } from "@/lib/errors";
import { parseRoomInput } from "@/lib/format";
import { createRoom } from "@/services/room-service";
import { getTogetherClient } from "@/services/together-client";
import { usePreferencesStore } from "@/stores/preferences-store";

export function StartPanel() {
  const router = useRouter();
  const config = useRuntimeConfig();
  const savedName = usePreferencesStore((s) => s.displayName);
  const [name, setName] = useState<string | null>(null);
  const [link, setLink] = useState("");
  const [creating, setCreating] = useState(false);
  const displayName = name ?? savedName;

  async function onCreate(event: FormEvent) {
    event.preventDefault();
    const trimmed = displayName.trim();
    if (!trimmed) {
      toast.error("Enter a display name first.");
      return;
    }
    setCreating(true);
    try {
      const roomId = await createRoom(getTogetherClient(config.socketUrl), trimmed);
      router.push(`/room/${roomId}`);
    } catch (error) {
      toast.error(errorMessage(error));
      setCreating(false);
    }
  }

  function onJoin(event: FormEvent) {
    event.preventDefault();
    const roomId = parseRoomInput(link);
    if (!roomId) {
      toast.error("That doesn’t look like a Together invitation link.");
      return;
    }
    router.push(`/room/${roomId}`);
  }

  return (
    <div className="flex w-full flex-col gap-5 rounded-xl border bg-card p-5 sm:p-6">
      <form onSubmit={onCreate} className="flex flex-col gap-3">
        <Label htmlFor="display-name">Your name</Label>
        <div className="flex flex-col gap-2 sm:flex-row">
          <Input
            id="display-name"
            data-testid="display-name-input"
            placeholder="e.g. Sam"
            autoComplete="nickname"
            maxLength={32}
            value={displayName}
            onChange={(e) => setName(e.target.value)}
          />
          <Button type="submit" data-testid="create-room" disabled={creating} className="sm:w-40">
            {creating ? <LoaderCircleIcon className="animate-spin" /> : <PlusIcon />}
            Create room
          </Button>
        </div>
      </form>
      <div className="flex items-center gap-3 text-xs text-muted-foreground">
        <Separator className="flex-1" />
        or join with a link
        <Separator className="flex-1" />
      </div>
      <form onSubmit={onJoin} className="flex flex-col gap-2 sm:flex-row">
        <Input
          aria-label="Invitation link"
          data-testid="join-input"
          placeholder={`${config.webUrl}/room/…`}
          value={link}
          onChange={(e) => setLink(e.target.value)}
        />
        <Button type="submit" variant="secondary" className="sm:w-40" data-testid="join-room">
          Join room
          <ArrowRightIcon />
        </Button>
      </form>
    </div>
  );
}
