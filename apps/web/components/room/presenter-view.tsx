"use client";

import type { QualitySettings } from "@together/shared";
import { Badge } from "@together/ui/components/badge";
import { Button } from "@together/ui/components/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@together/ui/components/dropdown-menu";
import { Label } from "@together/ui/components/label";
import { Switch } from "@together/ui/components/switch";
import type { PeerInfo } from "@together/webrtc";
import { EyeIcon, EyeOffIcon, LoaderCircleIcon, MonitorOffIcon, RefreshCwIcon } from "lucide-react";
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

export function PresenterView() {
  const stream = useScreenStore((s) => s.localStream);
  const source = useScreenStore((s) => s.localSource);
  const starting = useScreenStore((s) => s.starting);
  const hasAudio = useScreenStore((s) => s.hasAudio);
  const audioEnabled = useScreenStore((s) => s.audioEnabled);
  const shareAudioPref = usePreferencesStore((s) => s.shareAudio);
  const quality = usePreferencesStore((s) => s.quality);
  const peers = usePeerStore((s) => s.peers);
  const [preview, setPreview] = useState(true);
  const videoRef = useRef<HTMLVideoElement>(null);

  useEffect(() => {
    if (videoRef.current && videoRef.current.srcObject !== stream)
      videoRef.current.srcObject = stream;
  }, [stream, preview]);

  async function run(action: () => Promise<unknown>) {
    try {
      await action();
    } catch (error) {
      if (error instanceof DOMException && error.name === "NotAllowedError") return;
      toast.error(errorMessage(error));
    }
  }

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

  return (
    <div className="mx-auto flex w-full max-w-5xl flex-col gap-4" data-testid="presenter-view">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <Badge variant="destructive" className="gap-1.5">
            <span className="size-1.5 animate-pulse rounded-full bg-white" aria-hidden="true" />{" "}
            Live
          </Badge>
          <span className="text-sm">You’re sharing {SOURCE_LABELS[source ?? "unknown"]}</span>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="outline" size="sm" data-testid="change-source">
                <RefreshCwIcon /> Change source
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem
                onSelect={() => void run(() => changeSource({ surface: "browser" }))}
              >
                Browser tab
              </DropdownMenuItem>
              <DropdownMenuItem
                onSelect={() => void run(() => changeSource({ surface: "window" }))}
              >
                Window
              </DropdownMenuItem>
              <DropdownMenuItem
                onSelect={() => void run(() => changeSource({ surface: "monitor" }))}
              >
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
      </div>

      <div className="grid gap-4 lg:grid-cols-[1fr_18rem]">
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
            viewers={peers.length}
          />
        </section>
        <ViewerList peers={peers} />
      </div>
    </div>
  );
}

function ViewerList({ peers }: { peers: PeerInfo[] }) {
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
