"use client";

import {
  QUALITY_PRESETS,
  effectiveMaxBitrateKbps,
  type QualityPresetId,
  type QualitySettings,
  type StreamPriority,
  type VideoCodecPreference,
} from "@together/shared";
import { Label } from "@together/ui/components/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@together/ui/components/select";
import { browserVideoCodecs, presenterUploadKbps } from "@together/webrtc";
import { useSyncExternalStore } from "react";
import { formatBitrate } from "@/lib/format";

const PRIORITY_LABELS: Record<StreamPriority, string> = {
  balanced: "Balanced",
  motion: "Smooth motion (video, games)",
  clarity: "Sharp detail (text, slides)",
};

const CODEC_LABELS: Record<VideoCodecPreference, string> = {
  auto: "Automatic",
  h264: "H.264",
  vp8: "VP8",
  vp9: "VP9",
  av1: "AV1",
};

const SERVER_CODECS: VideoCodecPreference[] = ["auto"];
let browserCodecs: VideoCodecPreference[] | null = null;
const getCodecs = () => (browserCodecs ??= ["auto", ...browserVideoCodecs()]);
const noopSubscribe = () => () => undefined;

const BITRATE_CAPS = [1_000, 2_500, 4_000, 6_000, 8_000, 12_000, 16_000, 20_000];

interface QualityPickerProps {
  value: QualitySettings;
  onChange: (value: QualitySettings) => void;
  /** Number of viewers, for the upload estimate. */
  viewers: number;
  disabled?: boolean;
}

/** Stream quality targets. Actual quality adapts to the network, device and capture source. */
export function QualityPicker({ value, onChange, viewers, disabled }: QualityPickerProps) {
  // Codec support is only known in the browser.
  const codecs = useSyncExternalStore(noopSubscribe, getCodecs, () => SERVER_CODECS);
  const presetMax = QUALITY_PRESETS.find((p) => p.id === value.presetId)?.maxBitrateKbps ?? 0;
  const perViewer = effectiveMaxBitrateKbps(value);
  const total = presenterUploadKbps(value, Math.max(1, viewers));

  return (
    <div className="grid gap-3 sm:grid-cols-2" data-testid="quality-picker">
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="quality-preset">Resolution &amp; frame rate</Label>
        <Select
          value={value.presetId}
          onValueChange={(v) => onChange({ ...value, presetId: v as QualityPresetId })}
          disabled={disabled}
        >
          <SelectTrigger id="quality-preset" data-testid="quality-preset">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {QUALITY_PRESETS.map((p) => (
              <SelectItem key={p.id} value={p.id}>
                {p.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="quality-priority">Optimize for</Label>
        <Select
          value={value.priority}
          onValueChange={(v) => onChange({ ...value, priority: v as StreamPriority })}
          disabled={disabled}
        >
          <SelectTrigger id="quality-priority">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {(Object.keys(PRIORITY_LABELS) as StreamPriority[]).map((p) => (
              <SelectItem key={p} value={p}>
                {PRIORITY_LABELS[p]}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="quality-bitrate">Bitrate limit</Label>
        <Select
          value={value.maxBitrateKbps === null ? "preset" : String(value.maxBitrateKbps)}
          onValueChange={(v) =>
            onChange({ ...value, maxBitrateKbps: v === "preset" ? null : Number(v) })
          }
          disabled={disabled}
        >
          <SelectTrigger id="quality-bitrate">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="preset">Preset ({formatBitrate(presetMax)})</SelectItem>
            {BITRATE_CAPS.filter((cap) => cap < presetMax).map((cap) => (
              <SelectItem key={cap} value={String(cap)}>
                {formatBitrate(cap)}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="quality-codec">Video codec</Label>
        <Select
          value={codecs.includes(value.codec) ? value.codec : "auto"}
          onValueChange={(v) => onChange({ ...value, codec: v as VideoCodecPreference })}
          disabled={disabled}
        >
          <SelectTrigger id="quality-codec">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {codecs.map((c) => (
              <SelectItem key={c} value={c}>
                {CODEC_LABELS[c]}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>
      <p className="text-xs text-muted-foreground sm:col-span-2">
        Up to {formatBitrate(perViewer)} video per viewer
        {viewers > 1
          ? `, about ${formatBitrate(total)} upload in total for ${viewers} viewers`
          : ""}
        . These are targets: the browser lowers quality when the network, device or capture source
        can’t keep up.
      </p>
    </div>
  );
}
