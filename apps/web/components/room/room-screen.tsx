"use client";

import type { TogetherClient } from "@together/socket-client";
import { LoaderCircleIcon } from "lucide-react";
import { useEffect, useSyncExternalStore } from "react";
import { toast } from "sonner";
import { useRuntimeConfig } from "@/components/providers";
import { RoomClientContext } from "@/hooks/use-room";
import { detectExtension } from "@/services/extension-service";
import { onCallEnded, watchCall } from "@/services/call-service";
import { enterRoom } from "@/services/room-service";
import { onSharingEnded, watchScreenSharing } from "@/services/screen-share-service";
import { getTogetherClient } from "@/services/together-client";
import { useConnectionStore } from "@/stores/connection-store";
import { JoinGate } from "./join-gate";
import { RoomError } from "./room-error";
import { RoomLayout } from "./room-layout";
import { useRoomNotifications } from "./use-room-notifications";

const noopSubscribe = () => () => undefined;

export function RoomScreen({ roomId }: { roomId: string }) {
  const config = useRuntimeConfig();
  // The socket client is a per-tab singleton created in the browser only, never while server rendering.
  const client = useSyncExternalStore<TogetherClient | null>(
    noopSubscribe,
    () => getTogetherClient(config.socketUrl),
    () => null,
  );
  const phase = useConnectionStore((s) => s.phase);

  useEffect(() => {
    void detectExtension();
  }, []);

  useEffect(() => {
    if (client) void enterRoom(client, roomId);
  }, [client, roomId]);

  useEffect(() => {
    if (!client) return;
    const stopWatching = watchScreenSharing(client);
    const stopWatchingCall = watchCall(client);
    const offEnded = onSharingEnded((reason) => {
      if (reason === "track-ended") toast.info("Screen sharing stopped.");
      if (reason === "server") toast.info("Screen sharing ended.");
    });
    const offCallEnded = onCallEnded((reason) => {
      // Still in the room but no longer in the call (e.g. offline for too long).
      if (reason === "server" && useConnectionStore.getState().phase === "joined")
        toast.info("You’re no longer in the call.");
    });
    return () => {
      stopWatching();
      stopWatchingCall();
      offEnded();
      offCallEnded();
    };
  }, [client]);

  if (!client || phase === "idle" || phase === "resolving") {
    return (
      <div
        className="flex min-h-dvh items-center justify-center gap-2 text-sm text-muted-foreground"
        data-testid="room-loading"
      >
        <LoaderCircleIcon className="size-4 animate-spin" /> Connecting to the room…
      </div>
    );
  }

  return (
    <RoomClientContext.Provider value={client}>
      {phase === "joined" ? (
        <JoinedRoom />
      ) : phase === "error" ? (
        <RoomError roomId={roomId} />
      ) : (
        <JoinGate roomId={roomId} />
      )}
    </RoomClientContext.Provider>
  );
}

function JoinedRoom() {
  useRoomNotifications();
  return <RoomLayout />;
}
