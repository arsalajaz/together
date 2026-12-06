"use client";

import { useEffect } from "react";
import { toast } from "sonner";
import { useRoomClient } from "@/hooks/use-room";
import { useParticipantStore } from "@/stores/room-store";

/** Toasts for participant activity. */
export function useRoomNotifications(): void {
  const client = useRoomClient();
  useEffect(() => {
    const nameOf = (id: string) =>
      useParticipantStore.getState().participants.find((p) => p.id === id)?.displayName ??
      "Someone";
    const offs = [
      client.onServer("participant:joined", ({ participant }) =>
        toast(`${participant.displayName} joined`),
      ),
      client.onServer("participant:left", ({ displayName, reason }) =>
        toast(
          reason === "removed"
            ? `${displayName} was removed`
            : reason === "timeout"
              ? `${displayName} lost connection`
              : `${displayName} left`,
        ),
      ),
      client.onServer("screen:presenter:change", ({ toParticipantId }) => {
        if (toParticipantId === client.participantId)
          toast.info("You were invited to present. Start sharing when you’re ready.");
      }),
      client.onServer("netflix:buffering:start", ({ participantId }) => {
        if (participantId !== client.participantId)
          toast(`${nameOf(participantId)} is buffering…`, { id: `buffer-${participantId}` });
      }),
      client.onServer("netflix:buffering:end", ({ participantId }) =>
        toast.dismiss(`buffer-${participantId}`),
      ),
    ];
    return () => offs.forEach((off) => off());
  }, [client]);
}
