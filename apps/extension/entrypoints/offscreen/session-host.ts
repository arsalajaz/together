import {
  DEFAULT_QUALITY_SETTINGS,
  getQualityPreset,
  type QualitySettings,
  type RoomState,
} from "@vibe/shared";
import { VibeClient, sendPlaybackCommand, type ConnectionStatus } from "@vibe/socket-client";
import { PresenterSession } from "@vibe/webrtc";
import { SOCKET_URL } from "@/lib/config";
import { EMPTY_OFFSCREEN_STATE, type OffscreenRequest, type OffscreenState } from "@/lib/messages";
import { errorText, notify } from "@/lib/runtime";

const CONNECTION: Record<ConnectionStatus, OffscreenState["connection"]> = {
  idle: "disconnected",
  connecting: "connecting",
  connected: "connected",
  reconnecting: "connecting",
  disconnected: "disconnected",
};

/** Chrome's tab-capture constraints (not part of the standard typings). */
interface TabCaptureConstraint {
  mandatory: Record<string, string | number>;
}

export class SessionHost {
  private readonly client = new VibeClient({
    url: SOCKET_URL,
    client: "extension",
    transports: ["websocket"],
  });
  private state: OffscreenState = { ...EMPTY_OFFSCREEN_STATE };
  private presenter: PresenterSession | null = null;
  private audioContext: AudioContext | null = null;
  private publishTimer: ReturnType<typeof setTimeout> | null = null;
  /** The session is the one of somebody in the Vibe app (see `session:pair`). */
  private paired = false;

  constructor() {
    const client = this.client;
    client.on("status", (status) => this.update({ connection: CONNECTION[status] }));
    client.on("room", (room) => this.onRoom(room));
    client.on("session", (session) => {
      if (!session) return;
      this.update({
        roomId: session.roomId,
        participantId: session.participantId,
        paired: this.paired,
        error: null,
      });
      // Persisted by the background (session storage) so the session survives worker restarts.
      notify("background", {
        type: "offscreen:session",
        roomId: session.roomId,
        sessionToken: session.sessionToken,
        paired: this.paired,
      });
    });
    client.on("session-lost", (error) => {
      const roomId = this.state.roomId;
      this.paired = false;
      void this.stopSharing();
      this.update({
        ...EMPTY_OFFSCREEN_STATE,
        connection: CONNECTION[client.status],
        error: error.message,
      });
      notify("background", { type: "offscreen:session-lost", roomId });
    });
    client.onServer("netflix:state", ({ state, origin }) =>
      notify("background", { type: "offscreen:playback", state, origin, force: false }),
    );
    client.onServer("netflix:sync:response", ({ state }) =>
      notify("background", { type: "offscreen:playback", state, origin: null, force: true }),
    );
    // Clock offset estimates improve over time; share them with the Netflix tab.
    setInterval(() => {
      if (Math.abs(client.clock.offsetMs - this.state.clockOffsetMs) > 5)
        this.update({ clockOffsetMs: client.clock.offsetMs });
    }, 5_000);
  }

  async handle(message: OffscreenRequest): Promise<unknown> {
    const client = this.client;
    switch (message.type) {
      case "state:get":
        return this.state;
      case "session:resume": {
        if (
          client.session?.roomId === message.roomId &&
          client.session.sessionToken === message.sessionToken &&
          client.room
        )
          return this.state;
        if (client.session && client.session.roomId !== message.roomId)
          await this.disconnectSession();
        // `connection` comes only from the client's status events. Forcing "connecting" here stuck
        // whenever the socket was already connected (after a leave, or a session lost to a server
        // restart): the resume then succeeds without a status change, so nothing reset it, and the
        // Netflix tab stayed inactive because its context requires "connected".
        this.update({ error: null });
        this.paired = message.paired;
        try {
          await client.resumeRoom(message.roomId, message.sessionToken, false);
        } catch (error) {
          this.update({ error: errorText(error) });
          throw error;
        }
        return this.state;
      }
      case "session:pair": {
        if (client.session) await this.leave();
        this.paired = true;
        try {
          const grant = await client.pair(message.code);
          return { roomId: grant.roomId };
        } catch (error) {
          this.paired = false;
          throw error;
        }
      }
      case "session:create": {
        if (client.session) await this.leave();
        const grant = await client.createRoom(message.displayName);
        if (message.mode !== grant.state.mode)
          await client.request("room:mode:change", { mode: message.mode });
        return { roomId: grant.roomId };
      }
      case "session:join": {
        if (client.session) await this.leave();
        const grant = await client.joinRoom(message.roomId, message.displayName);
        return { roomId: grant.roomId };
      }
      case "session:leave":
        await this.leave();
        return null;
      case "session:disconnect":
        await this.disconnectSession();
        return null;
      case "share:budget":
        return this.presenter?.sessionId === message.sessionId
          ? this.presenter.coordinateCall(message.pressure)
          : null;
      case "share:start":
        await this.startSharing(message.streamId, message.audio, message.quality);
        return null;
      case "share:stop":
        await this.stopSharing();
        return null;
      case "netflix:command":
        return sendPlaybackCommand(client, message.command);
      case "netflix:ready":
        if (this.inNetflixRoom())
          await client.request("netflix:ready", message.status).catch(() => undefined);
        return null;
      case "netflix:buffering":
        if (this.inNetflixRoom()) {
          await client
            .request(message.buffering ? "netflix:buffering:start" : "netflix:buffering:end", {
              mediaId: message.mediaId,
            })
            .catch(() => undefined);
        }
        return null;
      case "room:resync":
        await client.request("netflix:sync:request", { scope: "all" });
        return null;
    }
  }

  private inNetflixRoom(): boolean {
    return this.client.socket.connected && this.client.room?.mode === "netflix";
  }

  private onRoom(room: RoomState | null): void {
    this.update({ room, roomId: room?.id ?? this.client.session?.roomId ?? null });
    // A switch away from screen mode ends the server-side session; release the capture too.
    if (this.presenter && room && (room.mode !== "screen" || room.screen.status !== "live")) {
      void this.stopSharing(false);
    }
  }

  /** Leaves the room. A paired extension only goes itself: its person stays, in the Vibe app. */
  private async leave(): Promise<void> {
    await this.stopSharing();
    const left = this.paired ? this.client.unpair() : this.client.leaveRoom();
    await left.catch(() => undefined);
    this.paired = false;
    this.update({ ...EMPTY_OFFSCREEN_STATE, connection: CONNECTION[this.client.status] });
  }

  /** Forget the session without leaving (another client of this participant took over). */
  private async disconnectSession(): Promise<void> {
    await this.stopSharing();
    this.client.clearSession();
    this.paired = false;
    this.update({ ...EMPTY_OFFSCREEN_STATE, connection: CONNECTION[this.client.status] });
  }

  private async startSharing(
    streamId: string,
    audio: boolean,
    quality: QualitySettings = DEFAULT_QUALITY_SETTINGS,
  ): Promise<void> {
    if (this.presenter) await this.stopSharing();
    if (!this.client.session || this.client.room?.mode !== "screen")
      throw new Error("Switch the room to screen sharing first.");
    this.update({ sharing: { ...this.state.sharing, starting: true } });

    const preset = getQualityPreset(quality.presetId);
    const video: TabCaptureConstraint = {
      mandatory: {
        chromeMediaSource: "tab",
        chromeMediaSourceId: streamId,
        maxWidth: preset.width,
        maxHeight: preset.height,
        maxFrameRate: preset.frameRate,
      },
    };
    const audioConstraint: TabCaptureConstraint = {
      mandatory: { chromeMediaSource: "tab", chromeMediaSourceId: streamId },
    };
    let stream: MediaStream;
    try {
      stream = await navigator.mediaDevices.getUserMedia({
        video,
        audio: audio ? audioConstraint : false,
      } as unknown as MediaStreamConstraints);
    } catch (error) {
      this.update({ sharing: { ...EMPTY_OFFSCREEN_STATE.sharing } });
      throw new Error(`Could not capture the tab: ${errorText(error)}`, { cause: error });
    }

    // Chrome mutes a captured tab for the user; play its audio locally again.
    if (stream.getAudioTracks().length > 0) {
      this.audioContext = new AudioContext();
      this.audioContext
        .createMediaStreamSource(new MediaStream(stream.getAudioTracks()))
        .connect(this.audioContext.destination);
    }

    const presenter = new PresenterSession({
      client: this.client,
      stream,
      source: "tab",
      quality,
      audio,
    });
    this.presenter = presenter;
    presenter.events.on("peers", (peers) =>
      this.update({ sharing: { ...this.state.sharing, viewers: peers.length } }),
    );
    presenter.events.on("ended", () => {
      if (this.presenter === presenter) this.presenter = null;
      void this.audioContext?.close();
      this.audioContext = null;
      this.update({ sharing: { ...EMPTY_OFFSCREEN_STATE.sharing } });
    });
    try {
      await presenter.start();
    } catch (error) {
      await presenter.stop("error", false);
      throw error;
    }
    this.update({
      sharing: { active: true, starting: false, viewers: 0, hasAudio: presenter.hasAudio },
    });
  }

  private async stopSharing(notifyServer = true): Promise<void> {
    const presenter = this.presenter;
    this.presenter = null;
    if (presenter) await presenter.stop("stopped", notifyServer);
  }

  private update(patch: Partial<OffscreenState>): void {
    this.state = { ...this.state, ...patch };
    // Coalesce bursts (room snapshot + status + session) into one message.
    if (this.publishTimer) return;
    this.publishTimer = setTimeout(() => {
      this.publishTimer = null;
      notify("background", { type: "offscreen:state", state: this.state });
    }, 30);
  }
}
