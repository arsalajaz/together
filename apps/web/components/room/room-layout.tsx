"use client";

import { cn } from "@vibe/ui/lib/utils";
import { useEffect } from "react";
import { LivingRoom } from "@/components/living-room";
import { useIdle } from "@/hooks/use-idle";
import { useFocusMode } from "@/hooks/use-room";
import { useCallStore } from "@/stores/call-store";
import { useRoomStore } from "@/stores/room-store";
import { useRoomUiStore } from "@/stores/room-ui-store";
import { useScreenStore } from "@/stores/screen-store";
import { CallAudio } from "./call-audio";
import { CallLobby } from "./call/call-lobby";
import { CallStage } from "./call/call-stage";
import { PhotoTray } from "./call/photos";
import { ChatPanel } from "./chat-panel";
import { InviteDialog } from "./invite-dialog";
import { NetflixPanel } from "./netflix-panel";
import { PeoplePanel } from "./people-panel";
import { PresenceTicker } from "./presence-ticker";
import { RoomDock } from "./room-dock";
import { RoomHeader } from "./room-header";
import { ScreenStage } from "./screen-stage";
import { SettingsDialog } from "./settings-dialog";
import { ShortcutsDialog, useShortcutsKey } from "./shortcuts-dialog";

/**
 * A virtual living room: while nothing is on, the illustration, a greeting and two clear things to
 * do. Once something is shared (or the call starts) the content takes over and the floating
 * header and dock fade away when the pointer rests, coming back on any movement.
 */
export function RoomLayout() {
  const mode = useRoomStore((s) => s.room?.mode ?? "screen");
  const theater = useScreenStore((s) => s.theater);
  const inCall = useCallStore((s) => s.joined);
  const focus = useFocusMode();
  const { ref, idle } = useIdle<HTMLDivElement>(3_000);
  useShortcutsKey();
  // The people panel follows the room again in the next room.
  useEffect(
    () => () => {
      useRoomUiStore.getState().setPeopleOpen(null);
      useRoomUiStore.getState().setChatOpen(false);
    },
    [],
  );

  const content = mode === "screen" ? <ScreenStage /> : <NetflixPanel />;
  // Faded, not removed: still clickable and focusable, and back on any pointer movement.
  const resting = focus && idle && "opacity-0";

  return (
    <div
      ref={ref}
      className="relative flex h-dvh flex-col overflow-hidden bg-background"
      data-testid="room"
      data-mode={mode}
      data-focus={focus}
    >
      {!focus && (
        <LivingRoom
          preload
          className={cn(
            "absolute inset-x-0 top-0 h-[44dvh]",
            // Netflix mode has more to show (setup, what's playing), so less room for the picture.
            mode === "screen" ? "sm:h-[58dvh] md:h-[74dvh]" : "md:h-[46dvh]",
          )}
        />
      )}
      {!theater && (
        <RoomHeader className={cn("transition-opacity duration-300 ease-out", resting)} />
      )}
      <main
        className={cn(
          "relative z-10 flex min-w-0 flex-1 flex-col overflow-y-auto",
          theater ? "p-0" : "px-3 pt-3 sm:px-4",
          !theater && (inCall ? "pb-3" : "pb-24 sm:pb-28"),
        )}
      >
        {inCall ? <CallStage content={content} resting={!!resting} /> : content}
      </main>
      {!theater && !inCall && <RoomDock className={cn(resting)} />}
      {/* Photos from a call that ended, until saved or discarded. */}
      {!inCall && <PhotoTray className="fixed top-20 left-3 sm:left-4" />}
      <PeoplePanel />
      <ChatPanel />
      <CallAudio />
      <PresenceTicker />
      <CallLobby />
      <InviteDialog />
      <SettingsDialog />
      <ShortcutsDialog />
    </div>
  );
}
