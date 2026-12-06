import {
  effectiveMaxBitrateKbps,
  getQualityPreset,
  type QualityPreset,
  type QualitySettings,
  type StreamPriority,
} from "@together/shared";

/** Audio bitrate for shared media (stereo Opus). Kept high-priority during degradation. */
export const SHARED_AUDIO_BITRATE_BPS = 192_000;

/** Video constraints for getDisplayMedia / applyConstraints. Targets, not guarantees. */
export function videoConstraints(preset: QualityPreset): MediaTrackConstraints {
  return {
    width: { ideal: preset.width, max: preset.width },
    height: { ideal: preset.height, max: preset.height },
    frameRate: { ideal: preset.frameRate, max: preset.frameRate },
  };
}

/** Audio constraints for shared media: no voice processing, stereo when available. */
export const SHARED_AUDIO_CONSTRAINTS: MediaTrackConstraints = {
  echoCancellation: false,
  noiseSuppression: false,
  autoGainControl: false,
  channelCount: { ideal: 2 },
  sampleRate: { ideal: 48_000 },
};

export function degradationPreferenceFor(priority: StreamPriority): RTCDegradationPreference {
  switch (priority) {
    case "motion":
      return "maintain-framerate";
    case "clarity":
      return "maintain-resolution";
    case "balanced":
      return "balanced";
  }
}

export function contentHintFor(priority: StreamPriority): string {
  switch (priority) {
    case "motion":
      return "motion";
    case "clarity":
      return "detail";
    case "balanced":
      return "";
  }
}

export interface VideoEncodingPlan {
  maxBitrate: number;
  maxFramerate: number;
  scaleResolutionDownBy: number;
  degradationPreference: RTCDegradationPreference;
}

/** Computes encoder parameters from quality settings and the captured track's real size. */
export function planVideoEncoding(
  settings: QualitySettings,
  captured: { width?: number; height?: number },
): VideoEncodingPlan {
  const preset = getQualityPreset(settings.presetId);
  const sourceHeight = captured.height ?? preset.height;
  const sourceWidth = captured.width ?? preset.width;
  // Downscale only; never ask the encoder to upscale.
  const scale = Math.max(1, sourceHeight / preset.height, sourceWidth / preset.width);
  return {
    maxBitrate: effectiveMaxBitrateKbps(settings) * 1000,
    maxFramerate: preset.frameRate,
    scaleResolutionDownBy: Math.round(scale * 100) / 100,
    degradationPreference: degradationPreferenceFor(settings.priority),
  };
}

/** Applies capture constraints and content hint to a video track. */
export async function applyTrackQuality(
  track: MediaStreamTrack,
  settings: QualitySettings,
): Promise<void> {
  const preset = getQualityPreset(settings.presetId);
  track.contentHint = contentHintFor(settings.priority);
  try {
    await track.applyConstraints(videoConstraints(preset));
  } catch {
    // Some capture sources cannot be reconfigured; the encoder parameters still apply.
  }
}

/** Applies encoder parameters to a video sender (bitrate, frame rate, scaling, degradation). */
export async function applyVideoSenderQuality(
  sender: RTCRtpSender,
  settings: QualitySettings,
): Promise<void> {
  const track = sender.track;
  const captured = track?.getSettings() ?? {};
  const plan = planVideoEncoding(settings, { width: captured.width, height: captured.height });
  const params = sender.getParameters();
  if (!params.encodings || params.encodings.length === 0) params.encodings = [{}];
  for (const encoding of params.encodings) {
    encoding.maxBitrate = plan.maxBitrate;
    encoding.maxFramerate = plan.maxFramerate;
    encoding.scaleResolutionDownBy = plan.scaleResolutionDownBy;
  }
  const withPreference = {
    ...params,
    degradationPreference: plan.degradationPreference,
  } as RTCRtpSendParameters;
  try {
    await sender.setParameters(withPreference);
  } catch {
    // degradationPreference is not supported everywhere: retry without it.
    await sender.setParameters(params);
  }
}

/** Gives shared audio a high bitrate and network priority so it survives congestion. */
export async function applyAudioSenderQuality(sender: RTCRtpSender): Promise<void> {
  const params = sender.getParameters();
  if (!params.encodings || params.encodings.length === 0) params.encodings = [{}];
  for (const encoding of params.encodings) {
    encoding.maxBitrate = SHARED_AUDIO_BITRATE_BPS;
    encoding.priority = "high";
    encoding.networkPriority = "high";
  }
  try {
    await sender.setParameters(params);
  } catch {
    // Not fatal: the default Opus configuration is used.
  }
}

/** Upload bandwidth the presenter needs for `viewers` peer-to-peer viewers, in kbps. */
export function presenterUploadKbps(settings: QualitySettings, viewers: number): number {
  return (
    (effectiveMaxBitrateKbps(settings) + SHARED_AUDIO_BITRATE_BPS / 1000) * Math.max(0, viewers)
  );
}
