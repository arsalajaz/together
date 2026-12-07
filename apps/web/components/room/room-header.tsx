"use client";

import type { ViewingMode } from "@together/shared";
import { Button } from "@together/ui/components/button";
import { Tabs, TabsList, TabsTrigger } from "@together/ui/components/tabs";
import { Tooltip } from "@together/ui/components/tooltip";
import { LockIcon, LogOutIcon, MonitorUpIcon, PanelRightIcon, TvIcon } from "lucide-react";
import { useRouter } from "next/navigation";
import { toast } from "sonner";
import { Logo } from "@/components/logo";
import { ThemeToggle } from "@/components/theme-toggle";
import { useCanControl, useRoomClient } from "@/hooks/use-room";
import { errorMessage } from "@/lib/errors";
import { teardownCall } from "@/services/call-service";
import { leaveRoom, roomActions } from "@/services/room-service";
import { teardownScreenSharing } from "@/services/screen-share-service";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { useScreenStore } from "@/stores/screen-store";
import { JoinCallButton } from "./call-button";
import { ConnectionIndicator } from "./connection-indicator";
import { InviteDialog } from "./invite-dialog";
import { SettingsDialog } from "./settings-dialog";

export function RoomHeader({ onToggleSidebar }: { onToggleSidebar: () => void }) {
  const client = useRoomClient();
  const router = useRouter();
  const room = useRoomStore((s) => s.room);
  const ownerName = useParticipantStore(
    (s) => s.participants.find((p) => p.id === room?.ownerId)?.displayName,
  );
  const participantCount = useParticipantStore((s) => s.participants.length);
  const canControl = useCanControl();
  const presenting = useScreenStore((s) => s.presenting);

  async function changeMode(value: string) {
    const mode = value as ViewingMode;
    if (!room || mode === room.mode) return;
    if (presenting && !window.confirm("Switching modes stops your screen share. Continue?")) return;
    try {
      await roomActions.changeMode(client, mode);
    } catch (error) {
      toast.error(errorMessage(error));
    }
  }

  async function leave() {
    await Promise.all([teardownScreenSharing(), teardownCall()]);
    await leaveRoom(client).catch(() => undefined);
    router.push("/");
  }

  return (
    <header className="flex h-14 shrink-0 items-center gap-2 border-b px-3 sm:gap-3 sm:px-4">
      <Logo compact />
      <div className="hidden min-w-0 flex-col sm:flex">
        <span
          className="flex items-center gap-1.5 truncate text-sm font-medium"
          data-testid="room-title"
        >
          {ownerName ? `${ownerName}’s room` : "Watch room"}
          {room?.settings.locked && (
            <LockIcon className="size-3.5 text-muted-foreground" aria-label="Locked" />
          )}
        </span>
        <span className="text-xs text-muted-foreground">
          {participantCount} of {room?.settings.maxParticipants ?? "—"} people
        </span>
      </div>

      <Tabs
        value={room?.mode ?? "screen"}
        onValueChange={(v) => void changeMode(v)}
        className="mx-auto"
      >
        <TabsList aria-label="Viewing mode">
          <TabsTrigger value="screen" disabled={!canControl} data-testid="mode-screen">
            <MonitorUpIcon /> <span className="hidden md:inline">Screen</span>
          </TabsTrigger>
          <TabsTrigger value="netflix" disabled={!canControl} data-testid="mode-netflix">
            <TvIcon /> <span className="hidden md:inline">Netflix</span>
          </TabsTrigger>
        </TabsList>
      </Tabs>

      <div className="flex items-center gap-1">
        <JoinCallButton />
        <ConnectionIndicator />
        <InviteDialog />
        {/* Phones: the theme is in Settings, leaving room for the call button. */}
        <div className="hidden sm:flex">
          <ThemeToggle />
        </div>
        <SettingsDialog />
        <Tooltip content="People">
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Toggle people panel"
            data-testid="sidebar-toggle"
            onClick={onToggleSidebar}
          >
            <PanelRightIcon />
          </Button>
        </Tooltip>
        <Tooltip content="Leave room">
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Leave room"
            data-testid="leave-room"
            onClick={() => void leave()}
          >
            <LogOutIcon />
          </Button>
        </Tooltip>
      </div>
    </header>
  );
}
