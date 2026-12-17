"use client";

import { CAMERA_LEVELS, type StreamStats } from "@vibe/webrtc";
import { Button } from "@vibe/ui/components/button";
import { CheckIcon, ClipboardCopyIcon } from "lucide-react";
import { useState } from "react";
import { useMe } from "@/hooks/use-room";
import { formatBitrate, formatDrift } from "@/lib/format";
import { useCallStore } from "@/stores/call-store";
import { useConnectionStore } from "@/stores/connection-store";
import { useDiagnosticsStore } from "@/stores/diagnostics-store";
import { useExtensionStore } from "@/stores/extension-store";
import { usePlaybackStore, useRoomStore } from "@/stores/room-store";
import { usePeerStore, useScreenStore } from "@/stores/screen-store";

function callStats(s: StreamStats, level: number) {
  const value = (n: number | null | undefined, unit: string) =>
    n == null ? "—" : Math.round(n) + unit;
  const audio = s.audio;
  const camera = CAMERA_LEVELS[level];
  return [
    s.connectionType,
    `RTT ${value(s.rttMs, " ms")}`,
    `voice ${formatBitrate(audio?.bitrateKbps)} · loss ${value(audio?.packetLossPercent, "%")} · jitter ${value(audio?.jitterMs, " ms")}`,
    ...(s.direction === "inbound"
      ? [
          `concealed ${value(audio?.concealedPercent, "%")} · buffer ${value(audio?.bufferMs, " ms")} · frozen ${value(s.video?.frozenMs, " ms")}`,
        ]
      : [`available ${formatBitrate(s.availableOutgoingKbps)}`]),
    camera
      ? `video ${value(s.video?.height, "p")} · ${value(s.video?.fps, " FPS")} · ${formatBitrate(s.video?.bitrateKbps)} · ${s.video?.codec ?? "—"} · ${s.video?.qualityLimitationReason ?? "—"}`
      : "video paused",
  ].join(" · ");
}

/** Technical details for troubleshooting. Contains no network addresses, tokens or ids. */
export function DiagnosticsPanel() {
  const status = useConnectionStore((s) => s.status);
  const rtt = useConnectionStore((s) => s.clockRttMs);
  const offset = useConnectionStore((s) => s.clockOffsetMs);
  const room = useRoomStore((s) => s.room);
  const playback = usePlaybackStore((s) => s.playback);
  const viewerState = useScreenStore((s) => s.viewerState);
  const presenting = useScreenStore((s) => s.presenting);
  const peers = usePeerStore((s) => s.peers);
  const inbound = useDiagnosticsStore((s) => s.inbound);
  const extension = useExtensionStore((s) => s.status);
  const extensionInstalled = useExtensionStore((s) => s.installed);
  const me = useMe();
  const inCall = useCallStore((s) => s.joined);
  const callTransport = useCallStore((s) => s.transport);
  const network = useCallStore((s) => s.network);
  const callPeers = useCallStore((s) => s.peers);
  const [copied, setCopied] = useState(false);

  const rows: Array<[string, string]> = [
    ["Socket", status],
    ["Server round trip", rtt === null ? "—" : `${Math.round(rtt)} ms`],
    ["Clock offset", `${Math.round(offset)} ms`],
    ["Room revision", room ? String(room.revision) : "—"],
    ["Mode", room?.mode ?? "—"],
  ];
  if (inCall) {
    rows.push([
      "Call",
      `${callTransport === "livekit" ? "via LiveKit" : "peer to peer"} · ${callPeers.length} other${callPeers.length === 1 ? "" : "s"}`,
    ]);
    let publisherShown = false;
    for (const [index, peer] of callPeers.entries()) {
      const number = index + 1;
      rows.push([`Call ${number}`, `${peer.state} · ${peer.via}`]);
      const n = network.find((entry) => entry.participantId === peer.participantId);
      if (n?.inbound) rows.push([`Receiving ${number}`, callStats(n.inbound, n.receiveLevel)]);
      if (n?.outbound && (peer.via === "mesh" || !publisherShown)) {
        rows.push([
          peer.via === "mesh" ? `Sending ${number}` : "To LiveKit",
          callStats(
            n.outbound,
            peer.via === "mesh" ? n.sendLevel : Math.min(...network.map((item) => item.sendLevel)),
          ),
        ]);
        if (peer.via === "livekit") publisherShown = true;
      }
    }
  }
  if (room?.mode === "screen") {
    rows.push([
      "Screen",
      presenting
        ? `presenting to ${peers.length}`
        : viewerState
          ? `viewer: ${viewerState}`
          : "idle",
    ]);
    if (inbound) {
      rows.push(
        [
          "Inbound video",
          `${inbound.video?.height ?? "—"}p · ${inbound.video?.fps != null ? Math.round(inbound.video.fps) : "—"} FPS · ${formatBitrate(inbound.video?.bitrateKbps)}`,
        ],
        [
          "Path",
          `${inbound.connectionType} (${inbound.localCandidateType ?? "?"}/${inbound.remoteCandidateType ?? "?"}, ${inbound.transportProtocol ?? "?"})`,
        ],
      );
    }
    for (const peer of peers) {
      const s = peer.stats;
      rows.push([
        `Viewer ${peer.address.participantId.slice(0, 4)}`,
        `${peer.state}${s ? ` · ${formatBitrate(s.video?.bitrateKbps)} · ${s.connectionType}${s.video?.qualityLimitationReason && s.video.qualityLimitationReason !== "none" ? ` · ${s.video.qualityLimitationReason}` : ""}` : ""}`,
      ]);
    }
  } else if (playback) {
    rows.push(
      ["Playback revision", String(playback.revision)],
      ["Your drift", formatDrift(me?.playback.driftMs ?? null)],
      [
        "Extension",
        extensionInstalled === false
          ? "not installed"
          : extension
            ? `${extension.version} · ${extension.connection}`
            : "unknown",
      ],
      ["Sync phase", extension?.netflix.phase ?? "—"],
    );
  }

  async function copy() {
    const text = rows.map(([k, v]) => `${k}: ${v}`).join("\n");
    await navigator.clipboard.writeText(
      `Vibe diagnostics\n${text}\nUser agent: ${navigator.userAgent}`,
    );
    setCopied(true);
    setTimeout(() => setCopied(false), 2_000);
  }

  return (
    <section
      className="flex flex-col gap-2"
      aria-labelledby="diagnostics-heading"
      data-testid="diagnostics-panel"
    >
      <h2
        id="diagnostics-heading"
        className="flex items-center justify-between text-sm font-semibold"
      >
        Diagnostics
        <Button variant="ghost" size="sm" onClick={() => void copy().catch(() => undefined)}>
          {copied ? <CheckIcon /> : <ClipboardCopyIcon />} {copied ? "Copied" : "Copy"}
        </Button>
      </h2>
      <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 font-mono text-[11px]">
        {rows.map(([label, value]) => (
          <div key={label} className="contents">
            <dt className="text-muted-foreground">{label}</dt>
            <dd className="min-w-0 text-right tabular-nums wrap-anywhere" title={value}>
              {value}
            </dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
