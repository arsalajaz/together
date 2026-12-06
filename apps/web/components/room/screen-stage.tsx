"use client";

import { Button } from "@together/ui/components/button";
import { isDisplayCaptureSupported } from "@together/webrtc";
import { MonitorOffIcon } from "lucide-react";
import { useSyncExternalStore, type ReactNode } from "react";
import { toast } from "sonner";
import { useIsOwner, useRoomClient } from "@/hooks/use-room";
import { errorMessage } from "@/lib/errors";
import { useConnectionStore } from "@/stores/connection-store";
import { useDiagnosticsStore } from "@/stores/diagnostics-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { useScreenStore } from "@/stores/screen-store";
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
        <h2 className="text-lg font-semibold">You’re sharing from the extension</h2>
        <p className="max-w-md text-sm text-muted-foreground">
          Your browser tab is being shared through the Together extension. Use the extension popup
          to change it.
        </p>
        <Button variant="destructive" onClick={() => void stopRemoteShare()}>
          Stop sharing
        </Button>
      </Centered>
    );
  }

  if (live && !mine) {
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-2" data-testid="viewer-stage">
        <div className="flex items-center justify-between gap-2 text-sm">
          <span className="truncate text-muted-foreground" data-testid="presenter-label">
            <span className="font-medium text-foreground">{presenterName}</span> is sharing{" "}
            {SOURCE_LABELS[screen.source ?? "unknown"]}
            {!screen.audio && " (no audio)"}
          </span>
          <LiveQuality />
          {isOwner && (
            <Button variant="ghost" size="sm" onClick={() => void stopRemoteShare()}>
              <MonitorOffIcon /> End share
            </Button>
          )}
        </div>
        <StreamViewer presenterName={presenterName} />
      </div>
    );
  }

  if (!captureSupported) {
    return (
      <Centered>
        <h2 className="text-lg font-semibold">Nothing is being shared yet</h2>
        <p className="max-w-md text-sm text-muted-foreground">
          This browser can’t share its screen, but you can watch when someone else shares. Screen
          sharing works in desktop Chrome, Edge and Firefox.
        </p>
      </Centered>
    );
  }

  return <SharePicker />;
}

/** Actual received resolution and frame rate (from getStats). */
function LiveQuality() {
  const video = useDiagnosticsStore((s) => s.inbound?.video);
  if (!video?.height) return null;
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
