"use client";

import { Button } from "@together/ui/components/button";
import { Input } from "@together/ui/components/input";
import { Label } from "@together/ui/components/label";
import { LoaderCircleIcon } from "lucide-react";
import { useState, type FormEvent } from "react";
import { Logo } from "@/components/logo";
import { useRoomClient } from "@/hooks/use-room";
import { joinRoom } from "@/services/room-service";
import { useConnectionStore } from "@/stores/connection-store";
import { usePreferencesStore } from "@/stores/preferences-store";

export function JoinGate({ roomId }: { roomId: string }) {
  const client = useRoomClient();
  const savedName = usePreferencesStore((s) => s.displayName);
  const phase = useConnectionStore((s) => s.phase);
  const error = useConnectionStore((s) => s.error);
  const [name, setName] = useState<string | null>(null);
  const value = name ?? savedName;

  function onSubmit(event: FormEvent) {
    event.preventDefault();
    if (value.trim()) void joinRoom(client, roomId, value.trim());
  }

  return (
    <main className="flex min-h-dvh items-center justify-center p-5">
      <form
        onSubmit={onSubmit}
        className="flex w-full max-w-sm flex-col gap-5 rounded-xl border bg-card p-6"
        data-testid="join-gate"
      >
        <Logo />
        <div className="flex flex-col gap-1">
          <h1 className="text-lg font-semibold">You’re invited to watch together</h1>
          <p className="text-sm text-muted-foreground">Choose the name others will see.</p>
        </div>
        <div className="flex flex-col gap-2">
          <Label htmlFor="join-name">Display name</Label>
          <Input
            id="join-name"
            data-testid="join-name-input"
            autoFocus
            autoComplete="nickname"
            maxLength={32}
            value={value}
            onChange={(e) => setName(e.target.value)}
            aria-invalid={!!error}
          />
          {error && <p className="text-sm text-destructive">{error.message}</p>}
        </div>
        <Button
          type="submit"
          data-testid="join-submit"
          disabled={phase === "joining" || !value.trim()}
        >
          {phase === "joining" && <LoaderCircleIcon className="animate-spin" />}
          Join room
        </Button>
      </form>
    </main>
  );
}
