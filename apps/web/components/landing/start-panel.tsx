"use client";

import { Button } from "@vibe/ui/components/button";
import { Input } from "@vibe/ui/components/input";
import { Label } from "@vibe/ui/components/label";
import { ArrowRightIcon, LoaderCircleIcon } from "lucide-react";
import { useRouter } from "next/navigation";
import { useRef, useState, type FormEvent } from "react";
import { toast } from "sonner";
import { useRuntimeConfig } from "@/components/providers";
import { errorMessage } from "@/lib/errors";
import { parseRoomInput } from "@/lib/format";
import { createRoom } from "@/services/room-service";
import { getVibeClient } from "@/services/vibe-client";
import { usePreferencesStore } from "@/stores/preferences-store";

export function StartPanel() {
  const router = useRouter();
  const config = useRuntimeConfig();
  const savedName = usePreferencesStore((s) => s.displayName);
  const [name, setName] = useState<string | null>(null);
  const [link, setLink] = useState("");
  const [creating, setCreating] = useState(false);
  const [nameError, setNameError] = useState(false);
  const [linkError, setLinkError] = useState(false);
  const nameRef = useRef<HTMLInputElement>(null);
  const displayName = name ?? savedName;

  async function onCreate(event: FormEvent) {
    event.preventDefault();
    const trimmed = displayName.trim();
    if (!trimmed) {
      setNameError(true);
      nameRef.current?.focus();
      return;
    }
    setCreating(true);
    try {
      const roomId = await createRoom(getVibeClient(config.socketUrl), trimmed);
      router.push(`/room/${roomId}`);
    } catch (error) {
      toast.error("Couldn’t make a room just now", { description: errorMessage(error) });
      setCreating(false);
    }
  }

  function onJoin(event: FormEvent) {
    event.preventDefault();
    const roomId = parseRoomInput(link);
    if (!roomId) {
      setLinkError(true);
      return;
    }
    router.push(`/room/${roomId}`);
  }

  return (
    <div className="glass flex w-full max-w-xl flex-col gap-4 rounded-3xl p-4 text-left duration-700 ease-out animate-in fade-in slide-in-from-bottom-4 sm:p-5">
      <form onSubmit={onCreate} noValidate className="flex flex-col gap-2">
        <Label htmlFor="display-name" className="px-1">
          Your name
        </Label>
        <div className="flex flex-col gap-2 sm:flex-row">
          <Input
            ref={nameRef}
            id="display-name"
            data-testid="display-name-input"
            className="h-12 rounded-full px-5 text-base md:text-base"
            placeholder="What should friends call you?"
            autoComplete="nickname"
            maxLength={32}
            value={displayName}
            aria-invalid={nameError}
            aria-describedby={nameError ? "display-name-error" : undefined}
            onChange={(e) => {
              setName(e.target.value);
              if (e.target.value.trim()) setNameError(false);
            }}
          />
          <Button
            type="submit"
            size="lg"
            className="sm:px-7"
            data-testid="create-room"
            disabled={creating}
          >
            {creating ? <LoaderCircleIcon className="animate-spin" /> : null}
            Start a watch party
            {!creating && <ArrowRightIcon />}
          </Button>
        </div>
        {nameError && (
          <p id="display-name-error" role="alert" className="px-1 text-sm text-destructive">
            Add your name first. It’s how your friends will see you.
          </p>
        )}
      </form>

      <div className="flex items-center gap-3 text-xs text-muted-foreground">
        <span className="h-px flex-1 bg-border" />
        or join a friend
        <span className="h-px flex-1 bg-border" />
      </div>

      <form onSubmit={onJoin} noValidate className="flex flex-col gap-2">
        <div className="flex flex-col gap-2 sm:flex-row">
          <Input
            aria-label="Invitation link"
            data-testid="join-input"
            className="h-11 rounded-full px-5"
            placeholder="Got an invite? Paste the link here"
            value={link}
            aria-invalid={linkError}
            aria-describedby={linkError ? "join-link-error" : undefined}
            onChange={(e) => {
              setLink(e.target.value);
              setLinkError(false);
            }}
          />
          <Button
            type="submit"
            variant="secondary"
            className="h-11 sm:w-32"
            data-testid="join-room"
          >
            Join
            <ArrowRightIcon />
          </Button>
        </div>
        {linkError && (
          <p id="join-link-error" role="alert" className="px-1 text-sm text-destructive">
            That doesn’t look like a Vibe invitation link. Check you copied all of it.
          </p>
        )}
      </form>
    </div>
  );
}
