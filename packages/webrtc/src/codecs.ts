import type { QualityPreset, VideoCodecPreference } from "@vibe/shared";

export interface CodecLike {
  mimeType: string;
  clockRate?: number;
  sdpFmtpLine?: string;
}

const MIME: Record<Exclude<VideoCodecPreference, "auto">, string> = {
  h264: "video/h264",
  vp8: "video/vp8",
  vp9: "video/vp9",
  av1: "video/av1",
};

/** Canonical content types for the Media Capabilities API. */
const CONTENT_TYPE: Record<Exclude<VideoCodecPreference, "auto">, string> = {
  h264: "video/H264",
  vp8: "video/VP8",
  vp9: "video/VP9",
  av1: "video/AV1",
};

/** Codec families supported by this browser for sending video. */
export function supportedVideoCodecs(
  capabilities: readonly CodecLike[] | null | undefined,
): Array<Exclude<VideoCodecPreference, "auto">> {
  if (!capabilities) return [];
  const mimes = new Set(capabilities.map((c) => c.mimeType.toLowerCase()));
  return (Object.keys(MIME) as Array<keyof typeof MIME>).filter((key) => mimes.has(MIME[key]));
}

export function browserVideoCodecs(): Array<Exclude<VideoCodecPreference, "auto">> {
  if (typeof RTCRtpSender === "undefined" || !RTCRtpSender.getCapabilities) return [];
  return supportedVideoCodecs(RTCRtpSender.getCapabilities("video")?.codecs);
}

/**
 * Reorders codec capabilities so the preferred families come first. Every supported codec is
 * kept, so negotiation still falls back when the remote peer lacks the preferred one.
 */
export function orderCodecs<T extends CodecLike>(
  codecs: readonly T[],
  preferred: ReadonlyArray<Exclude<VideoCodecPreference, "auto">>,
): T[] {
  const rank = (codec: T): number => {
    const mime = codec.mimeType.toLowerCase();
    const index = preferred.findIndex((p) => MIME[p] === mime);
    if (index !== -1) return index;
    // Keep resilience codecs (rtx, red, ulpfec, flexfec) after media codecs.
    if (/(rtx|red|ulpfec|flexfec)$/.test(mime)) return preferred.length + 2;
    return preferred.length + 1;
  };
  return [...codecs]
    .map((codec, index) => ({ codec, index }))
    .sort((a, b) => rank(a.codec) - rank(b.codec) || a.index - b.index)
    .map((x) => x.codec);
}

/**
 * Ranks codecs for "auto" mode: codecs the browser reports as power-efficient (hardware
 * encoded) and smooth at the target resolution come first.
 */
export async function rankCodecsForHardware(
  preset: QualityPreset,
  requireSmooth = false,
): Promise<Array<Exclude<VideoCodecPreference, "auto">>> {
  const supported = browserVideoCodecs();
  const capabilities = typeof navigator !== "undefined" ? navigator.mediaCapabilities : undefined;
  if (!capabilities?.encodingInfo || supported.length === 0) return [];
  // Order among equals: VP9 and AV1 compress screen content well; H.264 is widely hardware-encoded.
  const baseline: Array<Exclude<VideoCodecPreference, "auto">> = ["vp9", "h264", "av1", "vp8"];
  const results = await Promise.all(
    baseline
      .filter((codec) => supported.includes(codec))
      .map(async (codec) => {
        try {
          const info = await capabilities.encodingInfo({
            type: "webrtc",
            video: {
              contentType: CONTENT_TYPE[codec],
              width: preset.width,
              height: preset.height,
              bitrate: preset.maxBitrateKbps * 1000,
              framerate: preset.frameRate,
            },
          });
          return {
            codec,
            score:
              requireSmooth && !(info.supported && info.smooth && info.powerEfficient)
                ? 0
                : (info.supported ? 1 : 0) + (info.powerEfficient ? 2 : 0) + (info.smooth ? 1 : 0),
          };
        } catch {
          return { codec, score: 0 };
        }
      }),
  );
  return results
    .sort((a, b) => b.score - a.score)
    .filter((r) => r.score >= 3)
    .map((r) => r.codec);
}

/** Applies codec preferences to a video transceiver when the browser supports it. */
export function applyCodecPreferences(
  transceiver: RTCRtpTransceiver,
  preferred: ReadonlyArray<Exclude<VideoCodecPreference, "auto">>,
): void {
  if (typeof transceiver.setCodecPreferences !== "function") return;
  if (preferred.length === 0) {
    // An empty list restores the browser's default order (e.g. switching back to Automatic).
    try {
      transceiver.setCodecPreferences([]);
    } catch {
      // Ignore: the default order stays in place.
    }
    return;
  }
  const capabilities =
    RTCRtpReceiver.getCapabilities?.("video")?.codecs ??
    RTCRtpSender.getCapabilities?.("video")?.codecs;
  if (!capabilities) return;
  try {
    transceiver.setCodecPreferences(orderCodecs(capabilities, preferred));
  } catch {
    // Some codec lists are rejected by older browsers; fall back to the default order.
  }
}
