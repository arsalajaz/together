"use client";

import type { ConnectionQuality } from "@together/webrtc";
import { Tooltip } from "@together/ui/components/tooltip";
import { cn } from "@together/ui/lib/utils";
import { useConnectionStore } from "@/stores/connection-store";
import { useDiagnosticsStore } from "@/stores/diagnostics-store";
import { usePeerStore, useScreenStore } from "@/stores/screen-store";

type Level = ConnectionQuality | "connecting" | "offline";

const LABELS: Record<Level, string> = {
  excellent: "Excellent",
  good: "Good",
  fair: "Fair",
  poor: "Poor",
  reconnecting: "Reconnecting",
  disconnected: "Disconnected",
  connecting: "Connecting",
  offline: "Offline",
};

const DOT: Record<Level, string> = {
  excellent: "bg-success",
  good: "bg-success",
  fair: "bg-warning",
  poor: "bg-destructive",
  reconnecting: "bg-warning animate-pulse",
  disconnected: "bg-destructive",
  connecting: "bg-warning animate-pulse",
  offline: "bg-destructive",
};

const RANK: ConnectionQuality[] = [
  "disconnected",
  "reconnecting",
  "poor",
  "fair",
  "good",
  "excellent",
];

/** Simplified connection quality: socket state, then media quality when a stream is active. */
export function ConnectionIndicator() {
  const status = useConnectionStore((s) => s.status);
  const rtt = useConnectionStore((s) => s.clockRttMs);
  const inbound = useDiagnosticsStore((s) => s.inbound);
  const viewing = useScreenStore((s) => s.viewerState !== null);
  const presenting = useScreenStore((s) => s.presenting);
  const peers = usePeerStore((s) => s.peers);

  let level: Level;
  let detail: string;
  if (status === "connected") {
    const peerQualities = peers
      .map((p) => p.stats?.quality)
      .filter((q): q is ConnectionQuality => !!q);
    if (viewing && inbound) {
      level = inbound.quality;
      detail = "Stream quality";
    } else if (presenting && peerQualities.length > 0) {
      // Worst viewer connection.
      level = peerQualities.reduce((worst, q) =>
        RANK.indexOf(q) < RANK.indexOf(worst) ? q : worst,
      );
      detail = "Weakest viewer connection";
    } else {
      level =
        rtt === null
          ? "good"
          : rtt < 120
            ? "excellent"
            : rtt < 250
              ? "good"
              : rtt < 500
                ? "fair"
                : "poor";
      detail = rtt === null ? "Connected to the room" : `Server round trip ${Math.round(rtt)} ms`;
    }
  } else if (status === "connecting" || status === "reconnecting") {
    level = status === "connecting" ? "connecting" : "reconnecting";
    detail = "Restoring the connection to the room…";
  } else {
    level = "offline";
    detail = "Not connected to the room";
  }

  return (
    <Tooltip content={detail}>
      <span
        className="flex items-center gap-1.5 rounded-md px-2 py-1 text-xs text-muted-foreground"
        role="status"
        data-testid="connection-indicator"
        data-level={level}
      >
        <span className={cn("size-2 rounded-full", DOT[level])} aria-hidden="true" />
        <span className="hidden sm:inline">{LABELS[level]}</span>
        <span className="sr-only sm:hidden">{LABELS[level]}</span>
      </span>
    </Tooltip>
  );
}
