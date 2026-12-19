"use client";

import type { StreamStats } from "@vibe/webrtc";
import { Button } from "@vibe/ui/components/button";
import { Slider } from "@vibe/ui/components/slider";
import { Tooltip } from "@vibe/ui/components/tooltip";
import { cn } from "@vibe/ui/lib/utils";
import {
  ActivityIcon,
  LoaderCircleIcon,
  MaximizeIcon,
  MinimizeIcon,
  PictureInPicture2Icon,
  PlayIcon,
  RectangleHorizontalIcon,
  RotateCwIcon,
  SparklesIcon,
  Volume1Icon,
  Volume2Icon,
  VolumeXIcon,
} from "lucide-react";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { useIdle } from "@/hooks/use-idle";
import { enhancementLabels, useVideoEnhancement } from "@/hooks/use-video-enhancement";
import { formatBitrate } from "@/lib/format";
import { retryViewer } from "@/services/screen-share-service";
import { useDiagnosticsStore } from "@/stores/diagnostics-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useScreenStore } from "@/stores/screen-store";
import { CONTROLS_INSET, useCallStage } from "./call/use-stage";

type PlaybackGate = "playing" | "muted-autoplay" | "needs-gesture";

export function StreamViewer({ presenterName }: { presenterName: string }) {
  const stream = useScreenStore((s) => s.remoteStream);
  const state = useScreenStore((s) => s.viewerState);
  const theater = useScreenStore((s) => s.theater);
  const setScreen = useScreenStore((s) => s.set);
  const volume = usePreferencesStore((s) => s.viewerVolume);
  const enhance = usePreferencesStore((s) => s.viewerEnhancement);
  const updatePrefs = usePreferencesStore((s) => s.update);
  const stats = useDiagnosticsStore((s) => s.inbound);
  // In a call the whole call stage goes full screen, so the cameras stay beside the share.
  const stage = useCallStage();

  const videoRef = useRef<HTMLVideoElement>(null);
  const { ref: containerRef, idle, wake } = useIdle<HTMLDivElement>(3_000);
  const [muted, setMuted] = useState(false);
  const [gate, setGate] = useState<PlaybackGate>("playing");
  const [fullscreen, setFullscreen] = useState(false);
  const [pip, setPip] = useState(false);
  const [showStats, setShowStats] = useState(false);
  const [hasVideo, setHasVideo] = useState(false);
  const pipSupported = typeof document !== "undefined" && document.pictureInPictureEnabled;
  const { canvasRef, mode, visible } = useVideoEnhancement(
    videoRef,
    state === "connected" && hasVideo && gate !== "needs-gesture" ? stream : null,
    { enabled: enhance, pip },
  );
  const enhancement = enhancementLabels[mode];

  // Attach the stream and start playback. Autoplay with sound may be blocked until the
  // viewer interacts with the page: fall back to muted playback and ask to unmute.
  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    if (video.srcObject !== stream) video.srcObject = stream;
    setHasVideo(false);
    if (!stream) return;
    let cancelled = false;
    video.muted = false;
    video
      .play()
      .then(() => !cancelled && setGate("playing"))
      .catch(async (error: unknown) => {
        if (cancelled || !(error instanceof DOMException) || error.name !== "NotAllowedError")
          return;
        video.muted = true;
        try {
          await video.play();
          if (!cancelled) setGate("muted-autoplay");
        } catch {
          if (!cancelled) setGate("needs-gesture");
        }
      });
    return () => {
      cancelled = true;
    };
  }, [stream]);

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    video.volume = volume;
    video.muted = muted || gate === "muted-autoplay";
  }, [volume, muted, gate]);

  useEffect(() => {
    const video = videoRef.current;
    const onFullscreen = () => setFullscreen(document.fullscreenElement === containerRef.current);
    const onEnterPip = () => setPip(true);
    const onLeavePip = () => setPip(false);
    const onFrame = () => setHasVideo(true);
    document.addEventListener("fullscreenchange", onFullscreen);
    video?.addEventListener("enterpictureinpicture", onEnterPip);
    video?.addEventListener("leavepictureinpicture", onLeavePip);
    video?.addEventListener("loadeddata", onFrame);
    return () => {
      document.removeEventListener("fullscreenchange", onFullscreen);
      video?.removeEventListener("enterpictureinpicture", onEnterPip);
      video?.removeEventListener("leavepictureinpicture", onLeavePip);
      video?.removeEventListener("loadeddata", onFrame);
    };
  }, [containerRef]);

  // Leaving theater mode when the viewer unmounts.
  useEffect(() => () => setScreen({ theater: false }), [setScreen]);

  const startWithSound = useCallback(async () => {
    const video = videoRef.current;
    if (!video) return;
    video.muted = false;
    setMuted(false);
    try {
      await video.play();
      setGate("playing");
    } catch {
      setGate("needs-gesture");
    }
  }, []);

  const toggleFullscreen = useCallback(async () => {
    if (stage) return stage.toggleFullscreen();
    if (document.fullscreenElement) await document.exitFullscreen();
    else await containerRef.current?.requestFullscreen();
  }, [containerRef, stage]);
  const isFullscreen = stage ? stage.fullscreen : fullscreen;

  const togglePip = useCallback(async () => {
    const video = videoRef.current;
    if (!video) return;
    if (document.pictureInPictureElement) await document.exitPictureInPicture();
    else await video.requestPictureInPicture();
  }, []);

  const toggleMute = useCallback(() => {
    if (gate === "muted-autoplay") void startWithSound();
    else setMuted((m) => !m);
  }, [gate, startWithSound]);

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.target instanceof HTMLInputElement || event.metaKey || event.ctrlKey || event.altKey)
      return;
    if (event.key === "f") void toggleFullscreen();
    else if (event.key === "m") toggleMute();
    else if (event.key === "t") setScreen({ theater: !theater });
    else return;
    event.preventDefault();
  }

  const effectiveMuted = muted || gate === "muted-autoplay" || volume === 0;
  const VolumeIcon = effectiveMuted ? VolumeXIcon : volume < 0.5 ? Volume1Icon : Volume2Icon;
  const connecting =
    state === "waiting" || state === "connecting" || (state === "connected" && !hasVideo);
  const controlsVisible = !idle || gate !== "playing" || state !== "connected";

  return (
    <div
      ref={containerRef}
      tabIndex={0}
      onKeyDown={onKeyDown}
      onDoubleClick={() => void toggleFullscreen()}
      className={cn(
        "group @container relative flex min-h-64 flex-1 items-center justify-center overflow-hidden bg-black outline-none focus-visible:ring-2 focus-visible:ring-ring",
        theater ? "rounded-none" : "rounded-xl",
        idle && gate === "playing" && "cursor-none",
      )}
      data-testid="stream-viewer"
      data-state={state ?? "idle"}
      aria-label={`${presenterName}’s shared screen`}
    >
      <video
        ref={videoRef}
        className="size-full object-contain"
        playsInline
        autoPlay
        data-testid="remote-video"
      />
      <canvas
        ref={canvasRef}
        aria-hidden="true"
        className={cn(
          "pointer-events-none absolute inset-0 size-full object-contain",
          !visible && "invisible",
        )}
        data-testid="enhanced-video"
        data-mode={mode}
      />

      {connecting && (
        <Overlay testId="viewer-connecting">
          <LoaderCircleIcon className="size-6 animate-spin" />
          <span>Getting {presenterName}’s screen…</span>
        </Overlay>
      )}
      {state === "reconnecting" && (
        <Overlay testId="viewer-reconnecting" translucent>
          <LoaderCircleIcon className="size-6 animate-spin" />
          <span>The connection dropped for a moment. Reconnecting…</span>
        </Overlay>
      )}
      {state === "failed" && (
        <Overlay testId="viewer-failed">
          <span className="font-display text-lg font-semibold">
            Couldn’t show {presenterName}’s screen
          </span>
          <span className="max-w-sm text-sm text-white/70">
            Something on the network is getting in the way. Trying again usually fixes it.
          </span>
          <Button variant="secondary" onClick={() => retryViewer()} data-testid="viewer-retry">
            <RotateCwIcon /> Try again
          </Button>
        </Overlay>
      )}
      {gate === "needs-gesture" && state === "connected" && (
        <Overlay testId="autoplay-prompt" translucent>
          <Button size="lg" onClick={() => void startWithSound()}>
            <PlayIcon /> Start watching
          </Button>
        </Overlay>
      )}
      {gate === "muted-autoplay" && (
        <Button
          className="absolute top-3 left-1/2 -translate-x-1/2"
          variant="overlay"
          size="sm"
          onClick={() => void startWithSound()}
          data-testid="unmute-prompt"
        >
          <VolumeXIcon /> Click to turn on sound
        </Button>
      )}

      {showStats && <StatsOverlay stats={stats} enhancement={enhancement} />}

      <div
        className={cn(
          "absolute inset-x-0 bottom-0 flex items-center gap-1 bg-gradient-to-t from-black/70 to-transparent px-3 pt-8 transition-[opacity,padding] duration-200",
          controlsVisible ? "opacity-100" : "pointer-events-none opacity-0",
        )}
        // Above the call's controls while they float over the bottom of a full-screen call.
        style={{ paddingBottom: `calc(0.75rem + var(${CONTROLS_INSET}, 0px))` }}
        onFocus={wake}
      >
        <Tooltip content={effectiveMuted ? "Unmute (m)" : "Mute (m)"}>
          <Button
            variant="overlay"
            size="icon-sm"
            aria-label={effectiveMuted ? "Unmute" : "Mute"}
            onClick={toggleMute}
            data-testid="mute-toggle"
          >
            <VolumeIcon />
          </Button>
        </Tooltip>
        <Slider
          className="w-24 min-w-0 @min-[480px]:w-32"
          min={0}
          max={1}
          step={0.01}
          value={[effectiveMuted ? 0 : volume]}
          onValueChange={([v]) => {
            if (v === undefined) return;
            updatePrefs({ viewerVolume: v });
            if (v > 0) {
              setMuted(false);
              if (gate === "muted-autoplay") void startWithSound();
            }
          }}
          aria-label="Volume"
          data-testid="volume-slider"
        />
        <div className="flex-1" />
        <Tooltip
          content={
            enhance
              ? `Turn off enhancement · ${enhancement}`
              : "Reduce noise, sharpen and upscale automatically"
          }
        >
          <Button
            variant="overlay"
            size="sm"
            className={cn(
              "px-2 @min-[480px]:px-3",
              visible && "bg-white text-black hover:bg-white/90",
              enhance && !visible && "ring-1 ring-inset ring-white/50",
            )}
            aria-label="Enhance video"
            aria-pressed={enhance}
            onClick={() => updatePrefs({ viewerEnhancement: !enhance })}
            data-testid="enhancement-toggle"
          >
            {mode === "starting" ? <LoaderCircleIcon className="animate-spin" /> : <SparklesIcon />}
            <span className="hidden @min-[480px]:inline">
              {mode === "native" ? "Original" : visible ? "Enhanced" : "Enhance"}
            </span>
          </Button>
        </Tooltip>
        <span role="status" className="sr-only">
          Video enhancement {enhancement}
        </span>
        <Tooltip content="Connection details">
          <Button
            variant="overlay"
            size="icon-sm"
            aria-label="Toggle connection details"
            aria-pressed={showStats}
            onClick={() => setShowStats((v) => !v)}
            data-testid="stats-toggle"
          >
            <ActivityIcon />
          </Button>
        </Tooltip>
        {pipSupported && (
          <Tooltip content={pip ? "Exit picture-in-picture" : "Picture-in-picture"}>
            <Button
              variant="overlay"
              size="icon-sm"
              aria-label="Picture-in-picture"
              aria-pressed={pip}
              onClick={() => void togglePip()}
              data-testid="pip-toggle"
            >
              <PictureInPicture2Icon />
            </Button>
          </Tooltip>
        )}
        <Tooltip content={theater ? "Exit theater mode (t)" : "Theater mode (t)"}>
          <Button
            variant="overlay"
            size="icon-sm"
            aria-label="Theater mode"
            aria-pressed={theater}
            onClick={() => setScreen({ theater: !theater })}
            data-testid="theater-toggle"
          >
            <RectangleHorizontalIcon />
          </Button>
        </Tooltip>
        <Tooltip content={isFullscreen ? "Exit full screen (f)" : "Full screen (f)"}>
          <Button
            variant="overlay"
            size="icon-sm"
            aria-label="Full screen"
            aria-pressed={isFullscreen}
            onClick={() => void toggleFullscreen()}
            data-testid="fullscreen-toggle"
          >
            {isFullscreen ? <MinimizeIcon /> : <MaximizeIcon />}
          </Button>
        </Tooltip>
      </div>
    </div>
  );
}

function Overlay({
  children,
  testId,
  translucent,
}: {
  children: ReactNode;
  testId: string;
  translucent?: boolean;
}) {
  return (
    <div
      className={cn(
        "absolute inset-0 flex flex-col items-center justify-center gap-3 p-6 text-center text-sm text-white",
        translucent ? "bg-black/50" : "bg-black",
      )}
      data-testid={testId}
      role="status"
    >
      {children}
    </div>
  );
}

function StatsOverlay({ stats, enhancement }: { stats: StreamStats | null; enhancement: string }) {
  const video = stats?.video;
  const rows: Array<[string, string]> = [
    ["Resolution", video?.width && video.height ? `${video.width}×${video.height}` : "—"],
    ["Frame rate", video?.fps != null ? `${Math.round(video.fps)} FPS` : "—"],
    ["Enhancement", enhancement],
    ["Video bitrate", formatBitrate(video?.bitrateKbps)],
    ["Audio bitrate", formatBitrate(stats?.audio?.bitrateKbps)],
    [
      "Packet loss",
      video?.packetLossPercent != null ? `${video.packetLossPercent.toFixed(1)}%` : "—",
    ],
    ["Jitter", video?.jitterMs != null ? `${Math.round(video.jitterMs)} ms` : "—"],
    ["Round trip", stats?.rttMs != null ? `${Math.round(stats.rttMs)} ms` : "—"],
    ["Dropped frames", video?.framesDropped != null ? String(video.framesDropped) : "—"],
    ["Codec", [video?.codec, stats?.audio?.codec].filter(Boolean).join(" / ") || "—"],
    [
      "Connection",
      stats
        ? stats.connectionType === "relay"
          ? "Relayed (TURN)"
          : stats.connectionType === "direct"
            ? "Direct"
            : "—"
        : "—",
    ],
  ];
  return (
    <dl
      className="absolute top-3 left-3 grid max-w-[calc(100%-1.5rem)] grid-cols-[auto_auto] gap-x-4 gap-y-0.5 rounded-lg bg-black/70 p-3 font-mono text-[11px] text-white backdrop-blur-sm"
      data-testid="stats-overlay"
    >
      {rows.map(([label, value]) => (
        <div key={label} className="contents">
          <dt className="text-white/60">{label}</dt>
          <dd className="tabular-nums">{value}</dd>
        </div>
      ))}
    </dl>
  );
}
