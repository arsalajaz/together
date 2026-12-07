"use client";

import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@together/ui/components/dialog";
import { Fragment, useEffect } from "react";
import { useRoomUiStore } from "@/stores/room-ui-store";

const SHORTCUTS: Array<{ keys: string[]; action: string }> = [
  { keys: ["F", "Double-click"], action: "Full screen" },
  { keys: ["M"], action: "Mute or unmute the shared screen" },
  { keys: ["T"], action: "Theater mode (hide everything but the video)" },
  { keys: ["?"], action: "Show these shortcuts" },
];

function isTyping(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName))
  );
}

/** "?" anywhere in the room opens the list. */
export function useShortcutsKey(): void {
  const open = useRoomUiStore((s) => s.open);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "?" || event.metaKey || event.ctrlKey || event.altKey) return;
      if (isTyping(event.target) || useRoomUiStore.getState().dialog) return;
      event.preventDefault();
      open("shortcuts");
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open]);
}

export function ShortcutsDialog() {
  const open = useRoomUiStore((s) => s.dialog === "shortcuts");
  const close = useRoomUiStore((s) => s.close);
  return (
    <Dialog open={open} onOpenChange={(next) => !next && close()}>
      <DialogContent className="max-w-md" data-testid="shortcuts-dialog">
        <DialogHeader>
          <DialogTitle>Keyboard shortcuts</DialogTitle>
          <DialogDescription>
            For a shared screen: click the video first, then press a key.
          </DialogDescription>
        </DialogHeader>
        <dl className="flex flex-col divide-y">
          {SHORTCUTS.map(({ keys, action }) => (
            <div key={action} className="flex items-center justify-between gap-4 py-2.5">
              <dt className="text-sm">{action}</dt>
              <dd className="flex items-center gap-1.5 text-xs text-muted-foreground">
                {keys.map((key, index) => (
                  <Fragment key={key}>
                    {index > 0 && "or"}
                    <kbd className="min-w-7 rounded-md border border-b-2 bg-muted px-2 py-0.5 text-center font-sans text-xs font-medium text-foreground">
                      {key}
                    </kbd>
                  </Fragment>
                ))}
              </dd>
            </div>
          ))}
        </dl>
      </DialogContent>
    </Dialog>
  );
}
