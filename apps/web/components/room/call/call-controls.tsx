"use client";

import { Button } from "@vibe/ui/components/button";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@vibe/ui/components/dropdown-menu";
import { cn } from "@vibe/ui/lib/utils";
import {
  CALL_MODES,
  type CallMode,
  isDisplayCaptureSupported,
  isNoiseReductionSupported,
} from "@vibe/webrtc";
import {
  CheckIcon,
  ChevronUpIcon,
  LoaderCircleIcon,
  MaximizeIcon,
  MicIcon,
  MicOffIcon,
  MinimizeIcon,
  MonitorOffIcon,
  MonitorUpIcon,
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
  setAllowPhotos,
  setCallMode,
  setNoiseReduction,
  toggleCamera,
  toggleMicrophone,
  type CallDevices,
} from "@/services/call-service";
import { startSharing, stopSharing } from "@/services/screen-share-service";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useCallStore } from "@/stores/call-store";
import { useRoomStore } from "@/stores/room-store";
import { useScreenStore } from "@/stores/screen-store";
import { DockDivider, DockShell } from "../room-dock";
import { PeopleButton } from "../people-panel";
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

/** Off: an inverted circle, like FaceTime, so a muted microphone or camera is obvious. */
const offClass = "bg-foreground text-background hover:bg-foreground/85";

/**
 * The call's controls, in the floating dock. The page has them all; the picture-in-picture window
 * has the microphone, camera, a way back to the tab and leaving.
 */
export function CallControls({
  variant,
  className,
}: {
  variant: "page" | "popout";
  className?: string;
}) {
  const page = variant === "page";
  return (
    <DockShell label="Call controls" className={cn("shrink-0", className)} testId="call-controls">
      {page && <PeopleButton variant="dock" />}
      <MicrophoneButton />
      <CameraButton />
      {page && <DeviceMenu />}
      {page && <DockDivider />}
      {page && <PresentControl />}
      {page && <LayoutMenu />}
      <PopoutButton />
      {page && <FullscreenButton />}
      <DockDivider />
      <Hint label="Leave call">
        <Button
          variant="destructive"
          size="icon-lg"
          aria-label="Leave call"
          onClick={() => void run(leaveCall)}
          data-testid="leave-call"
        >
          <PhoneOffIcon />
        </Button>
      </Hint>
    </DockShell>
  );
}

function MicrophoneButton() {
  const on = useCallStore((s) => s.microphoneOn);
  const [busy, setBusy] = useState(false);
  const label = on ? "Mute" : "Unmute";
  return (
    <Hint label={label}>
      <Button
        variant="secondary"
        size="icon-lg"
        className={cn(!on && offClass)}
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
  const audioOnly = usePreferencesStore((s) => s.callMode === "audio");
  const label = audioOnly
    ? "Camera unavailable in Audio only"
    : on
      ? "Turn camera off"
      : "Turn camera on";
  return (
    <Hint label={label}>
      <Button
        variant="secondary"
        size="icon-lg"
        className={cn(!on && offClass)}
        aria-label={label}
        aria-pressed={!on}
        disabled={busy || audioOnly}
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
  const mode = usePreferencesStore((s) => s.callMode);
  const enhance = usePreferencesStore((s) => s.callEnhancement);
  const allowPhotos = usePreferencesStore((s) => s.callAllowPhotos);
  const updatePrefs = usePreferencesStore((s) => s.update);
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
            className="-ml-1"
            aria-label="Choose microphone and camera"
            data-testid="call-devices"
          >
            <ChevronUpIcon />
          </Button>
        </DropdownMenuTrigger>
      </Hint>
      <DropdownMenuContent
        side="top"
        align="start"
        className="max-h-[var(--radix-dropdown-menu-content-available-height)] w-72 overflow-y-auto"
      >
        <DropdownMenuLabel>Call quality</DropdownMenuLabel>
        <DropdownMenuRadioGroup
          value={mode}
          onValueChange={(value) => void run(() => setCallMode(value as CallMode))}
        >
          {CALL_MODES.map((value) => (
            <DropdownMenuRadioItem key={value} value={value} data-testid={`call-mode-${value}`}>
              {value === "auto" ? "Automatic" : value === "saver" ? "Data saver" : "Audio only"}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
        <DropdownMenuSeparator />
        <DropdownMenuCheckboxItem
          checked={enhance}
          onCheckedChange={(checked) => updatePrefs({ callEnhancement: checked === true })}
          onSelect={(event) => event.preventDefault()}
          data-testid="call-enhancement-menu"
        >
          <span className="flex flex-col">
            Enhance incoming cameras
            <span className="text-xs text-muted-foreground">
              Reduce noise and brighten dim video for you only
            </span>
          </span>
        </DropdownMenuCheckboxItem>
        <DropdownMenuCheckboxItem
          checked={allowPhotos}
          onCheckedChange={(checked) => setAllowPhotos(checked === true)}
          onSelect={(event) => event.preventDefault()}
          data-testid="call-allow-photos"
        >
          <span className="flex flex-col">
            Let others take photos of you
            <span className="text-xs text-muted-foreground">
              A still from your camera goes to them only. You’ll see who took it.
            </span>
          </span>
        </DropdownMenuCheckboxItem>
        <DropdownMenuSeparator />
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

/**
 * Share a screen from the call (in screen-sharing mode, while nobody else is sharing), or stop
 * sharing it. The browser's own picker asks what to share: a tab, a window or the whole screen.
 */
function PresentControl() {
  const client = useRoomClient();
  const content = useStageContent();
  const mode = useRoomStore((s) => s.room?.mode ?? "screen");
  const live = useRoomStore((s) => s.room?.screen.status === "live");
  const presenting = useScreenStore((s) => s.presenting);
  const starting = useScreenStore((s) => s.starting);
  const supported = useSupported(isDisplayCaptureSupported);
  if (mode !== "screen" || !supported) return null;

  if (presenting && content === "presenting") {
    return (
      <Hint label="Stop sharing your screen">
        <Button
          variant="secondary"
          className="h-11 px-4 text-destructive max-md:w-11 max-md:px-0"
          aria-label="Stop sharing"
          onClick={() => void run(stopSharing)}
          data-testid="call-stop-present"
        >
          <MonitorOffIcon className="size-5" /> <span className="max-md:hidden">Stop sharing</span>
        </Button>
      </Hint>
    );
  }
  if (live) return null;

  return (
    <Hint label="Share your screen with the room">
      <Button
        variant="secondary"
        className="h-11 px-4 max-md:w-11 max-md:px-0"
        aria-label="Share screen"
        disabled={starting}
        onClick={() => void run(() => startSharing(client, { surface: "browser" }), "share")}
        data-testid="call-present"
      >
        {starting ? (
          <LoaderCircleIcon className="size-5 animate-spin" />
        ) : (
          <MonitorUpIcon className="size-5" />
        )}
        <span className="max-md:hidden">Share screen</span>
      </Button>
    </Hint>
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
          size="icon-lg"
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
        size="icon-lg"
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
        size="icon-lg"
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
