"use client";

import type { VibeClient } from "@vibe/socket-client";
import { toast } from "sonner";
import { deviceErrorMessage, errorMessage } from "@/lib/errors";
import { joinCall } from "@/services/call-service";

/**
 * Joins the call and explains any microphone or camera that could not be used. `preview`: the
 * call lobby's tracks, handed over to the call.
 */
export async function joinCallWithFeedback(
  client: VibeClient,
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
