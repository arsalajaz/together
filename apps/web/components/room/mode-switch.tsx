"use client";

import type { ViewingMode } from "@together/shared";
import { Button } from "@together/ui/components/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@together/ui/components/dialog";
import { Tabs, TabsList, TabsTrigger } from "@together/ui/components/tabs";
import { Tooltip } from "@together/ui/components/tooltip";
import { cn } from "@together/ui/lib/utils";
import { MonitorPlayIcon, TvMinimalPlayIcon } from "lucide-react";
import { useState, type ReactNode } from "react";
import { toast } from "sonner";
import { useCanControl, useRoomClient } from "@/hooks/use-room";
import { errorMessage } from "@/lib/errors";
import { roomActions } from "@/services/room-service";
import { stopSharing } from "@/services/screen-share-service";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { useScreenStore } from "@/stores/screen-store";

export const MODE_NAMES: Record<ViewingMode, string> = {
  screen: "screen sharing",
  netflix: "Netflix Party",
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
          <Button variant="outline" onClick={() => setPending(null)}>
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

/** The header's switch between screen sharing and Netflix Party. */
export function ModeSwitch({ className }: { className?: string }) {
  const mode = useRoomStore((s) => s.room?.mode ?? "screen");
  const ownerId = useRoomStore((s) => s.room?.ownerId);
  const ownerName = useParticipantStore(
    (s) => s.participants.find((p) => p.id === ownerId)?.displayName,
  );
  const canControl = useCanControl();
  const { changeMode, dialog } = useModeChange();

  const tabs = (
    // Manual activation: switching changes what everyone watches, so it takes a click (or Enter),
    // never just focus. Focus returning to a tab after the confirm dialog must not re-ask.
    <Tabs value={mode} onValueChange={(v) => changeMode(v as ViewingMode)} activationMode="manual">
      <TabsList aria-label="What the room is watching">
        <TabsTrigger
          value="screen"
          disabled={!canControl}
          className="max-sm:px-2"
          data-testid="mode-screen"
        >
          <MonitorPlayIcon /> <span className="hidden md:inline">Screen share</span>
          <span className="sr-only md:hidden">Screen share</span>
        </TabsTrigger>
        <TabsTrigger
          value="netflix"
          disabled={!canControl}
          className="max-sm:px-2"
          data-testid="mode-netflix"
        >
          <TvMinimalPlayIcon /> <span className="hidden md:inline">Netflix</span>
          <span className="sr-only md:hidden">Netflix</span>
        </TabsTrigger>
      </TabsList>
    </Tabs>
  );

  return (
    <>
      {canControl ? (
        <div className={className}>{tabs}</div>
      ) : (
        <Tooltip content={`Only ${ownerName ?? "the host"} can switch what you’re watching`}>
          {/* Disabled tabs don't get pointer events: the wrapper shows why. */}
          <div className={cn("rounded-lg", className)} tabIndex={0}>
            {tabs}
          </div>
        </Tooltip>
      )}
      {dialog}
    </>
  );
}
