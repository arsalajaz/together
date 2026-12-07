"use client";

import { Button } from "@together/ui/components/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@together/ui/components/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@together/ui/components/dropdown-menu";
import { Tooltip } from "@together/ui/components/tooltip";
import {
  EllipsisIcon,
  KeyboardIcon,
  LockIcon,
  LogOutIcon,
  MoonIcon,
  SettingsIcon,
  SunIcon,
} from "lucide-react";
import { useTheme } from "next-themes";
import { useRouter } from "next/navigation";
import { useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { AvatarStack } from "@/components/avatar";
import { Logo } from "@/components/logo";
import { useRoomClient } from "@/hooks/use-room";
import { peopleCount } from "@/lib/format";
import { teardownCall } from "@/services/call-service";
import { leaveRoom } from "@/services/room-service";
import { teardownScreenSharing } from "@/services/screen-share-service";
import { useCallStore } from "@/stores/call-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { useRoomUiStore } from "@/stores/room-ui-store";
import { useScreenStore } from "@/stores/screen-store";
import { JoinCallButton } from "./call-button";
import { ConnectionIndicator } from "./connection-indicator";
import { InviteDialog } from "./invite-dialog";
import { ModeSwitch } from "./mode-switch";

export function RoomHeader({ onToggleSidebar }: { onToggleSidebar: () => void }) {
  const room = useRoomStore((s) => s.room);
  const ownerName = useParticipantStore(
    (s) => s.participants.find((p) => p.id === room?.ownerId)?.displayName,
  );
  const participantCount = useParticipantStore((s) => s.participants.length);

  return (
    <header className="flex h-14 shrink-0 items-center gap-1.5 border-b bg-background px-3 sm:gap-3 sm:px-4">
      <div className="max-sm:hidden">
        <Logo compact />
      </div>
      <div className="hidden min-w-0 flex-col sm:flex">
        <span
          className="flex items-center gap-1.5 truncate font-display text-base leading-tight font-semibold"
          data-testid="room-title"
        >
          <span className="truncate">{ownerName ? `${ownerName}’s room` : "Watch room"}</span>
          {room?.settings.locked && (
            <Tooltip content="Locked: nobody new can join">
              <LockIcon className="size-3.5 shrink-0 text-muted-foreground" aria-label="Locked" />
            </Tooltip>
          )}
        </span>
        <span className="text-xs text-muted-foreground">{peopleCount(participantCount)} here</span>
      </div>

      <ModeSwitch className="sm:mx-auto" />

      <div className="ml-auto flex items-center gap-1 sm:ml-0">
        <ConnectionIndicator />
        <PeopleButton onClick={onToggleSidebar} />
        <JoinCallButton />
        <InviteDialog />
        <RoomMenu />
        <LeaveButton />
      </div>
    </header>
  );
}

/** Faces of the people here; opens the people panel. */
function PeopleButton({ onClick }: { onClick: () => void }) {
  const names = useParticipantStore(useShallow((s) => s.participants.map((p) => p.displayName)));
  return (
    <Tooltip content="People in the room">
      <Button
        variant="ghost"
        size="sm"
        className="px-1"
        aria-label={`People in the room: ${names.length}`}
        data-testid="sidebar-toggle"
        onClick={onClick}
      >
        <AvatarStack names={names} max={2} />
      </Button>
    </Tooltip>
  );
}

function RoomMenu() {
  const { resolvedTheme, setTheme } = useTheme();
  const open = useRoomUiStore((s) => s.open);
  const dark = resolvedTheme !== "light";
  return (
    // Not modal: the dialogs it opens take over focus and pointer handling.
    <DropdownMenu modal={false}>
      <Tooltip content="More">
        <DropdownMenuTrigger asChild>
          <Button variant="ghost" size="icon-sm" aria-label="More options" data-testid="room-menu">
            <EllipsisIcon />
          </Button>
        </DropdownMenuTrigger>
      </Tooltip>
      <DropdownMenuContent align="end" className="w-52">
        <DropdownMenuItem onSelect={() => open("settings")} data-testid="settings-button">
          <SettingsIcon /> Settings
        </DropdownMenuItem>
        <DropdownMenuItem
          onSelect={() => setTheme(dark ? "light" : "dark")}
          data-testid="room-theme-toggle"
        >
          {dark ? <SunIcon /> : <MoonIcon />} {dark ? "Light theme" : "Dark theme"}
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => open("shortcuts")} data-testid="shortcuts-button">
          <KeyboardIcon /> Keyboard shortcuts
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** Leaves straight away, or asks first when that would end a share or a call. */
function LeaveButton() {
  const client = useRoomClient();
  const router = useRouter();
  const presenting = useScreenStore((s) => s.presenting);
  const inCall = useCallStore((s) => s.joined);
  const [confirming, setConfirming] = useState(false);
  const [leaving, setLeaving] = useState(false);

  async function leave() {
    setLeaving(true);
    await Promise.all([teardownScreenSharing(), teardownCall()]);
    await leaveRoom(client).catch(() => undefined);
    router.push("/");
  }

  const consequence =
    presenting && inCall
      ? "You’ll stop sharing your screen and leave the call."
      : presenting
        ? "You’ll stop sharing your screen."
        : "You’ll leave the call.";

  return (
    <>
      <Tooltip content="Leave the room">
        <Button
          variant="ghost"
          size="sm"
          className="max-lg:w-8 max-lg:px-0"
          aria-label="Leave room"
          data-testid="leave-room"
          disabled={leaving}
          onClick={() => (presenting || inCall ? setConfirming(true) : void leave())}
        >
          <LogOutIcon /> <span className="max-lg:hidden">Leave</span>
        </Button>
      </Tooltip>
      <Dialog open={confirming} onOpenChange={setConfirming}>
        <DialogContent showClose={false} className="max-w-sm" data-testid="leave-dialog">
          <DialogHeader>
            <DialogTitle>Leave the room?</DialogTitle>
            <DialogDescription>
              {consequence} You can come back any time with the same link.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setConfirming(false)}>
              Stay
            </Button>
            <Button
              variant="destructive"
              disabled={leaving}
              onClick={() => void leave()}
              data-testid="leave-confirm"
            >
              Leave room
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
