"use client";

import type { TogetherClient } from "@together/socket-client";
import { Button } from "@together/ui/components/button";
import { Tooltip } from "@together/ui/components/tooltip";
import { cn } from "@together/ui/lib/utils";
import { LoaderCircleIcon, PhoneIcon } from "lucide-react";
import { toast } from "sonner";
import { useRoomClient } from "@/hooks/use-room";
import { deviceErrorMessage, errorMessage } from "@/lib/errors";
import { joinCall } from "@/services/call-service";
import { useCallStore } from "@/stores/call-store";
import { useRoomStore } from "@/stores/room-store";

/** Joins the call and explains any microphone or camera that could not be used. */
export async function joinCallWithFeedback(client: TogetherClient): Promise<void> {
  try {
    const { microphoneError, cameraError } = await joinCall(client);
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

/** Header button: start the room's call, or join the one in progress. Hidden once joined. */
export function JoinCallButton() {
  const client = useRoomClient();
  const joined = useCallStore((s) => s.joined);
  const joining = useCallStore((s) => s.joining);
  const members = useRoomStore((s) => s.room?.call.members.length ?? 0);
  if (joined) return null;

  const active = members > 0;
  const label = active ? `Join call (${members} in it)` : "Start a call";
  return (
    <Tooltip content={label}>
      <Button
        variant={active ? "default" : "ghost"}
        size="sm"
        // Phones: a square icon button, the member count as a badge.
        className={cn("relative max-md:w-8 max-md:px-0", !active && "md:px-2")}
        aria-label={label}
        disabled={joining}
        onClick={() => void joinCallWithFeedback(client)}
        data-testid="join-call"
        data-active={active}
      >
        {joining ? <LoaderCircleIcon className="animate-spin" /> : <PhoneIcon />}
        {active ? (
          <>
            <span className="hidden tabular-nums md:inline">Join · {members}</span>
            <span
              className="absolute -top-1 -right-1 flex size-4 items-center justify-center rounded-full bg-success text-[10px] font-semibold text-white tabular-nums md:hidden"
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
