"use client";

import { useEffect, useRef, useState, type RefObject } from "react";
import type { Level, Profile, VideoFit } from "@/lib/video-enhancement/quality";

export const enhancementLabels = {
  off: "Off",
  starting: "Starting…",
  pip: "Original video in picture-in-picture",
  native: "Original video · enhancement unavailable",
  filters: "GPU filters",
  s: "WebSR Small + GPU filters",
  m: "WebSR Medium + GPU filters",
  l: "WebSR Large + GPU filters",
};

/** What the camera pipeline does at each level. */
export const cameraEnhancementLabels: Record<Status, string> = {
  ...enhancementLabels,
  filters: "Noise reduction and low-light boost",
  s: "WebSR Small upscaling, noise reduction and low-light boost",
  m: "WebSR Medium upscaling, noise reduction and low-light boost",
  l: "WebSR Large upscaling, noise reduction and low-light boost",
};

type Status = keyof typeof enhancementLabels;

export function useVideoEnhancement(
  videoRef: RefObject<HTMLVideoElement | null>,
  stream: MediaStream | null,
  {
    enabled,
    pip = false,
    profile = "share",
    fit = "contain",
  }: {
    enabled: boolean;
    pip?: boolean;
    profile?: Profile;
    fit?: VideoFit;
  },
) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [status, setStatus] = useState<Status>("off");

  useEffect(() => {
    const video = videoRef.current;
    const canvas = canvasRef.current;
    if (!enabled || pip || !stream || !video || !canvas) return;

    let current: AbortController | undefined;
    const restart = () => {
      current?.abort();
      setStatus("starting");
      if (document.hidden) return;
      const controller = new AbortController();
      current = controller;
      let last: Level | undefined;
      const report = (level: Level) => {
        if (!controller.signal.aborted && level !== last) setStatus(level);
        last = level;
      };
      void import("@/lib/video-enhancement/renderer")
        .then(({ startRenderer }) => {
          if (!controller.signal.aborted)
            return startRenderer(video, canvas, controller, report, profile, fit);
        })
        .catch(() => {
          report("native");
          controller.abort();
        });
    };
    restart();
    document.addEventListener("visibilitychange", restart);
    return () => {
      document.removeEventListener("visibilitychange", restart);
      current?.abort();
      setStatus("off");
    };
  }, [enabled, pip, stream, videoRef, profile, fit]);

  const mode: Status = !enabled
    ? "off"
    : pip
      ? "pip"
      : !stream || status === "off"
        ? "starting"
        : status;
  const visible = mode === "filters" || mode === "s" || mode === "m" || mode === "l";
  return { canvasRef, mode, visible };
}
