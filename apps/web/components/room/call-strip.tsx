"use client";

import { Button } from "@together/ui/components/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@together/ui/components/dropdown-menu";
import { Tooltip } from "@together/ui/components/tooltip";
import { cn } from "@together/ui/lib/utils";
import type { CallPeerState } from "@together/webrtc";
import {
  CheckIcon,
  ChevronUpIcon,
  LoaderCircleIcon,
  MicIcon,
  MicOffIcon,
  PhoneOffIcon,
  VideoIcon,
  VideoOffIcon,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { deviceErrorMessage, errorMessage } from "@/lib/errors";
import { initials } from "@/lib/format";
import {
  leaveCall,
  listCallDevices,
  selectCamera,
  selectMicrophone,
  toggleCamera,
  toggleMicrophone,
  type CallDevices,
} from "@/services/call-service";
import { useCallStore } from "@/stores/call-store";
import { useConnectionStore } from "@/stores/connection-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";

const PEER_STATE_LABELS: Record<Exclude<CallPeerState, "connected">, string> = {
  connecting: "Connecting…",
  reconnecting: "Reconnecting…",
  failed: "Can’t connect",
};

async function run(action: () => Promise<unknown>, device = false) {
  try {
    await action();
  } catch (error) {
    toast.error(device ? deviceErrorMessage(error) : errorMessage(error));
  }
}

/**
 * The call's video tiles and controls, shown above the stage while this tab is in the call.
 * `compact` keeps it small while a shared screen needs the space.
 */
export function CallStrip({ compact }: { compact: boolean }) {
  const joined = useCallStore((s) => s.joined);
  const me = useConnectionStore((s) => s.participantId);
  const members = useRoomStore((s) => s.room?.call.members);
  if (!joined || !members || !me) return null;

  // Yourself first, then everyone else in the order they joined.
  const ordered = [
    ...members.filter((m) => m.participantId === me),
    ...members.filter((m) => m.participantId !== me),
  ];

  return (
    <section
      aria-label="Call"
      className="mb-3 flex shrink-0 flex-col gap-2 sm:flex-row sm:items-center"
      data-testid="call-strip"
    >
      <ul className="flex min-w-0 flex-1 items-center gap-2 overflow-x-auto p-0.5">
        {ordered.map((member) => (
          <CallTile
            key={member.participantId}
            participantId={member.participantId}
            self={member.participantId === me}
            compact={compact}
          />
        ))}
        {ordered.length === 1 && (
          <li
            className="flex max-w-sm flex-col gap-0.5 px-2 text-sm text-muted-foreground"
            data-testid="call-waiting"
          >
            <span>Waiting for others to join the call…</span>
            <span className="text-xs">
              Tip: wear headphones, so what you’re watching doesn’t echo through your microphone.
            </span>
          </li>
        )}
      </ul>
      <CallControls />
    </section>
  );
}

function CallTile({
  participantId,
  self,
  compact,
}: {
  participantId: string;
  self: boolean;
  compact: boolean;
}) {
  const member = useRoomStore((s) =>
    s.room?.call.members.find((m) => m.participantId === participantId),
  );
  const name = useParticipantStore(
    (s) => s.participants.find((p) => p.id === participantId)?.displayName ?? "Someone",
  );
  const peer = useCallStore((s) => s.peers.find((p) => p.participantId === participantId));
  const localStream = useCallStore((s) => s.localStream);
  const speaking = useCallStore((s) => s.speaking.includes(participantId));
  if (!member) return null;

  const stream = self ? localStream : (peer?.stream ?? null);
  const state: CallPeerState = self ? "connected" : (peer?.state ?? "connecting");
  const showVideo =
    member.video && state === "connected" && !!stream && stream.getVideoTracks().length > 0;

  return (
    <li
      className={cn(
        "relative flex aspect-video shrink-0 items-center justify-center overflow-hidden rounded-lg bg-secondary ring-2 transition-shadow duration-150",
        compact ? "h-24 sm:h-28" : "h-32 sm:h-44",
        speaking ? "ring-success" : "ring-transparent",
      )}
      data-testid="call-tile"
      data-participant-name={name}
      data-self={self}
      data-state={state}
      data-video={showVideo}
      data-muted={!member.audio}
      data-speaking={speaking}
      aria-label={`${name}${self ? " (you)" : ""}${member.audio ? "" : ", muted"}`}
    >
      {showVideo ? (
        <TileVideo stream={stream} mirrored={self} />
      ) : (
        <span
          className={cn(
            "flex items-center justify-center rounded-full bg-background/60 font-semibold",
            compact ? "size-10 text-sm" : "size-14 text-base",
          )}
          aria-hidden="true"
        >
          {initials(name)}
        </span>
      )}
      <span className="absolute bottom-1.5 left-1.5 flex max-w-[calc(100%-0.75rem)] items-center gap-1 rounded bg-black/55 px-1.5 py-0.5 text-xs text-white">
        {!member.audio && (
          <MicOffIcon className="size-3 shrink-0 text-red-400" aria-hidden="true" />
        )}
        <span className="truncate">
          {name}
          {self && " (you)"}
        </span>
      </span>
      {state !== "connected" && (
        <span
          className="absolute inset-0 flex items-center justify-center gap-1.5 bg-black/50 text-xs text-white"
          role="status"
        >
          {state !== "failed" && <LoaderCircleIcon className="size-3.5 animate-spin" />}
          {PEER_STATE_LABELS[state]}
        </span>
      )}
    </li>
  );
}

/** Video only: call audio plays through <CallAudio>, so it keeps playing when tiles are hidden. */
function TileVideo({ stream, mirrored }: { stream: MediaStream | null; mirrored: boolean }) {
  const ref = useRef<HTMLVideoElement>(null);
  useEffect(() => {
    const video = ref.current;
    if (video && video.srcObject !== stream) video.srcObject = stream;
  }, [stream]);
  return (
    <video
      ref={ref}
      autoPlay
      playsInline
      muted
      className={cn("size-full object-cover", mirrored && "-scale-x-100")}
      data-testid="call-video"
    />
  );
}

function CallControls() {
  const microphoneOn = useCallStore((s) => s.microphoneOn);
  const cameraOn = useCallStore((s) => s.cameraOn);
  const [busy, setBusy] = useState<"mic" | "camera" | null>(null);

  async function toggle(kind: "mic" | "camera") {
    setBusy(kind);
    await run(kind === "mic" ? toggleMicrophone : toggleCamera, true);
    setBusy(null);
  }

  return (
    <div className="flex shrink-0 items-center gap-1 self-center" data-testid="call-controls">
      <Tooltip content={microphoneOn ? "Mute" : "Unmute"}>
        <Button
          variant={microphoneOn ? "secondary" : "outline"}
          size="icon"
          className={cn(!microphoneOn && "text-destructive hover:text-destructive")}
          aria-label={microphoneOn ? "Mute microphone" : "Unmute microphone"}
          aria-pressed={!microphoneOn}
          disabled={busy === "mic"}
          onClick={() => void toggle("mic")}
          data-testid="call-mic"
          data-on={microphoneOn}
        >
          {microphoneOn ? <MicIcon /> : <MicOffIcon />}
        </Button>
      </Tooltip>
      <Tooltip content={cameraOn ? "Turn camera off" : "Turn camera on"}>
        <Button
          variant={cameraOn ? "secondary" : "outline"}
          size="icon"
          className={cn(!cameraOn && "text-destructive hover:text-destructive")}
          aria-label={cameraOn ? "Turn camera off" : "Turn camera on"}
          aria-pressed={!cameraOn}
          disabled={busy === "camera"}
          onClick={() => void toggle("camera")}
          data-testid="call-camera"
          data-on={cameraOn}
        >
          {cameraOn ? <VideoIcon /> : <VideoOffIcon />}
        </Button>
      </Tooltip>
      <DeviceMenu />
      <Tooltip content="Leave call">
        <Button
          variant="destructive"
          size="icon"
          aria-label="Leave call"
          onClick={() => void run(leaveCall)}
          data-testid="leave-call"
        >
          <PhoneOffIcon />
        </Button>
      </Tooltip>
    </div>
  );
}

function DeviceMenu() {
  const [devices, setDevices] = useState<CallDevices | null>(null);
  return (
    <DropdownMenu
      onOpenChange={(open) => {
        if (open)
          void listCallDevices()
            .then(setDevices)
            .catch(() => setDevices(null));
      }}
    >
      <Tooltip content="Microphone and camera">
        <DropdownMenuTrigger asChild>
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Choose microphone and camera"
            data-testid="call-devices"
          >
            <ChevronUpIcon />
          </Button>
        </DropdownMenuTrigger>
      </Tooltip>
      <DropdownMenuContent align="end" className="w-72">
        <DeviceGroup
          label="Microphone"
          devices={devices?.microphones}
          selected={devices?.microphoneId ?? null}
          onSelect={(id) => void run(() => selectMicrophone(id), true)}
        />
        <DropdownMenuSeparator />
        <DeviceGroup
          label="Camera"
          devices={devices?.cameras}
          selected={devices?.cameraId ?? null}
          onSelect={(id) => void run(() => selectCamera(id), true)}
        />
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function DeviceGroup({
  label,
  devices,
  selected,
  onSelect,
}: {
  label: string;
  devices: MediaDeviceInfo[] | undefined;
  selected: string | null;
  onSelect: (deviceId: string) => void;
}) {
  return (
    <>
      <DropdownMenuLabel>{label}</DropdownMenuLabel>
      {devices && devices.length > 0 ? (
        devices.map((device, index) => (
          <DropdownMenuItem key={device.deviceId} onSelect={() => onSelect(device.deviceId)}>
            <CheckIcon className={cn(device.deviceId !== selected && "opacity-0")} />
            <span className="truncate">{device.label || `${label} ${index + 1}`}</span>
          </DropdownMenuItem>
        ))
      ) : (
        <DropdownMenuItem disabled>
          {devices ? `No ${label.toLowerCase()} found` : "…"}
        </DropdownMenuItem>
      )}
    </>
  );
}
