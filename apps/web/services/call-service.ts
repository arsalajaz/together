import type { VibeClient } from "@vibe/socket-client";
import {
  CallSession,
  captureCallMedia,
  captureCamera,
  captureMicrophone,
  tileLimit,
  PAUSED,
  type CallMode,
  type CallEndReason,
  type CallPhoto,
  type NoiseReducerAssets,
} from "@vibe/webrtc";
import { nextActiveSpeaker, stageContentOf, type ActiveSpeaker } from "@/lib/call-layout";
import { photoErrorMessage } from "@/lib/call-photos";
import { captureBurstPhoto } from "@/lib/photo/capture";
import { applyLooks } from "@/lib/photo/look";
import { resetCallStore, useCallStore } from "@/stores/call-store";
import { useConnectionStore } from "@/stores/connection-store";
import { usePhotoStore } from "@/stores/photo-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { useScreenStore } from "@/stores/screen-store";
import { coordinateCall } from "./screen-share-service";
import { closeCallPopout } from "./call-popout-service";

/** RNNoise's files, copied into public/ by scripts/copy-rnnoise.mjs. */
const NOISE_REDUCER_ASSETS: NoiseReducerAssets = {
  workletUrl: "/rnnoise/rnnoise-worklet.js",
  wasmUrl: "/rnnoise/rnnoise.wasm",
  simdWasmUrl: "/rnnoise/rnnoise_simd.wasm",
};

/**
 * LiveKit's end-to-end encryption worker, for servers that encrypt calls on LiveKit
 * (`LIVEKIT_E2EE`). Created per LiveKit connection; the bundler emits it as its own file.
 */
function createE2eeWorker(): Worker {
  return new Worker(new URL("livekit-client/e2ee-worker", import.meta.url), { type: "module" });
}

let session: CallSession | null = null;
const endListeners = new Set<(reason: CallEndReason) => void>();
const serverErrorListeners = new Set<(error: unknown) => void>();

/** Notified when this tab leaves the call for any reason (left, removed, error). */
export function onCallEnded(listener: (reason: CallEndReason) => void): () => void {
  endListeners.add(listener);
  return () => endListeners.delete(listener);
}

/** Notified when a call on LiveKit cannot connect to it (or loses it). It keeps retrying. */
export function onCallServerError(listener: (error: unknown) => void): () => void {
  serverErrorListeners.add(listener);
  return () => serverErrorListeners.delete(listener);
}

export interface JoinCallResult {
  /** The microphone was wanted but could not be used (the call was joined without it). */
  microphoneError: unknown;
  /** The camera was wanted but could not be used (the call was joined without it). */
  cameraError: unknown;
}

/**
 * Joins the room's call with the microphone and camera the user last chose. A device that
 * cannot be used does not prevent joining: the result says what went wrong.
 *
 * `preview`: tracks already captured for the call lobby's preview. The call takes them over
 * (so the camera doesn't blink off and on), and nothing more is asked for.
 */
export async function joinCall(client: VibeClient, preview?: MediaStream): Promise<JoinCallResult> {
  const none: JoinCallResult = { microphoneError: null, cameraError: null };
  if (session || useCallStore.getState().joining) {
    preview?.getTracks().forEach((track) => track.stop());
    return none;
  }
  const prefs = usePreferencesStore.getState();
  useCallStore.getState().set({ joining: true });
  const capture = preview
    ? { stream: preview, audioError: null, videoError: null }
    : await captureCallMedia({
        audio: prefs.callMicrophone,
        video: prefs.callMode !== "audio" && prefs.callCamera,
        audioDeviceId: prefs.microphoneId,
        videoDeviceId: prefs.cameraId,
      });

  const call = new CallSession({
    client,
    stream: capture.stream,
    mode: prefs.callMode,
    sharePressure: coordinateCall,
    noiseReduction: prefs.callNoiseReduction,
    noiseReducerAssets: NOISE_REDUCER_ASSETS,
    allowPhotos: prefs.callAllowPhotos,
    capturePhoto: captureBurstPhoto,
    createE2eeWorker,
    logger: console,
  });
  session = call;
  call.events.on("network", (network) => useCallStore.getState().set({ network }));
  call.events.on("peers", (peers) => {
    useCallStore.getState().set({ peers });
    scheduleLayout();
  });
  call.events.on("transport", (transport) => useCallStore.getState().set({ transport }));
  call.events.on("sfuError", (error) =>
    serverErrorListeners.forEach((listener) => listener(error)),
  );
  call.events.on("photoTaken", (participantId) =>
    usePhotoStore.getState().notice(participantId, nameOf(participantId)),
  );
  let speaker: ActiveSpeaker = { id: null, since: 0 };
  call.events.on("speaking", (speaking) => {
    const me = useConnectionStore.getState().participantId;
    speaker = nextActiveSpeaker(speaker, speaking, me, Date.now());
    useCallStore.getState().set({ speaking, activeSpeaker: speaker.id });
  });
  call.events.on("media", (media) =>
    useCallStore.getState().set({
      microphoneOn: media.audio,
      hasMicrophone: media.hasMicrophone,
      noiseReduction: media.noiseReduction,
      cameraOn: media.video,
      localStream: media.stream,
    }),
  );
  call.events.on("ended", (reason) => {
    if (session === call) session = null;
    closeCallPopout();
    resetCallStore();
    endListeners.forEach((listener) => listener(reason));
  });

  try {
    await call.start();
  } catch (error) {
    if (session === call) session = null;
    resetCallStore();
    throw error;
  }
  useCallStore.getState().set({ joined: true, joining: false });
  return { microphoneError: capture.audioError, cameraError: capture.videoError };
}

export async function leaveCall(): Promise<void> {
  await session?.stop("left");
}

function nameOf(participantId: string): string {
  return (
    useParticipantStore.getState().participants.find((p) => p.id === participantId)?.displayName ??
    "Someone"
  );
}

/**
 * Takes a photo of another member with their own camera, at the resolution it captures, sent
 * straight back to this tab (@vibe/webrtc snap.ts). It waits in the photo tray until saved or
 * discarded; if there is no photo, the tray says why.
 */
export async function takeCallPhoto(participantId: string): Promise<void> {
  const call = session;
  if (!call) return;
  const name = nameOf(participantId);
  const id = usePhotoStore.getState().start(participantId, name);
  let photo: CallPhoto;
  try {
    photo = await call.takePhoto(participantId);
  } catch (error) {
    usePhotoStore.getState().failed(id, photoErrorMessage(error, name));
    return;
  }
  // The looks take a moment on this computer's GPU; without one, there is only the original.
  usePhotoStore.getState().ready(id, photo, await applyLooks(photo.blob));
}

/** Whether others may take photos of you, now and in the next calls. */
export function setAllowPhotos(allowed: boolean): void {
  usePreferencesStore.getState().update({ callAllowPhotos: allowed });
  session?.setPhotosAllowed(allowed);
}

/** Mute or unmute; asks for the microphone first if the call was joined without one. */
export async function toggleMicrophone(): Promise<void> {
  const call = session;
  if (!call) return;
  const { media } = call;
  if (media.hasMicrophone) {
    call.setMicrophoneEnabled(!media.audio);
    usePreferencesStore.getState().update({ callMicrophone: !media.audio });
    return;
  }
  const track = await captureMicrophone(usePreferencesStore.getState().microphoneId);
  await call.setMicrophone(track);
  usePreferencesStore.getState().update({ callMicrophone: true });
}

export async function setCallMode(mode: CallMode) {
  // Switching back to Automatic must never reopen a released camera.
  usePreferencesStore
    .getState()
    .update({ callMode: mode, ...(mode === "audio" && { callCamera: false }) });
  await session?.setMode(mode);
}

const tiles = new Map<HTMLElement, { id: string; level: number }>();
let scheduled: ReturnType<typeof setTimeout> | null = null;
function scheduleLayout() {
  if (scheduled) return;
  scheduled = setTimeout(() => {
    scheduled = null;
    const limits = new Map<string, number>();
    for (const { id, level } of tiles.values())
      limits.set(id, Math.min(level, limits.get(id) ?? PAUSED));
    if (useCallStore.getState().joined) session?.setLayout(limits);
  }, 180);
}

/** Observe the tile container even when video is paused, so revealing it resumes delivery.
 * The stage and document picture-in-picture window can show the same person. */
export function observeCallTile(element: HTMLElement, id: string, main: boolean) {
  const doc = element.ownerDocument;
  let visible = true;
  const refresh = () => {
    const level =
      !visible || doc.hidden
        ? PAUSED
        : tileLimit(
            element.clientWidth,
            element.clientHeight,
            main,
            doc.defaultView?.devicePixelRatio ?? 1,
          );
    if (tiles.get(element)?.level === level) return;
    tiles.set(element, { id, level });
    scheduleLayout();
  };
  const resize = new ResizeObserver(refresh);
  const intersection = new IntersectionObserver(([entry]) => {
    visible = !!entry?.isIntersecting;
    refresh();
  });
  doc.addEventListener("visibilitychange", refresh);
  resize.observe(element);
  intersection.observe(element);
  refresh();
  return () => {
    doc.removeEventListener("visibilitychange", refresh);
    resize.disconnect();
    intersection.disconnect();
    tiles.delete(element);
    scheduleLayout();
  };
}

/** Turn the camera on (asking for it) or off (releasing it, so its light goes off). */
export async function toggleCamera(): Promise<void> {
  const call = session;
  if (!call) return;
  if (usePreferencesStore.getState().callMode === "audio") return;
  if (call.media.video) {
    await call.setCamera(null);
    usePreferencesStore.getState().update({ callCamera: false });
    return;
  }
  const track = await captureCamera(usePreferencesStore.getState().cameraId);
  await call.setCamera(track);
  if (call.media.video) usePreferencesStore.getState().update({ callCamera: true });
}

/**
 * Turns background noise reduction on or off, now and for the next calls. Throws if it could
 * not start (the call keeps the plain microphone).
 */
export async function setNoiseReduction(enabled: boolean): Promise<void> {
  const prefs = usePreferencesStore.getState();
  prefs.update({ callNoiseReduction: enabled });
  const call = session;
  if (!call) return;
  await call.setNoiseReduction(enabled);
  if (enabled && !call.media.noiseReduction) {
    prefs.update({ callNoiseReduction: false });
    throw new Error("Background noise reduction couldn't start in this browser.");
  }
}

function currentDeviceId(kind: "audio" | "video"): string | null {
  const stream = useCallStore.getState().localStream;
  const track = kind === "audio" ? stream?.getAudioTracks()[0] : stream?.getVideoTracks()[0];
  return track?.getSettings().deviceId ?? null;
}

/** Remembers the microphone and switches to it now if one is in use. */
export async function selectMicrophone(deviceId: string): Promise<void> {
  usePreferencesStore.getState().update({ microphoneId: deviceId });
  const call = session;
  if (!call?.media.hasMicrophone || currentDeviceId("audio") === deviceId) return;
  const enabled = call.media.audio;
  const track = await captureMicrophone(deviceId);
  track.enabled = enabled;
  await call.setMicrophone(track);
}

/** Remembers the camera and switches to it now if the camera is on. */
export async function selectCamera(deviceId: string): Promise<void> {
  usePreferencesStore.getState().update({ cameraId: deviceId });
  const call = session;
  if (!call?.media.video || currentDeviceId("video") === deviceId) return;
  await call.setCamera(await captureCamera(deviceId));
}

export interface CallDevices {
  microphones: MediaDeviceInfo[];
  cameras: MediaDeviceInfo[];
  microphoneId: string | null;
  cameraId: string | null;
}

/** Microphones and cameras (labels are only available once a permission was granted). */
export async function listCallDevices(): Promise<CallDevices> {
  const devices = await navigator.mediaDevices.enumerateDevices();
  const prefs = usePreferencesStore.getState();
  return {
    microphones: devices.filter((d) => d.kind === "audioinput" && d.deviceId),
    cameras: devices.filter((d) => d.kind === "videoinput" && d.deviceId),
    microphoneId: currentDeviceId("audio") ?? prefs.microphoneId,
    cameraId: currentDeviceId("video") ?? prefs.cameraId,
  };
}

export function isInCallHere(): boolean {
  return session !== null;
}

/**
 * Leaves a call seat this participant left behind (e.g. after reloading during a call: the new
 * page is not in the call), and leaves the call when the page goes away.
 */
export function watchCall(client: VibeClient): () => void {
  const evaluate = () => {
    const call = useRoomStore.getState().room?.call;
    const me = useConnectionStore.getState().participantId;
    const seated = !!me && !!call?.members.some((m) => m.participantId === me);
    if (seated && !session && !useCallStore.getState().joining && client.socket.connected) {
      void client.request("call:leave", {}).catch(() => undefined);
    }
  };
  // Otherwise the others would see a frozen tile until the server's grace period ends.
  const onPageHide = () => {
    if (session && client.socket.connected)
      void client.request("call:leave", {}).catch(() => undefined);
  };

  // New content (a share starting, a switch to the watch party) takes the stage, as in other
  // call apps: a person pinned before gives way.
  let contentKey = stageContentKey();
  const onContent = () => {
    const key = stageContentKey();
    if (key === contentKey) return;
    contentKey = key;
    if (key && useCallStore.getState().pinned) useCallStore.getState().set({ pinned: null });
  };

  const offRoom = useRoomStore.subscribe(() => {
    evaluate();
    onContent();
  });
  const offScreen = useScreenStore.subscribe(onContent);
  const offConnection = useConnectionStore.subscribe((state, prev) => {
    if (state.participantId !== prev.participantId) evaluate();
  });
  window.addEventListener("pagehide", onPageHide);
  evaluate();
  return () => {
    offRoom();
    offScreen();
    offConnection();
    window.removeEventListener("pagehide", onPageHide);
    void teardownCall();
  };
}

function stageContentKey(): string | null {
  const room = useRoomStore.getState().room;
  const { presenting, starting } = useScreenStore.getState();
  const content = stageContentOf({
    mode: room?.mode ?? "screen",
    screen: room?.screen ?? null,
    me: useConnectionStore.getState().participantId,
    presentingHere: presenting || starting,
  });
  return content && `${content}:${room?.screen.sessionId ?? ""}`;
}

/** Leave the call when leaving the room, and forget its photos. */
export async function teardownCall(): Promise<void> {
  const call = session;
  session = null;
  usePhotoStore.getState().clear();
  await call?.stop("left");
  closeCallPopout();
  resetCallStore();
}
