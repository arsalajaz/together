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
import { Label } from "@vibe/ui/components/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@vibe/ui/components/select";
import { cn } from "@vibe/ui/lib/utils";
import { type CallMode, AudioLevelMeter, captureCamera, captureMicrophone } from "@vibe/webrtc";
import {
  LoaderCircleIcon,
  MicIcon,
  MicOffIcon,
  PhoneIcon,
  VideoIcon,
  VideoOffIcon,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { Avatar } from "@/components/avatar";
import { useMe, useRoomClient } from "@/hooks/use-room";
import { deviceErrorMessage } from "@/lib/errors";
import { setCallMode } from "@/services/call-service";
import { useCallStore } from "@/stores/call-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { joinCallWithFeedback } from "../call-button";

type Kind = "audio" | "video";

function tracksOf(stream: MediaStream, kind: Kind): MediaStreamTrack[] {
  return kind === "audio" ? stream.getAudioTracks() : stream.getVideoTracks();
}

function releaseTracks(stream: MediaStream, kind?: Kind): void {
  const tracks = kind ? tracksOf(stream, kind) : stream.getTracks();
  for (const track of tracks) {
    track.stop();
    stream.removeTrack(track);
  }
}

/**
 * The step before a call: see yourself, check the microphone moves the meter, pick devices
 * and choose what's on. Opened by the header's call button and the "started a call" toast.
 */
export function CallLobby() {
  const open = useCallStore((s) => s.lobbyOpen);
  const set = useCallStore((s) => s.set);
  return (
    <Dialog open={open} onOpenChange={(next) => set({ lobbyOpen: next })}>
      <DialogContent className="max-w-lg" data-testid="call-lobby">
        {/* Mounted only while open: closing releases the preview's camera and microphone. */}
        {open && <LobbyBody />}
      </DialogContent>
    </Dialog>
  );
}

function LobbyBody() {
  const client = useRoomClient();
  const me = useMe();
  const setCall = useCallStore((s) => s.set);
  const prefs = usePreferencesStore();
  const memberIds = useRoomStore(
    useShallow((s) => s.room?.call.members.map((m) => m.participantId) ?? []),
  );
  const memberNames = useParticipantStore(
    useShallow((s) =>
      memberIds
        .map((id) => s.participants.find((p) => p.id === id)?.displayName)
        .filter((name): name is string => !!name),
    ),
  );

  // One stream for the preview; the call takes it over on joining.
  const stream = useMemo(() => new MediaStream(), []);
  const [, setVersion] = useState(0);
  const refresh = useCallback(() => setVersion((v) => v + 1), []);
  const [busy, setBusy] = useState<Kind | null>(null);
  const [errors, setErrors] = useState<Record<Kind, unknown>>({ audio: null, video: null });
  const [devices, setDevices] = useState<MediaDeviceInfo[]>([]);
  // One token per mount: once it's dead (the lobby closed), captures in flight are dropped.
  const session = useRef({ live: false });
  const handedOff = useRef(false);

  const capture = useCallback(
    async (kind: Kind, deviceId: string | null) => {
      const token = session.current;
      const stale = () => !token.live;
      setBusy(kind);
      setErrors((e) => ({ ...e, [kind]: null }));
      releaseTracks(stream, kind);
      try {
        const track =
          kind === "audio" ? await captureMicrophone(deviceId) : await captureCamera(deviceId);
        if (stale()) {
          track.stop();
          return;
        }
        stream.addTrack(track);
        // Labels are only known once a permission was granted.
        const found = await navigator.mediaDevices.enumerateDevices();
        if (!stale()) setDevices(found);
      } catch (error) {
        if (!stale()) setErrors((e) => ({ ...e, [kind]: error }));
      } finally {
        if (!stale()) {
          setBusy(null);
          refresh();
        }
      }
    },
    [stream, refresh],
  );

  // Start with what was chosen last time (the camera is off unless turned on before).
  useEffect(() => {
    const token = { live: true };
    session.current = token;
    const { callMicrophone, callCamera, microphoneId, cameraId } = usePreferencesStore.getState();
    void (async () => {
      if (callMicrophone) await capture("audio", microphoneId);
      if (callCamera && usePreferencesStore.getState().callMode !== "audio" && token.live)
        await capture("video", cameraId);
    })();
    return () => {
      token.live = false;
      if (!handedOff.current) releaseTracks(stream);
    };
  }, [capture, stream]);

  const audioTrack = stream.getAudioTracks()[0] ?? null;
  const videoTrack = stream.getVideoTracks()[0] ?? null;

  async function toggle(kind: Kind) {
    const on = tracksOf(stream, kind).length > 0;
    const key = kind === "audio" ? "callMicrophone" : "callCamera";
    if (on) {
      releaseTracks(stream, kind);
      prefs.update({ [key]: false });
      setErrors((e) => ({ ...e, [kind]: null }));
      refresh();
      return;
    }
    prefs.update({ [key]: true });
    await capture(kind, kind === "audio" ? prefs.microphoneId : prefs.cameraId);
  }

  function selectDevice(kind: Kind, deviceId: string) {
    prefs.update(kind === "audio" ? { microphoneId: deviceId } : { cameraId: deviceId });
    if (tracksOf(stream, kind).length > 0) void capture(kind, deviceId);
  }

  function join() {
    handedOff.current = true;
    setCall({ lobbyOpen: false });
    void joinCallWithFeedback(client, stream);
  }

  const active = memberIds.length > 0;
  const microphones = devices.filter((d) => d.kind === "audioinput" && d.deviceId && d.label);
  const cameras = devices.filter((d) => d.kind === "videoinput" && d.deviceId && d.label);
  const problems = (["audio", "video"] as const).filter((kind) => errors[kind]);

  return (
    <>
      <DialogHeader>
        <DialogTitle>{active ? "Join the call" : "Start a call"}</DialogTitle>
        <DialogDescription>
          {active
            ? `${joinNames(memberNames)} ${memberNames.length === 1 ? "is" : "are"} already talking. `
            : "Talk and see each other while you watch. "}
          Check how you look and sound first.
        </DialogDescription>
      </DialogHeader>

      <div className="relative flex aspect-video items-center justify-center overflow-hidden rounded-2xl bg-stage">
        {videoTrack ? (
          <PreviewVideo track={videoTrack} />
        ) : (
          <div className="flex flex-col items-center gap-3 text-white/70">
            <Avatar name={me?.displayName ?? "You"} className="size-20 text-2xl" />
            <span className="text-sm">
              {busy === "video" ? "Turning on your camera…" : "Your camera is off"}
            </span>
          </div>
        )}
        {audioTrack && <MicLevel track={audioTrack} />}
        <div className="absolute inset-x-0 bottom-3 flex justify-center gap-2">
          <LobbyToggle
            kind="audio"
            on={!!audioTrack}
            busy={busy === "audio"}
            onClick={() => void toggle("audio")}
          />
          <LobbyToggle
            kind="video"
            on={!!videoTrack}
            busy={busy === "video" || prefs.callMode === "audio"}
            onClick={() => void toggle("video")}
          />
        </div>
      </div>

      <div className="flex items-center justify-between gap-3">
        <Label htmlFor="lobby-call-quality">Call quality</Label>
        <Select
          value={prefs.callMode}
          disabled={!!busy}
          onValueChange={(value) => {
            if (value === "audio") releaseTracks(stream, "video");
            void setCallMode(value as CallMode);
            refresh();
          }}
        >
          <SelectTrigger id="lobby-call-quality" className="w-44">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="auto">Automatic</SelectItem>
            <SelectItem value="saver">Data saver</SelectItem>
            <SelectItem value="audio">Audio only</SelectItem>
          </SelectContent>
        </Select>
      </div>

      {problems.length > 0 && (
        <div
          className="flex flex-col gap-1 rounded-xl bg-destructive/10 p-3 text-sm text-destructive"
          role="alert"
          data-testid="call-lobby-error"
        >
          {problems.map((kind) => (
            <p key={kind}>
              <span className="font-medium">{kind === "audio" ? "Microphone: " : "Camera: "}</span>
              {deviceErrorMessage(errors[kind])}
            </p>
          ))}
        </div>
      )}

      {(microphones.length > 0 || cameras.length > 0) && (
        <div className="grid gap-3 sm:grid-cols-2">
          {microphones.length > 0 && (
            <DevicePicker
              id="lobby-microphone"
              label="Microphone"
              devices={microphones}
              value={audioTrack?.getSettings().deviceId ?? prefs.microphoneId}
              onChange={(id) => selectDevice("audio", id)}
            />
          )}
          {cameras.length > 0 && (
            <DevicePicker
              id="lobby-camera"
              label="Camera"
              devices={cameras}
              value={videoTrack?.getSettings().deviceId ?? prefs.cameraId}
              onChange={(id) => selectDevice("video", id)}
            />
          )}
        </div>
      )}

      <p className="text-xs text-muted-foreground">
        {prefs.callMode === "audio"
          ? "You won’t send or receive camera video. Shared screens still play."
          : prefs.callMode === "saver"
            ? "Limits camera quality in both directions to save data."
            : "Camera quality adjusts to your connection. You can switch either device off at any time."}{" "}
        Nothing is recorded.
      </p>

      <DialogFooter>
        <Button variant="outline" onClick={() => setCall({ lobbyOpen: false })}>
          Not now
        </Button>
        <Button onClick={join} disabled={busy !== null} data-testid="call-lobby-join">
          {busy ? <LoaderCircleIcon className="animate-spin" /> : <PhoneIcon />}
          {active ? "Join call" : "Start call"}
        </Button>
      </DialogFooter>
    </>
  );
}

function joinNames(names: string[]): string {
  if (names.length === 0) return "Others";
  if (names.length === 1) return names[0]!;
  if (names.length === 2) return `${names[0]} and ${names[1]}`;
  return `${names[0]}, ${names[1]} and ${names.length - 2} more`;
}

function LobbyToggle({
  kind,
  on,
  busy,
  onClick,
}: {
  kind: Kind;
  on: boolean;
  busy: boolean;
  onClick: () => void;
}) {
  const noun = kind === "audio" ? "microphone" : "camera";
  const Icon = kind === "audio" ? (on ? MicIcon : MicOffIcon) : on ? VideoIcon : VideoOffIcon;
  return (
    <Button
      variant={on ? "overlay" : "destructive"}
      size="icon"
      className="size-11 rounded-full"
      aria-label={on ? `Turn ${noun} off` : `Turn ${noun} on`}
      aria-pressed={on}
      disabled={busy}
      onClick={onClick}
      data-testid={kind === "audio" ? "call-lobby-mic" : "call-lobby-camera"}
      data-on={on}
    >
      {busy ? <LoaderCircleIcon className="animate-spin" /> : <Icon />}
    </Button>
  );
}

function PreviewVideo({ track }: { track: MediaStreamTrack }) {
  const ref = useRef<HTMLVideoElement>(null);
  useEffect(() => {
    if (ref.current) ref.current.srcObject = new MediaStream([track]);
  }, [track]);
  return (
    <video
      ref={ref}
      autoPlay
      muted
      playsInline
      className="absolute inset-0 size-full -scale-x-100 object-cover"
      data-testid="call-lobby-video"
    />
  );
}

/** A small bar that moves with your voice, so you know the microphone works. */
function MicLevel({ track }: { track: MediaStreamTrack }) {
  const bar = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    let meter: AudioLevelMeter | null = null;
    try {
      meter = new AudioLevelMeter(track);
    } catch {
      return;
    }
    let frame = 0;
    const tick = () => {
      // Speech sits around 0.02–0.2 RMS: scale it so talking fills most of the bar.
      const level = Math.min(1, (meter?.level() ?? 0) * 6);
      if (bar.current) bar.current.style.transform = `scaleX(${Math.max(0.04, level)})`;
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => {
      cancelAnimationFrame(frame);
      meter?.close();
    };
  }, [track]);
  return (
    <span
      className="absolute top-3 left-3 flex items-center gap-2 rounded-full bg-black/60 px-2.5 py-1.5 text-white"
      data-testid="call-lobby-meter"
    >
      <MicIcon className="size-3.5" aria-hidden="true" />
      <span className="h-1.5 w-16 overflow-hidden rounded-full bg-white/20">
        <span
          ref={bar}
          className="block h-full origin-left scale-x-[0.04] rounded-full bg-success transition-transform duration-75"
        />
      </span>
      <span className="sr-only">Microphone level</span>
    </span>
  );
}

function DevicePicker({
  id,
  label,
  devices,
  value,
  onChange,
}: {
  id: string;
  label: string;
  devices: MediaDeviceInfo[];
  value: string | null | undefined;
  onChange: (deviceId: string) => void;
}) {
  const selected = devices.some((d) => d.deviceId === value) ? value! : devices[0]!.deviceId;
  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      <Label htmlFor={id}>{label}</Label>
      <Select value={selected} onValueChange={onChange}>
        <SelectTrigger id={id} className={cn("w-full min-w-0 [&>span]:truncate")}>
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {devices.map((device) => (
            <SelectItem key={device.deviceId} value={device.deviceId}>
              {device.label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </div>
  );
}
