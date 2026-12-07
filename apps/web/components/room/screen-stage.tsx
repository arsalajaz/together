"use client";

import { Badge } from "@together/ui/components/badge";
import { Button } from "@together/ui/components/button";
import { isDisplayCaptureSupported } from "@together/webrtc";
import { MonitorOffIcon, VolumeXIcon } from "lucide-react";
import { useSyncExternalStore, type ReactNode } from "react";
import { toast } from "sonner";
import { Avatar } from "@/components/avatar";
import { CouchScene } from "@/components/illustrations";
import { useAlone, useIsOwner, useRoomClient } from "@/hooks/use-room";
import { errorMessage } from "@/lib/errors";
import { useConnectionStore } from "@/stores/connection-store";
import { useDiagnosticsStore } from "@/stores/diagnostics-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { useScreenStore } from "@/stores/screen-store";
import { InviteCard } from "./invite-card";
import { PresenterView } from "./presenter-view";
import { SharePicker } from "./share-picker";
import { StreamViewer } from "./stream-viewer";

const SOURCE_LABELS = {
  tab: "a browser tab",
  window: "a window",
  screen: "their screen",
  unknown: "their screen",
} as const;

const noopSubscribe = () => () => undefined;

export function ScreenStage() {
  const client = useRoomClient();
  const screen = useRoomStore((s) => s.room?.screen);
  const me = useConnectionStore((s) => s.participantId);
  const presentingHere = useScreenStore((s) => s.presenting || s.starting);
  const isOwner = useIsOwner();
  const alone = useAlone();
  const presenterName = useParticipantStore(
    (s) => s.participants.find((p) => p.id === screen?.presenterId)?.displayName ?? "Someone",
  );
  // Capture support is only known in the browser.
  const captureSupported = useSyncExternalStore(
    noopSubscribe,
    isDisplayCaptureSupported,
    () => true,
  );
  if (!screen) return null;

  const live = screen.status === "live";
  const mine = live && screen.presenterId === me;

  async function stopRemoteShare() {
    if (!screen?.sessionId) return;
    try {
      await client.request("screen:stop", { sessionId: screen.sessionId });
    } catch (error) {
      toast.error(errorMessage(error));
    }
  }

  if (presentingHere && (!live || mine)) return <PresenterView />;

  if (mine && screen.presenterClient === "extension") {
    return (
      <Centered>
        <CouchScene className="max-w-56" />
        <h2 className="font-display text-2xl font-semibold">You’re sharing a tab</h2>
        <p className="max-w-md text-muted-foreground">
          Everyone is watching the tab you shared with the Together extension. To share a different
          tab, use the extension’s button in your browser toolbar.
        </p>
        <Button variant="destructive" onClick={() => void stopRemoteShare()}>
          <MonitorOffIcon /> Stop sharing
        </Button>
      </Centered>
    );
  }

  if (live && !mine) {
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-2" data-testid="viewer-stage">
        <div className="flex items-center justify-between gap-2 text-sm">
          <span
            className="flex min-w-0 items-center gap-2 text-muted-foreground"
            data-testid="presenter-label"
          >
            <Avatar name={presenterName} className="size-6 text-[10px]" />
            <span className="truncate">
              <span className="font-medium text-foreground">{presenterName}</span> is sharing{" "}
              {SOURCE_LABELS[screen.source ?? "unknown"]}
            </span>
            {!screen.audio && (
              <Badge variant="secondary" className="shrink-0">
                <VolumeXIcon /> No sound
              </Badge>
            )}
          </span>
          <LiveQuality />
          {isOwner && (
            <Button variant="ghost" size="sm" onClick={() => void stopRemoteShare()}>
              <MonitorOffIcon /> <span className="max-sm:hidden">Stop their share</span>
              <span className="sr-only sm:hidden">Stop their share</span>
            </Button>
          )}
        </div>
        <StreamViewer presenterName={presenterName} />
      </div>
    );
  }

  if (!captureSupported) {
    return (
      <div className="mx-auto flex w-full max-w-3xl flex-1 flex-col justify-center gap-6">
        {alone && <InviteCard />}
        <Centered>
          <CouchScene variant={alone ? "empty" : "together"} className="max-w-56" />
          <h2 className="font-display text-2xl font-semibold">Nothing’s on yet</h2>
          <p className="max-w-md text-muted-foreground">
            As soon as someone shares their screen, it shows up right here. Sharing needs a
            computer, but you can watch and talk from this device.
          </p>
        </Centered>
      </div>
    );
  }

  return <SharePicker />;
}

/** Actual received resolution and frame rate (from getStats), with connection details on. */
function LiveQuality() {
  const video = useDiagnosticsStore((s) => s.inbound?.video);
  const details = usePreferencesStore((s) => s.showDiagnostics);
  if (!details || !video?.height) return null;
  return (
    <span
      className="ml-auto shrink-0 font-mono text-xs text-muted-foreground tabular-nums"
      data-testid="live-quality"
    >
      {video.height}p{video.fps != null ? ` · ${Math.round(video.fps)} FPS` : ""}
    </span>
  );
}

export function Centered({ children }: { children: ReactNode }) {
  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center">
      {children}
    </div>
  );
}
