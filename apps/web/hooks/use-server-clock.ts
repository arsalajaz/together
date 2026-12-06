"use client";

import { expectedPosition, type PlaybackState } from "@together/shared";
import { useEffect, useState } from "react";
import { useRoomClient } from "./use-room";

/** Expected room playback position, re-computed a few times per second. */
export function useExpectedPosition(playback: PlaybackState | null, intervalMs = 250): number {
  const client = useRoomClient();
  const [position, setPosition] = useState(0);
  useEffect(() => {
    if (!playback) return;
    const update = () => setPosition(expectedPosition(playback, client.serverNow()));
    update();
    if (!playback.playing) return;
    const timer = setInterval(update, intervalMs);
    return () => clearInterval(timer);
  }, [playback, client, intervalMs]);
  return playback ? position : 0;
}
