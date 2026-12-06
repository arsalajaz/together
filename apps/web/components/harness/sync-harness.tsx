"use client";

import type { SyncStatus } from "@together/shared/sync-controller";
import { Html5VideoAdapter, SyncController } from "@together/shared/playback";
import {
  TogetherClient,
  bindSyncController,
  canControlPlayback,
  createSocketSyncTransport,
} from "@together/socket-client";
import { Button } from "@together/ui/components/button";
import { Input } from "@together/ui/components/input";
import { Label } from "@together/ui/components/label";
import { useEffect, useRef, useState } from "react";
import { useRuntimeConfig } from "@/components/providers";
import { errorMessage } from "@/lib/errors";
import { formatDrift, formatTimecode } from "@/lib/format";
import { createSilentWav } from "@/lib/wav";

const MEDIA_ID = "html5:harness-silence";

declare global {
  interface Window {
    __harness?: {
      client: TogetherClient;
      controller: SyncController;
      video: HTMLVideoElement;
      roomId: string;
    };
  }
}

type Phase = "setup" | "joining" | "joined" | "error";

export function SyncHarness() {
  const config = useRuntimeConfig();
  const videoRef = useRef<HTMLVideoElement>(null);
  const clientRef = useRef<TogetherClient | null>(null);
  const [mediaReady, setMediaReady] = useState(false);
  const [phase, setPhase] = useState<Phase>("setup");
  const [error, setError] = useState<string | null>(null);
  const [name, setName] = useState("Tester");
  const [roomInput, setRoomInput] = useState("");
  const [roomId, setRoomId] = useState<string | null>(null);
  const [status, setStatus] = useState<SyncStatus | null>(null);
  const [position, setPosition] = useState(0);
  const [playing, setPlaying] = useState(false);

  // Attach a generated 20-minute silent track to the media element.
  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    const url = URL.createObjectURL(createSilentWav(20 * 60));
    const onReady = () => setMediaReady(true);
    video.addEventListener("loadedmetadata", onReady, { once: true });
    video.src = url;
    return () => {
      video.removeEventListener("loadedmetadata", onReady);
      URL.revokeObjectURL(url);
    };
  }, []);

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    const update = () => {
      setPosition(video.currentTime);
      setPlaying(!video.paused);
    };
    const events = ["timeupdate", "play", "pause", "seeked"] as const;
    events.forEach((e) => video.addEventListener(e, update));
    return () => events.forEach((e) => video.removeEventListener(e, update));
  }, []);

  useEffect(() => () => clientRef.current?.disconnect(), []);

  async function enter(create: boolean) {
    const video = videoRef.current;
    if (!video) return;
    setPhase("joining");
    setError(null);
    const client =
      clientRef.current ?? new TogetherClient({ url: config.socketUrl, client: "web" });
    clientRef.current = client;
    try {
      client.connect();
      const grant = create
        ? await client.createRoom(name)
        : await client.joinRoom(roomInput.trim(), name);
      if (create) await client.request("room:mode:change", { mode: "netflix" });

      const adapter = new Html5VideoAdapter({
        video,
        getMediaId: () => MEDIA_ID,
        getTitle: () => "Harness silence",
      });
      await adapter.initialize();
      const controller = new SyncController({
        adapter,
        transport: createSocketSyncTransport(client),
        canControl: () => canControlPlayback(client),
        onStatus: setStatus,
      });
      bindSyncController(client, controller);
      controller.start();
      window.__harness = { client, controller, video, roomId: grant.roomId };
      setRoomId(grant.roomId);
      setPhase("joined");
    } catch (e) {
      setError(errorMessage(e));
      setPhase("error");
    }
  }

  const video = () => videoRef.current;

  return (
    <main
      className="mx-auto flex max-w-xl flex-col gap-5 p-6"
      data-testid="harness"
      data-phase={phase}
      data-media-ready={mediaReady}
      data-room-id={roomId ?? ""}
    >
      <div>
        <h1 className="text-xl font-semibold">Sync harness</h1>
        <p className="text-sm text-muted-foreground">
          Runs the real synchronization controller against a local media element. Open it in two
          browsers: create a room in one and join it in the other.
        </p>
      </div>

      {phase !== "joined" && (
        <div className="flex flex-col gap-3 rounded-lg border p-4">
          <Label htmlFor="harness-name">Display name</Label>
          <Input
            id="harness-name"
            value={name}
            onChange={(e) => setName(e.target.value)}
            data-testid="harness-name"
          />
          <Button
            onClick={() => void enter(true)}
            disabled={phase === "joining" || !mediaReady}
            data-testid="harness-create"
          >
            Create room
          </Button>
          <Label htmlFor="harness-room">Room id</Label>
          <div className="flex gap-2">
            <Input
              id="harness-room"
              value={roomInput}
              onChange={(e) => setRoomInput(e.target.value)}
              data-testid="harness-room-input"
            />
            <Button
              variant="secondary"
              onClick={() => void enter(false)}
              disabled={phase === "joining" || !mediaReady || !roomInput.trim()}
              data-testid="harness-join"
            >
              Join
            </Button>
          </div>
          {error && (
            <p className="text-sm text-destructive" data-testid="harness-error">
              {error}
            </p>
          )}
        </div>
      )}

      {roomId && (
        <p className="text-sm">
          Room <code data-testid="harness-room-id">{roomId}</code>
        </p>
      )}

      <video
        ref={videoRef}
        controls
        preload="auto"
        className="h-12 w-full"
        data-testid="harness-video"
      />

      <div className="flex flex-wrap gap-2">
        <Button
          variant="secondary"
          onClick={() =>
            void video()
              ?.play()
              .catch(() => undefined)
          }
          data-testid="harness-play"
        >
          Play
        </Button>
        <Button variant="secondary" onClick={() => video()?.pause()} data-testid="harness-pause">
          Pause
        </Button>
        <Button
          variant="secondary"
          onClick={() => {
            const v = video();
            if (v) v.currentTime = Math.min(v.duration || Infinity, v.currentTime + 60);
          }}
          data-testid="harness-forward"
        >
          +60 s
        </Button>
        <Button
          variant="secondary"
          onClick={() => {
            const v = video();
            if (v) v.currentTime = Math.max(0, v.currentTime - 10);
          }}
          data-testid="harness-back"
        >
          −10 s
        </Button>
      </div>

      <dl className="grid grid-cols-2 gap-1 font-mono text-sm">
        <dt className="text-muted-foreground">Local position</dt>
        <dd data-testid="harness-position" data-seconds={position.toFixed(2)}>
          {formatTimecode(position)}
        </dd>
        <dt className="text-muted-foreground">Local state</dt>
        <dd data-testid="harness-playing">{playing ? "playing" : "paused"}</dd>
        <dt className="text-muted-foreground">Sync phase</dt>
        <dd data-testid="harness-sync-phase">{status?.phase ?? "—"}</dd>
        <dt className="text-muted-foreground">Drift</dt>
        <dd data-testid="harness-drift">{formatDrift(status?.driftMs ?? null)}</dd>
        <dt className="text-muted-foreground">Revision</dt>
        <dd data-testid="harness-revision">{status?.revision ?? 0}</dd>
        <dt className="text-muted-foreground">Autoplay blocked</dt>
        <dd data-testid="harness-autoplay">{status?.autoplayBlocked ? "yes" : "no"}</dd>
      </dl>
      {status?.autoplayBlocked && (
        <Button
          onClick={() => window.__harness?.controller.forceResync()}
          data-testid="harness-unblock"
        >
          Allow playback
        </Button>
      )}
    </main>
  );
}
