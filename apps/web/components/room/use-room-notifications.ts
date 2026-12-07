"use client";

import { useEffect } from "react";
import { toast } from "sonner";
import { useRoomClient } from "@/hooks/use-room";
import { useCallStore } from "@/stores/call-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";

/**
 * Toasts only for what someone may want to act on: a call starting, an invitation to present.
 * Arrivals and departures are the presence ticker's (presence-ticker.tsx).
 */
export function useRoomNotifications(): void {
  const client = useRoomClient();
  useEffect(() => {
    const nameOf = (id: string) =>
      useParticipantStore.getState().participants.find((p) => p.id === id)?.displayName ??
      "Someone";
    let callMembers = useRoomStore.getState().room?.call.members.length ?? 0;
    const offs = [
      client.onServer("call:state", ({ call }) => {
        const [first] = call.members;
        const started = callMembers === 0 && first && first.participantId !== client.participantId;
        callMembers = call.members.length;
        if (callMembers === 0) toast.dismiss("call-started");
        const { joined, joining } = useCallStore.getState();
        if (!started || joined || joining) return;
        toast(`${nameOf(first.participantId)} started a call`, {
          id: "call-started",
          description: "Hop in to talk while you watch.",
          action: {
            label: "Join",
            onClick: () => useCallStore.getState().set({ lobbyOpen: true }),
          },
        });
      }),
      client.onServer("screen:presenter:change", ({ toParticipantId }) => {
        if (toParticipantId === client.participantId)
          toast.info("You’re invited to share your screen", {
            description: "Pick what to share whenever you’re ready.",
          });
      }),
    ];
    return () => offs.forEach((off) => off());
  }, [client]);
}
