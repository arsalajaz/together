"use client";

import { useEffect, useRef } from "react";
import { toast } from "sonner";
import { useCallStore } from "@/stores/call-store";

/**
 * Plays every call member's voice. Always mounted while in a room (theater mode and full screen
 * included), independent of the video tiles, which are muted.
 */
export function CallAudio() {
  const peers = useCallStore((s) => s.peers);
  return (
    <>
      {peers.map((peer) =>
        peer.stream?.getAudioTracks()[0] ? (
          <PeerAudio key={peer.participantId} track={peer.stream.getAudioTracks()[0]!} />
        ) : null,
      )}
    </>
  );
}

function PeerAudio({ track }: { track: MediaStreamTrack }) {
  const ref = useRef<HTMLAudioElement>(null);
  useEffect(() => {
    const audio = ref.current;
    if (!audio) return;
    // Changes to the camera subscription must not interrupt playout.
    audio.srcObject = new MediaStream([track]);
    audio.play().catch((error: unknown) => {
      // Joining is a click, so this is rare; one more click on the page allows sound.
      if (!(error instanceof DOMException) || error.name !== "NotAllowedError") return;
      toast("The browser blocked call audio.", {
        id: "call-audio-blocked",
        duration: Infinity,
        action: { label: "Turn on sound", onClick: () => void audio.play().catch(() => undefined) },
      });
    });
  }, [track]);
  return <audio ref={ref} autoPlay data-testid="call-audio" />;
}
