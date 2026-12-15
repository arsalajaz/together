"use client";

import type { VibeClient } from "@vibe/socket-client";
import { LoaderCircleIcon } from "lucide-react";
import { useEffect, useSyncExternalStore } from "react";
import { toast } from "sonner";
import { useRuntimeConfig } from "@/components/providers";
import { RoomClientContext } from "@/hooks/use-room";
import { detectExtension } from "@/services/extension-service";
import { onCallEnded, onCallServerError, watchCall } from "@/services/call-service";
import { watchChat } from "@/services/chat-service";
import { enterRoom } from "@/services/room-service";
import { onSharingEnded, watchScreenSharing } from "@/services/screen-share-service";
import { getVibeClient } from "@/services/vibe-client";
import { useConnectionStore } from "@/stores/connection-store";
import { JoinGate } from "./join-gate";
import { RoomError } from "./room-error";
import { RoomLayout } from "./room-layout";
import { useRoomNotifications } from "./use-room-notifications";

const noopSubscribe = () => () => undefined;

export function RoomScreen({ roomId }: { roomId: string }) {
  const config = useRuntimeConfig();
  // The socket client is a per-tab singleton created in the browser only, never while server rendering.
  const client = useSyncExternalStore<VibeClient | null>(
    noopSubscribe,
    () => getVibeClient(config.socketUrl),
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
    const stopWatchingChat = watchChat(client);
    const offEnded = onSharingEnded((reason) => {
      if (reason === "track-ended") toast.info("Screen sharing stopped.");
      if (reason === "server") toast.info("Screen sharing ended.");
    });
    const offCallEnded = onCallEnded((reason) => {
      // Still in the room but no longer in the call (e.g. offline for too long).
      if (reason === "server" && useConnectionStore.getState().phase === "joined")
        toast.info("You’re no longer in the call.");
    });
    const offCallServerError = onCallServerError((error) => {
      toast.error("Can’t reach the call server. Trying again…", {
        id: "call-server-error",
        description: error instanceof Error ? error.message : undefined,
      });
    });
    return () => {
      stopWatching();
      stopWatchingCall();
      stopWatchingChat();
      offEnded();
      offCallEnded();
      offCallServerError();
    };
  }, [client]);

  if (!client || phase === "idle" || phase === "resolving") return <RoomSkeleton />;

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

/** The room's outline while connecting, so the page doesn't jump when it arrives. */
function RoomSkeleton() {
  return (
    <div className="flex h-dvh flex-col bg-glow" data-testid="room-loading" aria-busy="true">
      <div className="shrink-0 px-3 pt-3 sm:px-4">
        <div className="glass flex h-14 items-center gap-3 rounded-2xl px-4">
          <span className="size-7 animate-pulse rounded-[9px] bg-foreground/10" />
          <span className="h-4 w-32 animate-pulse rounded-full bg-foreground/10" />
          <span className="ml-auto h-8 w-24 animate-pulse rounded-full bg-foreground/10" />
        </div>
      </div>
      <div className="flex flex-1 items-center justify-center p-6">
        <p
          className="flex items-center gap-2 text-sm text-muted-foreground duration-500 animate-in fade-in"
          role="status"
        >
          <LoaderCircleIcon className="size-4 animate-spin" /> Getting your room ready…
        </p>
      </div>
    </div>
  );
}
