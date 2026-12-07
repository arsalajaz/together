"use client";

import { Button } from "@together/ui/components/button";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@together/ui/components/dropdown-menu";
import { cn } from "@together/ui/lib/utils";
import { isDisplayCaptureSupported, isNoiseReductionSupported } from "@together/webrtc";
import {
  AppWindowIcon,
  CheckIcon,
  ChevronUpIcon,
  LoaderCircleIcon,
  MaximizeIcon,
  MicIcon,
  MicOffIcon,
  MinimizeIcon,
  MonitorIcon,
  MonitorOffIcon,
  MonitorUpIcon,
  PanelTopIcon,
  PhoneOffIcon,
  PictureInPicture2Icon,
  SquareArrowOutUpLeftIcon,
  VideoIcon,
  VideoOffIcon,
} from "lucide-react";
import { useContext, useState, useSyncExternalStore } from "react";
import { toast } from "sonner";
import { useRoomClient } from "@/hooks/use-room";
import { deviceErrorMessage, errorMessage } from "@/lib/errors";
import { closeCallPopout, isPopoutSupported, openCallPopout } from "@/services/call-popout-service";
import {
  leaveCall,
  listCallDevices,
  selectCamera,
  selectMicrophone,
  setNoiseReduction,
  toggleCamera,
  toggleMicrophone,
  type CallDevices,
} from "@/services/call-service";
import { setShareAudio, startSharing, stopSharing } from "@/services/screen-share-service";
import { useCallStore } from "@/stores/call-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useRoomStore } from "@/stores/room-store";
import { useScreenStore } from "@/stores/screen-store";
import { Hint, InPopoutContext } from "./hint";
import { LayoutMenu } from "./layout-menu";
import { useCallStage, useStageContent } from "./use-stage";

const noopSubscribe = () => () => undefined;

/** Browser capabilities are only known on the client. */
function useSupported(check: () => boolean): boolean {
  return useSyncExternalStore(noopSubscribe, check, () => false);
}

async function run(action: () => Promise<unknown>, kind: "device" | "share" | "other" = "other") {
  try {
    await action();
  } catch (error) {
    // Closing the browser's share picker is a normal cancellation.
    if (kind === "share" && error instanceof DOMException && error.name === "NotAllowedError")
      return;
    toast.error(kind === "device" ? deviceErrorMessage(error) : errorMessage(error));
  }
}

/**
 * The call's controls. The page has them all; the picture-in-picture window has the
 * microphone, camera, a way back to the tab and leaving.
 */
export function CallControls({ variant }: { variant: "page" | "popout" }) {
  const page = variant === "page";
  return (
    <div
      className="flex shrink-0 flex-wrap items-center justify-center gap-1"
      data-testid="call-controls"
    >
      <MicrophoneButton />
      <CameraButton />
      {page && <DeviceMenu />}
      {page && <Divider />}
      {page && <PresentControl />}
      {page && <LayoutMenu />}
      <PopoutButton />
      {page && <FullscreenButton />}
      <Divider />
      <Hint label="Leave call">
        <Button
          variant="destructive"
          size="icon"
          aria-label="Leave call"
          onClick={() => void run(leaveCall)}
          data-testid="leave-call"
        >
          <PhoneOffIcon />
        </Button>
      </Hint>
    </div>
  );
}

function Divider() {
  return <span className="mx-1 h-5 w-px bg-border max-sm:hidden" aria-hidden="true" />;
}

function MicrophoneButton() {
  const on = useCallStore((s) => s.microphoneOn);
  const [busy, setBusy] = useState(false);
  const label = on ? "Mute" : "Unmute";
  return (
    <Hint label={label}>
      <Button
        variant={on ? "secondary" : "outline"}
        size="icon"
        className={cn(!on && "text-destructive hover:text-destructive")}
        aria-label={on ? "Mute microphone" : "Unmute microphone"}
        aria-pressed={!on}
        disabled={busy}
        onClick={async () => {
          setBusy(true);
          await run(toggleMicrophone, "device");
          setBusy(false);
        }}
        data-testid="call-mic"
        data-on={on}
      >
        {on ? <MicIcon /> : <MicOffIcon />}
      </Button>
    </Hint>
  );
}

function CameraButton() {
  const on = useCallStore((s) => s.cameraOn);
  const [busy, setBusy] = useState(false);
  const label = on ? "Turn camera off" : "Turn camera on";
  return (
    <Hint label={label}>
      <Button
        variant={on ? "secondary" : "outline"}
        size="icon"
        className={cn(!on && "text-destructive hover:text-destructive")}
        aria-label={label}
        aria-pressed={!on}
        disabled={busy}
        onClick={async () => {
          setBusy(true);
          await run(toggleCamera, "device");
          setBusy(false);
        }}
        data-testid="call-camera"
        data-on={on}
      >
        {on ? <VideoIcon /> : <VideoOffIcon />}
      </Button>
    </Hint>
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
      <Hint label="Microphone and camera">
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
      </Hint>
      <DropdownMenuContent side="top" align="start" className="w-72">
        <DeviceGroup
          label="Microphone"
          devices={devices?.microphones}
          selected={devices?.microphoneId ?? null}
          onSelect={(id) => void run(() => selectMicrophone(id), "device")}
        />
        <NoiseReductionItem />
        <DropdownMenuSeparator />
        <DeviceGroup
          label="Camera"
          devices={devices?.cameras}
          selected={devices?.cameraId ?? null}
          onSelect={(id) => void run(() => selectCamera(id), "device")}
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

/** RNNoise on the microphone. The menu stays open, as for other on/off settings. */
function NoiseReductionItem() {
  const on = useCallStore((s) => s.noiseReduction);
  const supported = useSupported(isNoiseReductionSupported);
  if (!supported) return null;
  return (
    <>
      <DropdownMenuSeparator />
      <DropdownMenuCheckboxItem
        checked={on}
        onCheckedChange={(checked) => void run(() => setNoiseReduction(checked === true))}
        onSelect={(event) => event.preventDefault()}
        data-testid="call-noise-reduction"
      >
        <span className="flex flex-col">
          Reduce background noise
          <span className="text-xs text-muted-foreground">
            Filters out typing, fans and other sounds
          </span>
        </span>
      </DropdownMenuCheckboxItem>
    </>
  );
}

const SHARE_SOURCES = [
  { surface: "browser", label: "Browser tab", icon: PanelTopIcon, testId: "present-tab" },
  { surface: "window", label: "Window", icon: AppWindowIcon, testId: "present-window" },
  { surface: "monitor", label: "Entire screen", icon: MonitorIcon, testId: "present-screen" },
] as const;

/**
 * Share a screen from the call (in screen-sharing mode, while nobody else is sharing), or
 * stop sharing it.
 */
function PresentControl() {
  const client = useRoomClient();
  const content = useStageContent();
  const mode = useRoomStore((s) => s.room?.mode ?? "screen");
  const live = useRoomStore((s) => s.room?.screen.status === "live");
  const presenting = useScreenStore((s) => s.presenting);
  const starting = useScreenStore((s) => s.starting);
  const shareAudio = usePreferencesStore((s) => s.shareAudio);
  const supported = useSupported(isDisplayCaptureSupported);
  if (mode !== "screen" || !supported) return null;

  if (presenting && content === "presenting") {
    return (
      <Hint label="Stop sharing your screen">
        <Button
          variant="outline"
          className="text-destructive hover:text-destructive max-md:w-9 max-md:px-0"
          aria-label="Stop presenting"
          onClick={() => void run(stopSharing)}
          data-testid="call-stop-present"
        >
          <MonitorOffIcon /> <span className="max-md:hidden">Stop</span>
        </Button>
      </Hint>
    );
  }
  if (live) return null;

  return (
    <DropdownMenu>
      <Hint label="Share your screen with the room">
        <DropdownMenuTrigger asChild>
          <Button
            variant="ghost"
            className="max-md:w-9 max-md:px-0"
            aria-label="Present"
            disabled={starting}
            data-testid="call-present"
          >
            {starting ? <LoaderCircleIcon className="animate-spin" /> : <MonitorUpIcon />}
            <span className="max-md:hidden">Present</span>
          </Button>
        </DropdownMenuTrigger>
      </Hint>
      <DropdownMenuContent side="top" className="w-56">
        <DropdownMenuLabel>Share</DropdownMenuLabel>
        {SHARE_SOURCES.map(({ surface, label, icon: Icon, testId }) => (
          <DropdownMenuItem
            key={surface}
            onSelect={() => void run(() => startSharing(client, { surface }), "share")}
            data-testid={testId}
          >
            <Icon /> {label}
          </DropdownMenuItem>
        ))}
        <DropdownMenuSeparator />
        <DropdownMenuCheckboxItem
          checked={shareAudio}
          onCheckedChange={(checked) => setShareAudio(checked === true)}
          onSelect={(event) => event.preventDefault()}
        >
          Share audio
        </DropdownMenuCheckboxItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** Opens the call in a window on top of other tabs (or, inside that window, goes back). */
function PopoutButton() {
  const supported = useSupported(isPopoutSupported);
  const open = useCallStore((s) => s.popout !== null);
  const inPopout = useContext(InPopoutContext);
  if (!supported) return null;

  if (inPopout) {
    return (
      <Hint label="Back to the tab">
        <Button
          variant="ghost"
          size="icon"
          aria-label="Back to the tab"
          onClick={() => closeCallPopout()}
          data-testid="popout-close"
        >
          <SquareArrowOutUpLeftIcon />
        </Button>
      </Hint>
    );
  }
  const label = open ? "Close the picture-in-picture window" : "Keep the call on top of other tabs";
  return (
    <Hint label={label}>
      <Button
        variant={open ? "secondary" : "ghost"}
        size="icon"
        className="max-md:hidden"
        aria-label="Picture-in-picture"
        aria-pressed={open}
        onClick={() => {
          if (open) closeCallPopout();
          else void run(openCallPopout);
        }}
        data-testid="call-popout"
      >
        <PictureInPicture2Icon />
      </Button>
    </Hint>
  );
}

function FullscreenButton() {
  const stage = useCallStage();
  const supported = useSupported(() => document.fullscreenEnabled);
  if (!stage || !supported) return null;
  const label = stage.fullscreen ? "Exit full screen" : "Full screen";
  return (
    <Hint label={label}>
      <Button
        variant={stage.fullscreen ? "secondary" : "ghost"}
        size="icon"
        aria-label={label}
        aria-pressed={stage.fullscreen}
        onClick={() => void stage.toggleFullscreen()}
        data-testid="call-fullscreen"
      >
        {stage.fullscreen ? <MinimizeIcon /> : <MaximizeIcon />}
      </Button>
    </Hint>
  );
}
