"use client";

import type { TogetherClient } from "@together/socket-client";
import { Button } from "@together/ui/components/button";
import { Tooltip } from "@together/ui/components/tooltip";
import { cn } from "@together/ui/lib/utils";
import { LoaderCircleIcon, PhoneIcon } from "lucide-react";
import { toast } from "sonner";
import { deviceErrorMessage, errorMessage } from "@/lib/errors";
import { joinCall } from "@/services/call-service";
import { useCallStore } from "@/stores/call-store";
import { useRoomStore } from "@/stores/room-store";

/**
 * Joins the call and explains any microphone or camera that could not be used. `preview`: the
 * call lobby's tracks, handed over to the call.
 */
export async function joinCallWithFeedback(
  client: TogetherClient,
  preview?: MediaStream,
): Promise<void> {
  try {
    const { microphoneError, cameraError } = await joinCall(client, preview);
    toast.dismiss("call-started");
    if (microphoneError && cameraError) {
      toast.warning("Joined without your microphone and camera.", {
        description: deviceErrorMessage(microphoneError),
      });
    } else if (microphoneError) {
      toast.warning("Joined without your microphone.", {
        description: deviceErrorMessage(microphoneError),
      });
    } else if (cameraError) {
      toast.warning("Joined without your camera.", {
        description: deviceErrorMessage(cameraError),
      });
    }
  } catch (error) {
    toast.error(errorMessage(error));
  }
}

/**
 * Header button: start the room's call, or join the one in progress, through the call lobby.
 * Hidden once joined.
 */
export function JoinCallButton() {
  const joined = useCallStore((s) => s.joined);
  const joining = useCallStore((s) => s.joining);
  const set = useCallStore((s) => s.set);
  const members = useRoomStore((s) => s.room?.call.members.length ?? 0);
  if (joined) return null;

  const active = members > 0;
  const label = active
    ? `Join the call (${members} ${members === 1 ? "person" : "people"} talking)`
    : "Start a call to talk while you watch";
  return (
    <Tooltip content={label}>
      <Button
        variant={active ? "default" : "ghost"}
        size="sm"
        // Phones: a square icon button, the member count as a badge.
        className={cn("relative max-md:w-8 max-md:px-0", !active && "md:px-2")}
        aria-label={label}
        disabled={joining}
        onClick={() => set({ lobbyOpen: true })}
        data-testid="join-call"
        data-active={active}
      >
        {joining ? <LoaderCircleIcon className="animate-spin" /> : <PhoneIcon />}
        {active ? (
          <>
            <span className="hidden tabular-nums md:inline">Join call · {members}</span>
            <span
              className="absolute -top-1 -right-1 flex size-4 items-center justify-center rounded-full bg-success text-[10px] font-semibold text-background tabular-nums md:hidden"
              aria-hidden="true"
            >
              {members}
            </span>
          </>
        ) : (
          <span className="hidden md:inline">Call</span>
        )}
      </Button>
    </Tooltip>
  );
}
