"use client";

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
    for (const peer of callPeers) {
      rows.push([`Call ${peer.participantId.slice(0, 4)}`, `${peer.state} · ${peer.via}`]);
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
            <dd className="truncate text-right tabular-nums" title={value}>
              {value}
            </dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
