import { getQualityPreset, type CaptureSource, type QualitySettings } from "@together/shared";
import { SHARED_AUDIO_CONSTRAINTS, videoConstraints } from "./quality";

export interface DisplayCaptureOptions {
  quality: QualitySettings;
  audio: boolean;
  /** Offer the current tab first in Chrome's picker. */
  preferCurrentTab?: boolean;
  /** Pre-select a surface type in the picker (the user still chooses). */
  surface?: "browser" | "window" | "monitor";
}

export interface DisplayCapture {
  stream: MediaStream;
  source: CaptureSource;
}

export function isDisplayCaptureSupported(): boolean {
  return typeof navigator !== "undefined" && !!navigator.mediaDevices?.getDisplayMedia;
}

/** Maps the captured track's displaySurface to our capture source type. */
export function sourceFromTrack(track: MediaStreamTrack | undefined): CaptureSource {
  const surface = (
    track?.getSettings() as (MediaTrackSettings & { displaySurface?: string }) | undefined
  )?.displaySurface;
  switch (surface) {
    case "browser":
      return "tab";
    case "window":
      return "window";
    case "monitor":
      return "screen";
    default:
      return "unknown";
  }
}

/**
 * Prompts the user to pick a tab, window or screen (requires a user gesture). Shared audio is
 * captured without voice processing; system audio is requested where the platform supports it.
 */
export async function captureDisplay(options: DisplayCaptureOptions): Promise<DisplayCapture> {
  if (!isDisplayCaptureSupported())
    throw new Error("Screen capture is not supported in this browser.");
  const preset = getQualityPreset(options.quality.presetId);
  // Keep playing the captured tab's audio locally (not yet in the DOM typings).
  const audio: MediaTrackConstraints & { suppressLocalAudioPlayback?: boolean } = {
    ...SHARED_AUDIO_CONSTRAINTS,
    suppressLocalAudioPlayback: false,
  };
  // Chrome-specific picker options are not yet in the DOM typings.
  const constraints: DisplayMediaStreamOptions & Record<string, unknown> = {
    video: {
      ...videoConstraints(preset),
      ...(options.surface ? { displaySurface: options.surface } : {}),
    },
    audio: options.audio ? audio : false,
    systemAudio: options.audio ? "include" : "exclude",
    selfBrowserSurface: options.preferCurrentTab ? "include" : "exclude",
    preferCurrentTab: options.preferCurrentTab ?? false,
    surfaceSwitching: "include",
    monitorTypeSurfaces: "include",
  };
  const stream = await navigator.mediaDevices.getDisplayMedia(constraints);
  const [videoTrack] = stream.getVideoTracks();
  return { stream, source: sourceFromTrack(videoTrack) };
}

/** Stops every track of a stream. */
export function stopStream(stream: MediaStream | null | undefined): void {
  stream?.getTracks().forEach((track) => track.stop());
}
