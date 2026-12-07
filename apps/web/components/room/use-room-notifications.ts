"use client";

import { useEffect } from "react";
import { toast } from "sonner";
import { useRoomClient } from "@/hooks/use-room";
import { useCallStore } from "@/stores/call-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { joinCallWithFeedback } from "./call-button";

/** Toasts for participant activity. */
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
        if (!started || useCallStore.getState().joined || useCallStore.getState().joining) return;
        toast(`${nameOf(first.participantId)} started a call`, {
          id: "call-started",
          action: { label: "Join", onClick: () => void joinCallWithFeedback(client) },
        });
      }),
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
