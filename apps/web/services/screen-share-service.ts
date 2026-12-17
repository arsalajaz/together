import { getQualityPreset, type QualitySettings } from "@vibe/shared";
import type { VibeClient } from "@vibe/socket-client";
import {
  PresenterSession,
  ViewerSession,
  captureDisplay,
  stopStream,
  type DisplayCaptureOptions,
  type PresenterEndReason,
  type SharePressure,
} from "@vibe/webrtc";
import { sharePressureSchema } from "@vibe/shared/extension-protocol";
import { extensionBridge } from "./extension-bridge";
import { useConnectionStore } from "@/stores/connection-store";
import { useDiagnosticsStore } from "@/stores/diagnostics-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useRoomStore } from "@/stores/room-store";
import { usePeerStore, useScreenStore } from "@/stores/screen-store";

type CaptureChoice = Pick<DisplayCaptureOptions, "surface" | "preferCurrentTab">;

let presenter: PresenterSession | null = null;
let viewer: ViewerSession | null = null;
const endListeners = new Set<(reason: PresenterEndReason) => void>();

/** Notified when this tab's sharing ends (e.g. via the browser's own "Stop sharing" button). */
export function onSharingEnded(listener: (reason: PresenterEndReason) => void): () => void {
  endListeners.add(listener);
  return () => endListeners.delete(listener);
}

function resetPresenterState(): void {
  useScreenStore.getState().set({
    presenting: false,
    starting: false,
    localStream: null,
    localSource: null,
    hasAudio: false,
  });
  usePeerStore.getState().setPeers([]);
}

/** Prompts for a capture source and starts presenting to the room. */
export async function startSharing(client: VibeClient, choice: CaptureChoice = {}): Promise<void> {
  if (presenter || useScreenStore.getState().starting) return;
  const prefs = usePreferencesStore.getState();
  useScreenStore.getState().set({ starting: true });
  let capture;
  try {
    capture = await captureDisplay({ quality: prefs.quality, audio: prefs.shareAudio, ...choice });
  } catch (error) {
    useScreenStore.getState().set({ starting: false });
    throw error;
  }

  const session = new PresenterSession({
    client,
    stream: capture.stream,
    source: capture.source,
    quality: prefs.quality,
    audio: prefs.shareAudio,
    logger: console,
  });
  presenter = session;
  session.events.on("peers", (peers) => usePeerStore.getState().setPeers(peers));
  session.events.on("ended", (reason) => {
    if (presenter === session) presenter = null;
    resetPresenterState();
    endListeners.forEach((listener) => listener(reason));
  });

  try {
    await session.start();
  } catch (error) {
    if (presenter === session) presenter = null;
    stopStream(capture.stream);
    resetPresenterState();
    throw error;
  }
  useScreenStore.getState().set({
    presenting: true,
    starting: false,
    localStream: session.mediaStream,
    localSource: capture.source,
    hasAudio: session.hasAudio,
    audioEnabled: prefs.shareAudio,
  });
}

export async function coordinateCall(sessionId: string, pressure: SharePressure) {
  if (presenter?.sessionId === sessionId) return presenter.coordinateCall(pressure);
  if (useRoomStore.getState().room?.screen.presenterClient !== "extension") return null;
  const reply = await extensionBridge.request({ type: "share:budget", sessionId, pressure });
  const parsed = sharePressureSchema.safeParse(reply);
  return parsed.success ? parsed.data : null;
}

export async function stopSharing(): Promise<void> {
  await presenter?.stop("stopped");
}

/** Pick another tab/window/screen while sharing; viewers keep their connection. */
export async function changeSource(choice: CaptureChoice = {}): Promise<void> {
  if (!presenter) return;
  const prefs = usePreferencesStore.getState();
  const capture = await captureDisplay({
    quality: prefs.quality,
    audio: prefs.shareAudio,
    ...choice,
  });
  await presenter.replaceStream(capture.stream, capture.source);
  useScreenStore.getState().set({
    localStream: capture.stream,
    localSource: capture.source,
    hasAudio: presenter.hasAudio,
  });
}

export async function updateQuality(quality: QualitySettings): Promise<void> {
  usePreferencesStore.getState().update({ quality });
  await presenter?.setQuality(quality);
}

export function setShareAudio(enabled: boolean): void {
  usePreferencesStore.getState().update({ shareAudio: enabled });
  presenter?.setAudioEnabled(enabled);
  useScreenStore.getState().set({ audioEnabled: enabled });
}

export function isPresentingHere(): boolean {
  return presenter !== null;
}

/**
 * Keeps a viewer session in sync with the room's screen-sharing state, and cleans up a
 * stale session this participant left behind (e.g. after reloading while sharing).
 */
export function watchScreenSharing(client: VibeClient): () => void {
  const evaluate = () => {
    const room = useRoomStore.getState().room;
    const me = useConnectionStore.getState().participantId;
    const screen = room?.screen;
    const live = screen?.status === "live" && screen.sessionId && screen.presenterId;

    if (live && screen.presenterId !== me) {
      const presenterAddress = {
        participantId: screen.presenterId!,
        client: screen.presenterClient ?? "web",
      };
      const same =
        viewer &&
        viewer.sessionId === screen.sessionId &&
        viewer.presenterAddress.participantId === presenterAddress.participantId &&
        viewer.presenterAddress.client === presenterAddress.client;
      if (!same) {
        closeViewer();
        const session = new ViewerSession({
          client,
          sessionId: screen.sessionId!,
          presenter: presenterAddress,
          targetFps: () => {
            const quality = useRoomStore.getState().room?.screen.quality;
            return quality ? getQualityPreset(quality.presetId).frameRate : undefined;
          },
        });
        viewer = session;
        session.events.on("stream", (stream) =>
          useScreenStore.getState().set({ remoteStream: stream }),
        );
        session.events.on("state", (state) =>
          useScreenStore.getState().set({ viewerState: state }),
        );
        session.events.on("stats", (stats) => useDiagnosticsStore.getState().setInbound(stats));
        useScreenStore.getState().set({ viewerState: "waiting" });
        session.start();
      }
    } else {
      closeViewer();
    }

    // Our own web session is live on the server but this tab is not capturing: end it.
    if (
      live &&
      screen.presenterId === me &&
      screen.presenterClient === "web" &&
      !presenter &&
      !useScreenStore.getState().starting &&
      client.socket.connected
    ) {
      void client.request("screen:stop", { sessionId: screen.sessionId! }).catch(() => undefined);
    }
  };

  const offRoom = useRoomStore.subscribe(evaluate);
  const offConnection = useConnectionStore.subscribe((state, prev) => {
    if (state.participantId !== prev.participantId) evaluate();
  });
  evaluate();
  return () => {
    offRoom();
    offConnection();
    closeViewer();
  };
}

/** Viewer: ask the presenter for a fresh connection (e.g. after a failure). */
export function retryViewer(): void {
  viewer?.requestConnection();
}

function closeViewer(): void {
  if (!viewer) return;
  viewer.close();
  viewer = null;
  useScreenStore.getState().set({ remoteStream: null, viewerState: null });
  useDiagnosticsStore.getState().setInbound(null);
}

/** Stop everything when leaving the room. */
export async function teardownScreenSharing(): Promise<void> {
  closeViewer();
  await presenter?.stop("stopped");
  presenter = null;
  resetPresenterState();
}
