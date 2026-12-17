"use client";

import type { ConnectionQuality } from "@vibe/webrtc";
import { Tooltip } from "@vibe/ui/components/tooltip";
import { cn } from "@vibe/ui/lib/utils";
import { useCallStore } from "@/stores/call-store";
import { useConnectionStore } from "@/stores/connection-store";
import { useDiagnosticsStore } from "@/stores/diagnostics-store";
import { usePeerStore, useScreenStore } from "@/stores/screen-store";

type Level = ConnectionQuality | "connecting" | "offline";

/** Plain words: the numbers are in the diagnostics panel for whoever wants them. */
const LABELS: Record<Level, string> = {
  excellent: "Great connection",
  good: "Good connection",
  fair: "Okay connection",
  poor: "Weak connection",
  reconnecting: "Reconnecting…",
  disconnected: "Disconnected",
  connecting: "Connecting…",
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

/** Levels worth saying out loud next to the dot. */
const NEEDS_ATTENTION = new Set<Level>(["poor", "reconnecting", "disconnected", "offline"]);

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

  const callPressure = useCallStore((s) => Math.max(0, ...s.network.map((n) => n.congestion)));
  const callRecovering = useCallStore((s) =>
    s.peers.some((p) => p.state === "reconnecting" || p.state === "failed"),
  );
  let level: Level;
  let detail: string;
  if (status === "connected") {
    const peerQualities = peers
      .map((p) => p.stats?.quality)
      .filter((q): q is ConnectionQuality => !!q);
    if (viewing && inbound) {
      level = inbound.quality;
      detail = "How well the shared screen is reaching you.";
    } else if (presenting && peerQualities.length > 0) {
      // Worst viewer connection.
      level = peerQualities.reduce((worst, q) =>
        RANK.indexOf(q) < RANK.indexOf(worst) ? q : worst,
      );
      detail = "How well your share is reaching the person with the weakest connection.";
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
      detail = "Your connection to the room.";
    }
    const callLevel = callPressure >= 3 ? "poor" : callPressure >= 1 ? "fair" : "excellent";
    if (callRecovering) {
      level = "reconnecting";
      detail = "Restoring a call connection.";
    } else if (RANK.indexOf(callLevel) < RANK.indexOf(level)) {
      level = callLevel;
      detail = "Call quality is adapting to a weak connection.";
    }
  } else if (status === "connecting" || status === "reconnecting") {
    level = status === "connecting" ? "connecting" : "reconnecting";
    detail = "Hang tight, we’re getting you back into the room.";
  } else {
    level = "offline";
    detail = "You’re not connected to the room. Check your internet connection.";
  }
  const attention = NEEDS_ATTENTION.has(level);

  return (
    <Tooltip content={`${LABELS[level]}. ${detail}`}>
      <span
        className={cn(
          "flex shrink-0 items-center gap-1.5 rounded-full py-1 text-xs",
          attention ? "bg-muted px-2 font-medium text-foreground" : "px-1.5 text-muted-foreground",
        )}
        role="status"
        tabIndex={0}
        data-testid="connection-indicator"
        data-level={level}
      >
        <span className={cn("size-2 rounded-full", DOT[level])} aria-hidden="true" />
        <span className={attention ? "max-sm:sr-only" : "sr-only"}>{LABELS[level]}</span>
      </span>
    </Tooltip>
  );
}
