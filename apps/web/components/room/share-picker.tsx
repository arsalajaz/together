"use client";

import { Badge } from "@together/ui/components/badge";
import { Button } from "@together/ui/components/button";
import { Label } from "@together/ui/components/label";
import { Switch } from "@together/ui/components/switch";
import { cn } from "@together/ui/lib/utils";
import {
  AppWindowIcon,
  ChevronDownIcon,
  LoaderCircleIcon,
  MonitorIcon,
  PanelTopIcon,
  type LucideIcon,
} from "lucide-react";
import { toast } from "sonner";
import { useAlone, useCanControl, useRoomClient } from "@/hooks/use-room";
import { errorMessage } from "@/lib/errors";
import { QUALITY_CHOICES, matchQualityChoice } from "@/lib/quality-choices";
import { setShareAudio, startSharing } from "@/services/screen-share-service";
import { useConnectionStore } from "@/stores/connection-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { useScreenStore } from "@/stores/screen-store";
import { InviteCard } from "./invite-card";
import { useModeChange } from "./mode-switch";
import { QualityChoice } from "./quality-choice";

type Surface = "browser" | "window" | "monitor";

interface Source {
  surface: Surface;
  label: string;
  hint: string;
  icon: LucideIcon;
  testId: string;
}

const TAB: Source = {
  surface: "browser",
  label: "A browser tab",
  hint: "Best for films, shows and videos. The sound comes too.",
  icon: PanelTopIcon,
  testId: "share-tab",
};

const OTHERS: Source[] = [
  {
    surface: "window",
    label: "A window",
    hint: "One app on your computer",
    icon: AppWindowIcon,
    testId: "share-window",
  },
  {
    surface: "monitor",
    label: "Your whole screen",
    hint: "Everything you see",
    icon: MonitorIcon,
    testId: "share-screen",
  },
];

/** What to watch, when nothing is being shared: the room's starting point. */
export function SharePicker() {
  const client = useRoomClient();
  const starting = useScreenStore((s) => s.starting);
  const shareAudio = usePreferencesStore((s) => s.shareAudio);
  const quality = usePreferencesStore((s) => s.quality);
  const updatePrefs = usePreferencesStore((s) => s.update);
  const me = useConnectionStore((s) => s.participantId);
  const invited = useRoomStore((s) => s.room?.screen.invitedPresenterId ?? null);
  const invitedName = useParticipantStore(
    (s) => s.participants.find((p) => p.id === invited)?.displayName,
  );
  const viewers = useParticipantStore(
    (s) => s.participants.filter((p) => p.id !== me && p.status === "connected").length,
  );
  const alone = useAlone();
  const canControl = useCanControl();
  const { changeMode, dialog } = useModeChange();
  const qualityLabel =
    QUALITY_CHOICES.find((c) => c.id === matchQualityChoice(quality))?.label ?? "Custom";

  async function share(surface: Surface) {
    try {
      await startSharing(client, { surface });
    } catch (error) {
      // Closing the picker is a normal cancellation.
      if (error instanceof DOMException && error.name === "NotAllowedError") return;
      toast.error("Sharing didn’t start", { description: errorMessage(error) });
    }
  }

  return (
    <div
      className="mx-auto flex w-full max-w-3xl flex-1 flex-col justify-center gap-8 py-2 sm:py-6"
      data-testid="share-picker"
    >
      {alone && <InviteCard />}

      <section className="flex flex-col gap-5" aria-labelledby="share-heading">
        <div className="flex flex-col gap-1.5">
          {invited === me ? (
            <Badge variant="default" className="mb-1" data-testid="invited-banner">
              You’re invited to share your screen
            </Badge>
          ) : invited && invitedName ? (
            <p className="text-sm text-muted-foreground">
              Waiting for {invitedName} to start sharing. You can share too.
            </p>
          ) : null}
          <h2 id="share-heading" className="font-display text-2xl font-semibold">
            {alone ? "Pick something to watch" : "Nothing’s on yet"}
          </h2>
          <p className="text-muted-foreground">
            {alone
              ? "Share what you want to watch, and everyone in the room sees and hears it."
              : "Anyone here can share. Everyone sees and hears what’s shared."}{" "}
            Your browser asks you what to share first.
          </p>
        </div>

        <div className="grid gap-3 sm:grid-cols-[1.3fr_1fr]">
          <SourceButton
            source={TAB}
            featured
            starting={starting}
            onClick={() => void share(TAB.surface)}
          />
          <div className="grid gap-3">
            {OTHERS.map((source) => (
              <SourceButton
                key={source.surface}
                source={source}
                starting={starting}
                onClick={() => void share(source.surface)}
              />
            ))}
          </div>
        </div>

        <div className="flex flex-col divide-y rounded-2xl border bg-card/60">
          <div className="flex items-start justify-between gap-4 p-4">
            <div className="flex flex-col gap-1">
              <Label htmlFor="share-audio">Include sound</Label>
              <p className="text-xs text-muted-foreground">
                Works best with a browser tab in Chrome or Edge. Your microphone is never included:
                start a call to talk.
              </p>
            </div>
            <Switch
              id="share-audio"
              checked={shareAudio}
              onCheckedChange={setShareAudio}
              data-testid="share-audio"
            />
          </div>
          <details className="group p-4">
            <summary className="flex cursor-pointer list-none items-center justify-between gap-2 text-sm font-medium [&::-webkit-details-marker]:hidden">
              <span>
                Picture quality{" "}
                <span className="font-normal text-muted-foreground">· {qualityLabel}</span>
              </span>
              <ChevronDownIcon
                className="size-4 text-muted-foreground transition-transform group-open:rotate-180"
                aria-hidden="true"
              />
            </summary>
            <div className="pt-4">
              <QualityChoice
                value={quality}
                onChange={(q) => updatePrefs({ quality: q })}
                viewers={viewers}
              />
            </div>
          </details>
        </div>

        {canControl && (
          <p className="text-sm text-muted-foreground">
            Watching Netflix instead?{" "}
            <Button
              variant="link"
              className="h-auto p-0"
              onClick={() => changeMode("netflix")}
              data-testid="switch-to-netflix"
            >
              Switch to Netflix Party
            </Button>
          </p>
        )}
      </section>
      {dialog}
    </div>
  );
}

function SourceButton({
  source: { label, hint, icon: Icon, testId },
  featured = false,
  starting,
  onClick,
}: {
  source: Source;
  featured?: boolean;
  starting: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      disabled={starting}
      onClick={onClick}
      data-testid={testId}
      className={cn(
        "group flex rounded-2xl border bg-card text-left transition-all outline-none hover:-translate-y-0.5 hover:border-primary/60 hover:shadow-lg focus-visible:ring-[3px] focus-visible:ring-ring/50 disabled:pointer-events-none disabled:opacity-60",
        featured
          ? "flex-col justify-between gap-6 border-primary/40 bg-gradient-to-br from-primary/15 to-transparent p-5"
          : "items-center gap-3 p-4",
      )}
    >
      <span
        className={cn(
          "flex shrink-0 items-center justify-center rounded-xl text-primary",
          featured ? "size-12 bg-primary/20" : "size-10 bg-primary/10",
        )}
      >
        {starting ? (
          <LoaderCircleIcon className="size-5 animate-spin" />
        ) : (
          <Icon className={featured ? "size-6" : "size-5"} aria-hidden="true" />
        )}
      </span>
      <span className="flex flex-col gap-0.5">
        <span className="flex flex-wrap items-center gap-2">
          <span className={cn("font-medium", featured && "font-display text-xl font-semibold")}>
            {label}
          </span>
          {featured && <Badge variant="default">Recommended</Badge>}
        </span>
        <span className="text-sm text-muted-foreground">{hint}</span>
      </span>
    </button>
  );
}
