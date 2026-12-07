"use client";

import { useEffect, useRef } from "react";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useScreenStore } from "@/stores/screen-store";

/**
 * Plays a shared screen's sound while its viewer is not on the stage (a person is shown big,
 * or the share is a small tile), at the viewer's volume.
 */
export function ShareAudio() {
  const stream = useScreenStore((s) => s.remoteStream);
  const volume = usePreferencesStore((s) => s.viewerVolume);
  const ref = useRef<HTMLAudioElement>(null);

  useEffect(() => {
    const audio = ref.current;
    if (!audio) return;
    if (audio.srcObject !== stream) audio.srcObject = stream;
    if (stream) void audio.play().catch(() => undefined);
  }, [stream]);

  useEffect(() => {
    if (ref.current) ref.current.volume = volume;
  }, [volume]);

  return <audio ref={ref} autoPlay className="hidden" data-testid="share-audio-out" />;
}
