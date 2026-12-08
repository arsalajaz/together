"use client";

import type { RoomPreview } from "@vibe/shared";
import { Button } from "@vibe/ui/components/button";
import { Input } from "@vibe/ui/components/input";
import { Label } from "@vibe/ui/components/label";
import { isDisplayCaptureSupported } from "@vibe/webrtc";
import { ArrowRightIcon, LoaderCircleIcon, SmartphoneIcon } from "lucide-react";
import { useState, useSyncExternalStore, type FormEvent } from "react";
import { Avatar } from "@/components/avatar";
import { LivingRoom } from "@/components/living-room";
import { Logo } from "@/components/logo";
import { useRoomClient } from "@/hooks/use-room";
import { peopleCount } from "@/lib/format";
import { joinRoom } from "@/services/room-service";
import { useConnectionStore } from "@/stores/connection-store";
import { usePreferencesStore } from "@/stores/preferences-store";

const noopSubscribe = () => () => undefined;

/** "2 people here · watching a shared screen · 1 in the call" */
function activity(preview: RoomPreview): string {
  const parts = [`${peopleCount(preview.participantCount)} here`];
  if (preview.sharing) parts.push("watching a shared screen");
  else if (preview.mode === "netflix") parts.push("watching Netflix");
  if (preview.inCall > 0) parts.push(`${preview.inCall} in the call`);
  return parts.join(" · ");
}

export function JoinGate({ roomId }: { roomId: string }) {
  const client = useRoomClient();
  const savedName = usePreferencesStore((s) => s.displayName);
  const phase = useConnectionStore((s) => s.phase);
  const error = useConnectionStore((s) => s.error);
  const preview = useConnectionStore((s) => (s.roomId === roomId ? s.preview : null));
  const [name, setName] = useState<string | null>(null);
  const value = name ?? savedName;
  // Screen capture support is only known in the browser.
  const canShare = useSyncExternalStore(noopSubscribe, isDisplayCaptureSupported, () => true);
  const host = preview?.hostName;

  function onSubmit(event: FormEvent) {
    event.preventDefault();
    if (value.trim()) void joinRoom(client, roomId, value.trim());
  }

  return (
    <main className="relative flex min-h-dvh flex-col items-center justify-end overflow-hidden p-5 sm:justify-center">
      <LivingRoom preload className="absolute inset-x-0 top-0 h-[60dvh] sm:h-[80dvh]" />
      <form
        onSubmit={onSubmit}
        className="glass relative flex w-full max-w-md flex-col gap-6 rounded-3xl p-6 duration-300 ease-out animate-in fade-in zoom-in-95 sm:mt-[18dvh] sm:p-8"
        data-testid="join-gate"
      >
        <Logo />
        <div className="flex flex-col gap-3">
          {host && <Avatar name={host} className="size-12 text-base" />}
          <h1 className="font-display text-3xl leading-tight font-bold text-balance">
            {host ? `${host} invited you to watch together` : "You’re invited to watch together"}
          </h1>
          <p className="text-muted-foreground" data-testid="join-activity">
            {preview ? activity(preview) : "Pull up a seat. The others will see you join."}
          </p>
        </div>
        <div className="flex flex-col gap-2">
          <Label htmlFor="join-name">Your name</Label>
          <Input
            id="join-name"
            data-testid="join-name-input"
            className="h-12 rounded-2xl px-4 text-base md:text-base"
            placeholder="What should everyone call you?"
            autoFocus
            autoComplete="nickname"
            maxLength={32}
            value={value}
            onChange={(e) => setName(e.target.value)}
            aria-invalid={!!error}
            aria-describedby={error ? "join-error" : undefined}
          />
          {error && (
            <p id="join-error" role="alert" className="text-sm text-destructive">
              {error.message}
            </p>
          )}
        </div>
        <Button
          type="submit"
          size="lg"
          data-testid="join-submit"
          disabled={phase === "joining" || !value.trim()}
        >
          {phase === "joining" ? <LoaderCircleIcon className="animate-spin" /> : null}
          {host ? `Join ${host}` : "Join the room"}
          {phase !== "joining" && <ArrowRightIcon />}
        </Button>
        <div className="flex flex-col gap-2 text-xs text-muted-foreground">
          {!canShare && (
            <p className="flex gap-2" data-testid="join-mobile-note">
              <SmartphoneIcon className="size-4 shrink-0" aria-hidden="true" />
              On this device you can watch and talk. Sharing your screen needs a computer.
            </p>
          )}
          <p>No account needed, and nothing is recorded.</p>
        </div>
      </form>
    </main>
  );
}
