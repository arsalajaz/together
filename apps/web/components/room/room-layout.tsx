"use client";

import { Sheet, SheetContent, SheetDescription, SheetTitle } from "@together/ui/components/sheet";
import { cn } from "@together/ui/lib/utils";
import { useState } from "react";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useRoomStore } from "@/stores/room-store";
import { useScreenStore } from "@/stores/screen-store";
import { CallAudio } from "./call-audio";
import { CallStrip } from "./call-strip";
import { DiagnosticsPanel } from "./diagnostics-panel";
import { NetflixPanel } from "./netflix-panel";
import { ParticipantList } from "./participant-list";
import { RoomHeader } from "./room-header";
import { ScreenStage } from "./screen-stage";

const DESKTOP_QUERY = "(min-width: 1024px)";

export function RoomLayout() {
  const mode = useRoomStore((s) => s.room?.mode ?? "screen");
  const theater = useScreenStore((s) => s.theater);
  // A shared screen needs the room: keep the call's tiles small while one is live.
  const screenLive = useRoomStore((s) => s.room?.screen.status === "live");
  const showDiagnostics = usePreferencesStore((s) => s.showDiagnostics);
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [sheetOpen, setSheetOpen] = useState(false);

  function toggleSidebar() {
    if (window.matchMedia(DESKTOP_QUERY).matches) setSidebarOpen((open) => !open);
    else setSheetOpen(true);
  }

  const sidebar = (
    <div className="flex flex-col gap-6">
      <ParticipantList />
      {showDiagnostics && <DiagnosticsPanel />}
    </div>
  );

  return (
    <div className="flex h-dvh flex-col bg-background" data-testid="room" data-mode={mode}>
      {!theater && <RoomHeader onToggleSidebar={toggleSidebar} />}
      <div className="flex min-h-0 flex-1">
        <main
          className={cn(
            "flex min-w-0 flex-1 flex-col overflow-y-auto",
            theater ? "p-0" : "p-3 sm:p-4",
          )}
        >
          {!theater && <CallStrip compact={mode === "screen" && screenLive} />}
          {mode === "screen" ? <ScreenStage /> : <NetflixPanel />}
        </main>
        {sidebarOpen && !theater && (
          <aside
            className="hidden w-80 shrink-0 overflow-y-auto border-l p-4 lg:block"
            data-testid="sidebar"
          >
            {sidebar}
          </aside>
        )}
      </div>
      <CallAudio />
      <Sheet open={sheetOpen} onOpenChange={setSheetOpen}>
        <SheetContent side="right" className="overflow-y-auto" data-testid="sidebar-sheet">
          <SheetTitle className="sr-only">Room details</SheetTitle>
          <SheetDescription className="sr-only">
            Participants and connection details
          </SheetDescription>
          {sidebar}
        </SheetContent>
      </Sheet>
    </div>
  );
}
