"use client";

import { Button } from "@vibe/ui/components/button";
import { Tooltip } from "@vibe/ui/components/tooltip";
import { cn } from "@vibe/ui/lib/utils";
import { UserPlusIcon, UsersIcon } from "lucide-react";
import { useEffect, useRef } from "react";
import { useShallow } from "zustand/react/shallow";
import { AvatarStack } from "@/components/avatar";
import { useMediaQuery } from "@/hooks/use-media-query";
import { useFocusMode } from "@/hooks/use-room";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useParticipantStore } from "@/stores/room-store";
import { useRoomUiStore } from "@/stores/room-ui-store";
import { useScreenStore } from "@/stores/screen-store";
import { DiagnosticsPanel } from "./diagnostics-panel";
import { ParticipantList } from "./participant-list";

const PANEL_ID = "people-panel";

/**
 * Whether the people panel is showing. Until someone opens or closes it, it follows the room:
 * open on a wide screen while nothing is on, closed on phones and while watching or talking.
 */
export function usePeopleOpen(): boolean {
  const choice = useRoomUiStore((s) => s.peopleOpen);
  const wide = useMediaQuery("(min-width: 1024px)", false);
  const theater = useScreenStore((s) => s.theater);
  const focus = useFocusMode();
  if (theater) return false;
  return choice ?? (wide && !focus);
}

function useTogglePeople(): { open: boolean; toggle: () => void } {
  const open = usePeopleOpen();
  const setPeopleOpen = useRoomUiStore((s) => s.setPeopleOpen);
  return { open, toggle: () => setPeopleOpen(!open) };
}

/** Faces of the people here in the header, or a people icon in the dock: opens the panel. */
export function PeopleButton({ variant }: { variant: "header" | "dock" }) {
  const { open, toggle } = useTogglePeople();
  const names = useParticipantStore(useShallow((s) => s.participants.map((p) => p.displayName)));
  const label = `People in this room: ${names.length}`;
  return (
    <Tooltip content={open ? "Hide people" : "People in this room"}>
      {variant === "header" ? (
        <Button
          variant="ghost"
          size="sm"
          className="px-1"
          aria-label={label}
          aria-expanded={open}
          aria-controls={PANEL_ID}
          onClick={toggle}
          data-testid="people-toggle"
        >
          <AvatarStack names={names} max={3} />
        </Button>
      ) : (
        <Button
          variant="secondary"
          size="icon-lg"
          className={cn(open && "bg-foreground/[0.14]")}
          aria-label={label}
          aria-expanded={open}
          aria-controls={PANEL_ID}
          onClick={toggle}
          data-testid="dock-people"
        >
          <UsersIcon />
        </Button>
      )}
    </Tooltip>
  );
}

/** "In this room": a small floating card under the header, instead of a permanent sidebar. */
export function PeoplePanel() {
  const open = usePeopleOpen();
  const setPeopleOpen = useRoomUiStore((s) => s.setPeopleOpen);
  const openDialog = useRoomUiStore((s) => s.open);
  const showDiagnostics = usePreferencesStore((s) => s.showDiagnostics);
  const ref = useRef<HTMLElement>(null);

  // Escape closes it while focus is inside (not when it's closing a menu opened from a row).
  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || !ref.current?.contains(document.activeElement)) return;
      setPeopleOpen(false);
      document.querySelector<HTMLElement>('[data-testid="people-toggle"]')?.focus();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, setPeopleOpen]);

  if (!open) return null;
  return (
    <aside
      ref={ref}
      id={PANEL_ID}
      aria-label="People in this room"
      className="glass absolute top-[4.75rem] right-3 z-30 flex max-h-[calc(100dvh-11rem)] w-[min(20rem,calc(100vw-1.5rem))] flex-col gap-3 overflow-y-auto rounded-2xl p-3 duration-200 ease-out animate-in fade-in zoom-in-95 slide-in-from-top-1 sm:right-4"
      data-testid="people-panel"
    >
      <ParticipantList />
      <Button
        variant="secondary"
        className="w-full"
        onClick={() => openDialog("invite")}
        data-testid="people-invite"
      >
        <UserPlusIcon /> Invite someone
      </Button>
      {showDiagnostics && <DiagnosticsPanel />}
    </aside>
  );
}
