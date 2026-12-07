"use client";

import type { QualitySettings } from "@together/shared";
import { Badge } from "@together/ui/components/badge";
import { Button } from "@together/ui/components/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@together/ui/components/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@together/ui/components/dropdown-menu";
import { Label } from "@together/ui/components/label";
import { Switch } from "@together/ui/components/switch";
import {
  EyeIcon,
  EyeOffIcon,
  LoaderCircleIcon,
  MonitorOffIcon,
  RefreshCwIcon,
  Settings2Icon,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { errorMessage } from "@/lib/errors";
import { formatBitrate } from "@/lib/format";
import {
  changeSource,
  setShareAudio,
  stopSharing,
  updateQuality,
} from "@/services/screen-share-service";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useParticipantStore } from "@/stores/room-store";
import { usePeerStore, useScreenStore } from "@/stores/screen-store";
import { useCallStage } from "./call/use-stage";
import { QualityPicker } from "./quality-picker";

const SOURCE_LABELS = {
  tab: "a browser tab",
  window: "a window",
  screen: "your screen",
  unknown: "your screen",
} as const;

const PEER_STATE_LABELS: Record<RTCPeerConnectionState, string> = {
  new: "Connecting",
  connecting: "Connecting",
  connected: "Watching",
  disconnected: "Reconnecting",
  failed: "Connection failed",
  closed: "Disconnected",
};

async function run(action: () => Promise<unknown>) {
  try {
    await action();
  } catch (error) {
    if (error instanceof DOMException && error.name === "NotAllowedError") return;
    toast.error(errorMessage(error));
  }
}

/**
 * The presenter's own view of their share. On its own it is a page with the preview and the
 * stream settings. On the call stage (beside the cameras, and in full screen) it is compact:
 * the preview fills the space and the settings open in a dialog.
 */
export function PresenterView() {
  const stream = useScreenStore((s) => s.localStream);
  const source = useScreenStore((s) => s.localSource);
  const starting = useScreenStore((s) => s.starting);
  const onStage = useCallStage() !== null;
  const [preview, setPreview] = useState(true);
  const videoRef = useRef<HTMLVideoElement>(null);

  useEffect(() => {
    if (videoRef.current && videoRef.current.srcObject !== stream)
      videoRef.current.srcObject = stream;
  }, [stream, preview, onStage]);

  if (starting || !stream) {
    return (
      <div
        className="flex flex-1 items-center justify-center gap-2 text-sm text-muted-foreground"
        data-testid="presenter-starting"
      >
        <LoaderCircleIcon className="size-4 animate-spin" /> Waiting for you to choose what to
        share…
      </div>
    );
  }

  const header = (
    <div className="flex flex-wrap items-center justify-between gap-2">
      <div className="flex min-w-0 items-center gap-2">
        <Badge variant="destructive" className="gap-1.5">
          <span className="size-1.5 animate-pulse rounded-full bg-white" aria-hidden="true" /> Live
        </Badge>
        <span className="truncate text-sm">
          You’re sharing {SOURCE_LABELS[source ?? "unknown"]}
        </span>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        {onStage && <SettingsDialog />}
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="outline" size="sm" data-testid="change-source">
              <RefreshCwIcon /> Change source
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem onSelect={() => void run(() => changeSource({ surface: "browser" }))}>
              Browser tab
            </DropdownMenuItem>
            <DropdownMenuItem onSelect={() => void run(() => changeSource({ surface: "window" }))}>
              Window
            </DropdownMenuItem>
            <DropdownMenuItem onSelect={() => void run(() => changeSource({ surface: "monitor" }))}>
              Entire screen
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
        <Button
          variant="destructive"
          size="sm"
          onClick={() => void run(stopSharing)}
          data-testid="stop-sharing"
        >
          <MonitorOffIcon /> Stop sharing
        </Button>
      </div>
    </div>
  );

  const previewToggle = (
    <Button
      variant="overlay"
      size="sm"
      className="absolute top-3 right-3"
      onClick={() => setPreview((v) => !v)}
      aria-pressed={!preview}
      data-testid="preview-toggle"
    >
      {preview ? <EyeOffIcon /> : <EyeIcon />} {preview ? "Hide preview" : "Show preview"}
    </Button>
  );

  if (onStage) {
    return (
      <div
        className="flex min-h-0 flex-1 flex-col gap-2"
        data-testid="presenter-view"
        data-compact="true"
      >
        {header}
        <div className="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden rounded-xl border bg-black">
          {preview ? (
            <video
              ref={videoRef}
              className="absolute inset-0 size-full object-contain"
              autoPlay
              muted
              playsInline
              data-testid="local-preview"
            />
          ) : (
            <span className="text-sm text-white/60">Preview hidden</span>
          )}
          {previewToggle}
        </div>
      </div>
    );
  }

  return (
    <div
      className="mx-auto flex w-full max-w-5xl flex-col gap-4"
      data-testid="presenter-view"
      data-compact="false"
    >
      {header}
      <div className="relative overflow-hidden rounded-xl border bg-black">
        {preview ? (
          <video
            ref={videoRef}
            className="aspect-video w-full object-contain"
            autoPlay
            muted
            playsInline
            data-testid="local-preview"
          />
        ) : (
          <div className="flex aspect-video items-center justify-center text-sm text-white/60">
            Preview hidden
          </div>
        )}
        {previewToggle}
      </div>
      <div className="grid gap-4 lg:grid-cols-[1fr_18rem]">
        <StreamSettings />
        <ViewerList />
      </div>
    </div>
  );
}

/** Stream settings and viewers, opened from the compact view on the call stage. */
function SettingsDialog() {
  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button variant="outline" size="sm" data-testid="stream-settings">
          <Settings2Icon /> Settings
        </Button>
      </DialogTrigger>
      <DialogContent className="max-w-2xl" data-testid="stream-settings-dialog">
        <DialogHeader>
          <DialogTitle>Stream settings</DialogTitle>
          <DialogDescription>Changes apply to the live stream right away.</DialogDescription>
        </DialogHeader>
        <StreamSettings />
        <ViewerList />
      </DialogContent>
    </Dialog>
  );
}

function StreamSettings() {
  const hasAudio = useScreenStore((s) => s.hasAudio);
  const audioEnabled = useScreenStore((s) => s.audioEnabled);
  const shareAudioPref = usePreferencesStore((s) => s.shareAudio);
  const quality = usePreferencesStore((s) => s.quality);
  const viewers = usePeerStore((s) => s.peers.length);
  return (
    <section className="flex flex-col gap-4 rounded-lg border p-4" aria-label="Stream settings">
      <div className="flex items-start justify-between gap-4">
        <div className="flex flex-col gap-1">
          <Label htmlFor="presenter-audio">Share audio</Label>
          <p className="text-xs text-muted-foreground" data-testid="audio-status">
            {hasAudio
              ? audioEnabled
                ? "Viewers hear the shared audio."
                : "Audio is muted for viewers."
              : shareAudioPref
                ? "No audio was captured. To include it, share a tab and keep “Share tab audio” on in the picker."
                : "Audio sharing is off. Turn it on, then change the source to capture audio."}
          </p>
        </div>
        <Switch
          id="presenter-audio"
          checked={hasAudio ? audioEnabled : shareAudioPref}
          onCheckedChange={setShareAudio}
          data-testid="presenter-audio"
        />
      </div>
      <QualityPicker
        value={quality}
        onChange={(q: QualitySettings) => void run(() => updateQuality(q))}
        viewers={viewers}
      />
    </section>
  );
}

function ViewerList() {
  const peers = usePeerStore((s) => s.peers);
  const participants = useParticipantStore((s) => s.participants);
  return (
    <section
      className="flex flex-col gap-2 rounded-lg border p-4"
      aria-labelledby="viewers-heading"
    >
      <h3 id="viewers-heading" className="text-sm font-semibold">
        Viewers
      </h3>
      {peers.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          Nobody else is here yet. Invite someone to start watching.
        </p>
      ) : (
        <ul className="flex flex-col gap-2" data-testid="viewer-list">
          {peers.map((peer) => {
            const name =
              participants.find((p) => p.id === peer.address.participantId)?.displayName ??
              "Viewer";
            const video = peer.stats?.video;
            return (
              <li
                key={`${peer.address.participantId}:${peer.address.client}`}
                className="flex flex-col gap-0.5 text-sm"
                data-testid="viewer-peer"
                data-state={peer.state}
              >
                <span className="flex items-center justify-between gap-2">
                  <span className="truncate font-medium">{name}</span>
                  <span className="text-xs text-muted-foreground">
                    {PEER_STATE_LABELS[peer.state]}
                  </span>
                </span>
                {peer.state === "connected" && video && (
                  <span className="text-xs text-muted-foreground tabular-nums">
                    {video.width && video.height ? `${video.height}p` : "—"} ·{" "}
                    {video.fps != null ? `${Math.round(video.fps)} FPS` : "—"} ·{" "}
                    {formatBitrate(video.bitrateKbps)}
                    {video.qualityLimitationReason &&
                      video.qualityLimitationReason !== "none" &&
                      ` · limited by ${video.qualityLimitationReason}`}
                  </span>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
