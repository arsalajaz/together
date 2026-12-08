"use client";

import type { ViewingMode } from "@vibe/shared";
import { Button } from "@vibe/ui/components/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@vibe/ui/components/dialog";
import { useState, type ReactNode } from "react";
import { toast } from "sonner";
import { useRoomClient } from "@/hooks/use-room";
import { errorMessage } from "@/lib/errors";
import { roomActions } from "@/services/room-service";
import { stopSharing } from "@/services/screen-share-service";
import { useRoomStore } from "@/stores/room-store";
import { useScreenStore } from "@/stores/screen-store";

export const MODE_NAMES: Record<ViewingMode, string> = {
  screen: "screen sharing",
  netflix: "Netflix",
};

/**
 * Switching what the room watches, asking first when it would stop this person's share.
 * Render `dialog` wherever the hook is used.
 */
export function useModeChange(): { changeMode: (mode: ViewingMode) => void; dialog: ReactNode } {
  const client = useRoomClient();
  const current = useRoomStore((s) => s.room?.mode);
  const presenting = useScreenStore((s) => s.presenting);
  const [pending, setPending] = useState<ViewingMode | null>(null);

  async function apply(mode: ViewingMode) {
    try {
      // Stop our own share first, as agreed in the dialog, so it ends quietly rather than as
      // something the server cut off.
      if (useScreenStore.getState().presenting) await stopSharing();
      await roomActions.changeMode(client, mode);
    } catch (error) {
      toast.error(errorMessage(error));
    }
  }

  function changeMode(mode: ViewingMode) {
    if (mode === current) return;
    if (presenting) setPending(mode);
    else void apply(mode);
  }

  const dialog = (
    <Dialog open={pending !== null} onOpenChange={(open) => !open && setPending(null)}>
      <DialogContent showClose={false} className="max-w-sm" data-testid="mode-confirm">
        <DialogHeader>
          <DialogTitle>Switch to {pending ? MODE_NAMES[pending] : ""}?</DialogTitle>
          <DialogDescription>
            This stops sharing your screen. Everyone in the room switches with you.
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="secondary" onClick={() => setPending(null)}>
            Keep sharing
          </Button>
          <Button
            onClick={() => {
              const mode = pending;
              setPending(null);
              if (mode) void apply(mode);
            }}
            data-testid="mode-confirm-switch"
          >
            Switch
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );

  return { changeMode, dialog };
}
