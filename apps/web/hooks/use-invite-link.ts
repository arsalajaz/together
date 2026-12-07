"use client";

import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { useRuntimeConfig } from "@/components/providers";
import { inviteUrl } from "@/services/room-service";
import { useRoomStore } from "@/stores/room-store";

const noopSubscribe = () => () => undefined;
const canShareNatively = () => typeof navigator !== "undefined" && "share" in navigator;

/** The room's invitation link, with copy and the system share sheet (phones). */
export function useInviteLink() {
  const config = useRuntimeConfig();
  const roomId = useRoomStore((s) => s.room?.id);
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const canShare = useSyncExternalStore(noopSubscribe, canShareNatively, () => false);
  const url = roomId ? inviteUrl(config.webUrl, roomId) : null;

  useEffect(() => () => clearTimeout(timer.current), []);

  /** Resolves false when the clipboard is unavailable (insecure context, permissions). */
  const copy = useCallback(async (): Promise<boolean> => {
    if (!url) return false;
    try {
      await navigator.clipboard.writeText(url);
      setCopied(true);
      clearTimeout(timer.current);
      timer.current = setTimeout(() => setCopied(false), 2_000);
      return true;
    } catch {
      return false;
    }
  }, [url]);

  const share = useCallback(async () => {
    if (!url) return;
    try {
      await navigator.share({ title: "Watch with me on Together", url });
    } catch {
      // Dismissed, or not allowed here: nothing to do.
    }
  }, [url]);

  return { url, copied, copy, canShare, share, resetCopied: () => setCopied(false) };
}
