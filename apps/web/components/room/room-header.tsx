"use client";

import { Button } from "@vibe/ui/components/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@vibe/ui/components/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@vibe/ui/components/dropdown-menu";
import { Tooltip } from "@vibe/ui/components/tooltip";
import { cn } from "@vibe/ui/lib/utils";
import {
  EllipsisIcon,
  KeyboardIcon,
  LockIcon,
  LogOutIcon,
  MonitorUpIcon,
  MoonIcon,
  SettingsIcon,
  SunIcon,
  TvMinimalPlayIcon,
  UserPlusIcon,
} from "lucide-react";
import { useTheme } from "next-themes";
import { useRouter } from "next/navigation";
import { useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { Logo } from "@/components/logo";
import { useAlone, useCanControl, useRoomClient } from "@/hooks/use-room";
import { roomTitle } from "@/lib/format";
import { teardownCall } from "@/services/call-service";
import { leaveRoom } from "@/services/room-service";
import { teardownScreenSharing } from "@/services/screen-share-service";
import { useCallStore } from "@/stores/call-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { useRoomUiStore } from "@/stores/room-ui-store";
import { useScreenStore } from "@/stores/screen-store";
import { ChatButton } from "./chat-panel";
import { ConnectionIndicator } from "./connection-indicator";
import { useModeChange } from "./mode-switch";
import { PeopleButton } from "./people-panel";

/** The room's minimal header: a floating bar with who's here and the few room-wide actions. */
export function RoomHeader({ className }: { className?: string }) {
  return (
    <header className={cn("relative z-30 shrink-0 px-3 pt-3 sm:px-4", className)}>
      <div className="glass flex h-14 items-center gap-2 rounded-2xl pr-2 pl-3 sm:gap-3 sm:pl-4">
        <Logo className="max-sm:hidden" />
        <span className="h-6 w-px shrink-0 bg-foreground/10 max-sm:hidden" aria-hidden="true" />
        <RoomTitle />
        <div className="ml-auto flex shrink-0 items-center gap-1 sm:gap-1.5">
          <ConnectionIndicator />
          <PeopleButton variant="header" />
          <ChatButton />
          <InviteButton />
          <LeaveButton />
          <RoomMenu />
        </div>
      </div>
    </header>
  );
}

/** "Arsal & Sarah’s room": personal, from who is here. */
function RoomTitle() {
  const ownerId = useRoomStore((s) => s.room?.ownerId);
  const locked = useRoomStore((s) => s.room?.settings.locked ?? false);
  const ownerName = useParticipantStore(
    (s) => s.participants.find((p) => p.id === ownerId)?.displayName,
  );
  const others = useParticipantStore(
    useShallow((s) => s.participants.filter((p) => p.id !== ownerId).map((p) => p.displayName)),
  );
  return (
    <h1
      className="flex min-w-0 items-center gap-1.5 text-[15px] font-semibold"
      data-testid="room-title"
    >
      <span className="truncate">{roomTitle(ownerName, others)}</span>
      {locked && (
        <Tooltip content="Locked: nobody new can join">
          <LockIcon className="size-3.5 shrink-0 text-muted-foreground" aria-label="Locked" />
        </Tooltip>
      )}
    </h1>
  );
}

function InviteButton() {
  const open = useRoomUiStore((s) => s.open);
  // The headline action while nobody else is here; a quieter one once friends have arrived.
  const alone = useAlone();
  return (
    <Button
      size="sm"
      variant={alone ? "default" : "secondary"}
      className="max-sm:w-8 max-sm:px-0"
      onClick={() => open("invite")}
      data-testid="invite-button"
    >
      <UserPlusIcon /> <span className="max-sm:sr-only">Invite</span>
    </Button>
  );
}

function RoomMenu() {
  const { resolvedTheme, setTheme } = useTheme();
  const open = useRoomUiStore((s) => s.open);
  const mode = useRoomStore((s) => s.room?.mode ?? "screen");
  const canControl = useCanControl();
  const { changeMode, dialog } = useModeChange();
  const dark = resolvedTheme === "dark";
  return (
    <>
      {/* Not modal: the dialogs it opens take over focus and pointer handling. */}
      <DropdownMenu modal={false}>
        <Tooltip content="More">
          <DropdownMenuTrigger asChild>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="More options"
              data-testid="room-menu"
            >
              <EllipsisIcon />
            </Button>
          </DropdownMenuTrigger>
        </Tooltip>
        <DropdownMenuContent align="end" className="w-56">
          {mode === "screen" ? (
            <DropdownMenuItem
              disabled={!canControl}
              onSelect={() => changeMode("netflix")}
              data-testid="menu-mode-netflix"
            >
              <TvMinimalPlayIcon /> Watch Netflix instead
            </DropdownMenuItem>
          ) : (
            <DropdownMenuItem
              disabled={!canControl}
              onSelect={() => changeMode("screen")}
              data-testid="menu-mode-screen"
            >
              <MonitorUpIcon /> Share a screen instead
            </DropdownMenuItem>
          )}
          <DropdownMenuSeparator />
          <DropdownMenuItem onSelect={() => open("settings")} data-testid="settings-button">
            <SettingsIcon /> Settings
          </DropdownMenuItem>
          <DropdownMenuItem
            onSelect={() => setTheme(dark ? "light" : "dark")}
            data-testid="room-theme-toggle"
          >
            {dark ? <SunIcon /> : <MoonIcon />} {dark ? "Light appearance" : "Dark appearance"}
          </DropdownMenuItem>
          <DropdownMenuItem onSelect={() => open("shortcuts")} data-testid="shortcuts-button">
            <KeyboardIcon /> Keyboard shortcuts
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      {dialog}
    </>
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
      <Button
        variant="secondary"
        size="sm"
        className="max-lg:w-8 max-lg:px-0"
        aria-label="Leave room"
        data-testid="leave-room"
        disabled={leaving}
        onClick={() => (presenting || inCall ? setConfirming(true) : void leave())}
      >
        <LogOutIcon /> <span className="max-lg:hidden">Leave room</span>
      </Button>
      <Dialog open={confirming} onOpenChange={setConfirming}>
        <DialogContent showClose={false} className="max-w-sm" data-testid="leave-dialog">
          <DialogHeader>
            <DialogTitle>Leave the room?</DialogTitle>
            <DialogDescription>
              {consequence} You can come back any time with the same link.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="secondary" onClick={() => setConfirming(false)}>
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
