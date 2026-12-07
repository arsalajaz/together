"use client";

import { Button } from "@together/ui/components/button";
import { Label } from "@together/ui/components/label";
import { Switch } from "@together/ui/components/switch";
import { AppWindowIcon, LoaderCircleIcon, MonitorIcon, PanelTopIcon } from "lucide-react";
import { toast } from "sonner";
import { useRoomClient } from "@/hooks/use-room";
import { errorMessage } from "@/lib/errors";
import { setShareAudio, startSharing } from "@/services/screen-share-service";
import { useConnectionStore } from "@/stores/connection-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { useScreenStore } from "@/stores/screen-store";
import { QualityPicker } from "./quality-picker";

const SOURCES = [
  {
    surface: "browser",
    label: "Browser tab",
    hint: "Best for video: includes tab audio",
    icon: PanelTopIcon,
    testId: "share-tab",
  },
  {
    surface: "window",
    label: "Window",
    hint: "An app window",
    icon: AppWindowIcon,
    testId: "share-window",
  },
  {
    surface: "monitor",
    label: "Entire screen",
    hint: "Everything on a display",
    icon: MonitorIcon,
    testId: "share-screen",
  },
] as const;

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

  async function share(surface: (typeof SOURCES)[number]["surface"]) {
    try {
      await startSharing(client, { surface });
    } catch (error) {
      // Closing the picker is a normal cancellation.
      if (error instanceof DOMException && error.name === "NotAllowedError") return;
      toast.error(errorMessage(error));
    }
  }

  return (
    <div
      className="mx-auto flex w-full max-w-2xl flex-1 flex-col justify-center gap-6 py-6"
      data-testid="share-picker"
    >
      <div className="flex flex-col gap-1">
        {invited === me ? (
          <p className="text-sm font-medium text-primary" data-testid="invited-banner">
            You’ve been invited to present.
          </p>
        ) : invited && invitedName ? (
          <p className="text-sm text-muted-foreground">
            Waiting for {invitedName} to start sharing. You can also share yourself.
          </p>
        ) : null}
        <h2 className="text-xl font-semibold">Share your screen</h2>
        <p className="text-sm text-muted-foreground">
          Everyone in the room sees what you share. Your browser asks you to choose exactly what to
          share, and nothing is captured until you confirm.
        </p>
      </div>

      <div className="grid gap-3 sm:grid-cols-3">
        {SOURCES.map(({ surface, label, hint, icon: Icon, testId }) => (
          <Button
            key={surface}
            variant="outline"
            className="h-auto flex-col items-start gap-1 p-4 text-left whitespace-normal"
            disabled={starting}
            onClick={() => void share(surface)}
            data-testid={testId}
          >
            <span className="flex items-center gap-2 font-medium">
              {starting ? <LoaderCircleIcon className="animate-spin" /> : <Icon />} {label}
            </span>
            <span className="text-xs font-normal text-muted-foreground">{hint}</span>
          </Button>
        ))}
      </div>

      <div className="flex items-start justify-between gap-4 rounded-lg border p-4">
        <div className="flex flex-col gap-1">
          <Label htmlFor="share-audio">Share audio</Label>
          <p className="text-xs text-muted-foreground">
            Tab audio works in Chrome and Edge. Window and screen audio depend on your operating
            system. The share never includes your microphone: join the call to talk.
          </p>
        </div>
        <Switch
          id="share-audio"
          checked={shareAudio}
          onCheckedChange={setShareAudio}
          data-testid="share-audio"
        />
      </div>

      <details className="rounded-lg border p-4">
        <summary className="cursor-pointer text-sm font-medium">Quality</summary>
        <div className="pt-4">
          <QualityPicker
            value={quality}
            onChange={(q) => updatePrefs({ quality: q })}
            viewers={viewers}
          />
        </div>
      </details>
    </div>
  );
}
