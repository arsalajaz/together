"use client";

import { Badge } from "@vibe/ui/components/badge";
import { Label } from "@vibe/ui/components/label";
import { Switch } from "@vibe/ui/components/switch";
import { Tooltip } from "@vibe/ui/components/tooltip";
import { cn } from "@vibe/ui/lib/utils";
import { ChevronDownIcon, LoaderCircleIcon, MonitorIcon, SettingsIcon } from "lucide-react";
import type { ReactNode } from "react";
import { toast } from "sonner";
import { useAlone, useCanControl, useOtherNames, useRoomClient } from "@/hooks/use-room";
import { errorMessage } from "@/lib/errors";
import { joinNames } from "@/lib/format";
import { setShareAudio, startSharing } from "@/services/screen-share-service";
import { useConnectionStore } from "@/stores/connection-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { useScreenStore } from "@/stores/screen-store";
import { InviteCard } from "./invite-card";
import { useModeChange } from "./mode-switch";
import { QualityChoice } from "./quality-choice";

/**
 * The room while nothing is on: a greeting and two things to do. What to share (a tab, a window,
 * the whole screen) is left to the browser's own picker; sound and quality have sensible defaults
 * and wait under Settings.
 */
export function SharePicker() {
  const client = useRoomClient();
  const starting = useScreenStore((s) => s.starting);
  const me = useConnectionStore((s) => s.participantId);
  const invited = useRoomStore((s) => s.room?.screen.invitedPresenterId ?? null);
  const invitedName = useParticipantStore(
    (s) => s.participants.find((p) => p.id === invited)?.displayName,
  );
  const ownerId = useRoomStore((s) => s.room?.ownerId);
  const ownerName = useParticipantStore(
    (s) => s.participants.find((p) => p.id === ownerId)?.displayName,
  );
  const alone = useAlone();
  const others = useOtherNames();
  const canControl = useCanControl();
  const { changeMode, dialog } = useModeChange();

  async function share() {
    try {
      // A tab shares its sound best, so the picker opens there; any window or screen works too.
      await startSharing(client, { surface: "browser" });
    } catch (error) {
      // Closing the picker is a normal cancellation.
      if (error instanceof DOMException && error.name === "NotAllowedError") return;
      toast.error("Sharing didn’t start", { description: errorMessage(error) });
    }
  }

  return (
    <div
      className="mx-auto flex w-full max-w-3xl flex-1 flex-col items-center justify-end gap-6 text-center sm:gap-7"
      data-testid="share-picker"
    >
      <Greeting
        title={alone ? "Your room is ready." : "Better together."}
        text={
          alone
            ? "Invite someone, then pick something to watch."
            : `${joinNames(others)} ${others.length === 1 ? "is" : "are"} here. Let’s watch something.`
        }
      >
        {invited === me ? (
          <Badge className="mb-1" data-testid="invited-banner">
            You’re invited to share your screen
          </Badge>
        ) : invited && invitedName ? (
          <p className="mb-1 text-sm text-muted-foreground">
            Waiting for {invitedName} to start sharing. You can share too.
          </p>
        ) : null}
      </Greeting>

      {alone && <InviteCard />}

      <div className="grid w-full gap-3 duration-500 animate-in fade-in slide-in-from-bottom-3 sm:grid-cols-2 sm:gap-4">
        <ActionCard
          icon={
            starting ? (
              <LoaderCircleIcon className="size-6 animate-spin" />
            ) : (
              <MonitorIcon className="size-6" />
            )
          }
          tone="blue"
          title="Share your screen"
          text="Watch anything from your computer"
          disabled={starting}
          onClick={() => void share()}
          testId="share-screen"
        />
        <ActionCard
          icon={<NetflixGlyph />}
          tone="red"
          title="Watch Netflix"
          text="Open Netflix and watch together"
          disabled={!canControl}
          disabledHint={`Only ${ownerName ?? "the host"} can switch what you’re watching`}
          onClick={() => changeMode("netflix")}
          testId="mode-netflix"
        />
      </div>

      <ShareSettings />
      {dialog}
    </div>
  );
}

/** The big friendly heading every empty room state starts with. */
export function Greeting({
  title,
  text,
  children,
}: {
  title: string;
  text: string;
  children?: ReactNode;
}) {
  return (
    <div className="flex flex-col items-center gap-2 duration-500 animate-in fade-in slide-in-from-bottom-2">
      {children}
      <h2 className="font-display text-4xl font-bold text-balance sm:text-6xl">{title}</h2>
      <p className="max-w-xl text-lg text-pretty text-muted-foreground sm:text-xl">{text}</p>
    </div>
  );
}

const TONES = {
  blue: "bg-primary/12 text-primary",
  red: "bg-[#e50914]/10 text-[#e50914] dark:bg-[#e50914]/20 dark:text-[#ff4d55]",
} as const;

export function ActionCard({
  icon,
  tone,
  title,
  text,
  disabled = false,
  disabledHint,
  onClick,
  testId,
}: {
  icon: ReactNode;
  tone: keyof typeof TONES;
  title: string;
  text: string;
  disabled?: boolean;
  disabledHint?: string;
  onClick: () => void;
  testId: string;
}) {
  const card = (
    <button
      type="button"
      disabled={disabled}
      onClick={onClick}
      data-testid={testId}
      className="group flex w-full items-center gap-4 rounded-2xl bg-card/85 p-4 text-left shadow-[var(--glass-shadow)] ring-1 ring-black/[0.04] backdrop-blur-xl transition-[transform,box-shadow,background-color] duration-200 ease-out outline-none hover:-translate-y-0.5 hover:bg-card hover:shadow-lg focus-visible:ring-[3px] focus-visible:ring-ring/50 active:scale-[0.99] disabled:pointer-events-none disabled:opacity-60 sm:p-5 dark:ring-white/[0.06]"
    >
      <span
        className={cn(
          "flex size-14 shrink-0 items-center justify-center rounded-2xl transition-transform duration-200 group-hover:scale-105",
          TONES[tone],
        )}
        aria-hidden="true"
      >
        {icon}
      </span>
      <span className="flex min-w-0 flex-col gap-0.5">
        <span className="text-lg font-semibold">{title}</span>
        <span className="text-sm text-muted-foreground">{text}</span>
      </span>
    </button>
  );
  if (!disabled || !disabledHint) return card;
  return (
    <Tooltip content={disabledHint}>
      {/* Disabled buttons get no pointer events: the wrapper shows why. */}
      <span className="flex rounded-2xl" tabIndex={0}>
        {card}
      </span>
    </Tooltip>
  );
}

/** Netflix's letter, for the card that switches the room to watching Netflix. */
function NetflixGlyph() {
  return <span className="font-display text-3xl leading-none font-black tracking-tighter">N</span>;
}

/** Sound and quality: on by default and automatic, here for whoever wants to change them. */
function ShareSettings() {
  const shareAudio = usePreferencesStore((s) => s.shareAudio);
  const quality = usePreferencesStore((s) => s.quality);
  const updatePrefs = usePreferencesStore((s) => s.update);
  const viewers = useParticipantStore((s) => Math.max(1, s.participants.length - 1));

  return (
    <details className="group w-full max-w-xl" data-testid="share-settings">
      <summary className="mx-auto flex w-fit cursor-pointer list-none items-center gap-1.5 rounded-full px-3 py-1.5 text-sm font-medium text-muted-foreground transition-colors outline-none hover:bg-foreground/[0.06] hover:text-foreground focus-visible:ring-[3px] focus-visible:ring-ring/50 [&::-webkit-details-marker]:hidden">
        <SettingsIcon className="size-4" aria-hidden="true" />
        Settings
        <ChevronDownIcon
          className="size-3.5 transition-transform duration-200 group-open:rotate-180"
          aria-hidden="true"
        />
      </summary>
      <div className="glass mt-3 flex flex-col divide-y divide-foreground/[0.06] rounded-2xl text-left duration-200 animate-in fade-in slide-in-from-top-1">
        <div className="flex items-start justify-between gap-4 p-4">
          <div className="flex flex-col gap-1">
            <Label htmlFor="share-audio">Include sound</Label>
            <p className="text-xs text-muted-foreground">
              Works best when you share a browser tab in Chrome or Edge. Your microphone is never
              included: start a call to talk.
            </p>
          </div>
          <Switch
            id="share-audio"
            checked={shareAudio}
            onCheckedChange={setShareAudio}
            data-testid="share-audio"
          />
        </div>
        <div className="flex flex-col gap-3 p-4">
          <span className="text-sm font-medium">Video quality</span>
          <QualityChoice
            value={quality}
            onChange={(q) => updatePrefs({ quality: q })}
            viewers={viewers}
          />
        </div>
      </div>
    </details>
  );
}
