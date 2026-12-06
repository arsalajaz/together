import {
  NO_CONNECTION_ID,
  getQualityPreset,
  peerKey,
  randomBase64Url,
  samePeer,
  type CaptureSource,
  type IceServersResponse,
  type PeerAddress,
  type QualitySettings,
  type RoomState,
  type ScreenState,
  type VideoCodecPreference,
} from "@together/shared";
import type { TogetherClient } from "@together/socket-client";
import { TypedEmitter } from "@together/socket-client";
import { applyCodecPreferences, rankCodecsForHardware } from "./codecs";
import { PeerSession, type SignalMessage } from "./peer-session";
import {
  applyAudioSenderQuality,
  applyTrackQuality,
  applyVideoSenderQuality,
  initialVideoEncoding,
} from "./quality";
import { StatsCollector, type StreamStats } from "./stats";

type Codec = Exclude<VideoCodecPreference, "auto">;

interface IncomingSignal {
  sessionId: string;
  connectionId: string;
  from: PeerAddress;
  message: SignalMessage;
  /** Only for "disconnect": the remote closed its side. */
  disconnect?: boolean;
}

/** Subscribes to every WebRTC signaling event of a client, normalised to SignalMessage. */
function onSignals(client: TogetherClient, handler: (signal: IncomingSignal) => void): () => void {
  const offs = [
    client.onServer("webrtc:offer", (m) =>
      handler({
        sessionId: m.sessionId,
        connectionId: m.connectionId,
        from: m.from,
        message: { type: "description", description: m.description },
      }),
    ),
    client.onServer("webrtc:answer", (m) =>
      handler({
        sessionId: m.sessionId,
        connectionId: m.connectionId,
        from: m.from,
        message: { type: "description", description: m.description },
      }),
    ),
    client.onServer("webrtc:ice-candidate", (m) =>
      handler({
        sessionId: m.sessionId,
        connectionId: m.connectionId,
        from: m.from,
        message: { type: "candidate", candidate: m.candidate ?? null },
      }),
    ),
    client.onServer("webrtc:restart", (m) =>
      handler({
        sessionId: m.sessionId,
        connectionId: m.connectionId,
        from: m.from,
        message: { type: "restart" },
      }),
    ),
    client.onServer("webrtc:disconnect", (m) =>
      handler({
        sessionId: m.sessionId,
        connectionId: m.connectionId,
        from: m.from,
        message: { type: "restart" },
        disconnect: true,
      }),
    ),
  ];
  return () => offs.forEach((off) => off());
}

/** Sends a PeerSession signal through the room's signaling channel. */
function sendSignal(
  client: TogetherClient,
  sessionId: string,
  connectionId: string,
  to: PeerAddress,
  message: SignalMessage,
): void {
  let request: Promise<unknown>;
  switch (message.type) {
    case "description": {
      const sdp = message.description.sdp ?? "";
      request =
        message.description.type === "offer"
          ? client.request("webrtc:offer", {
              sessionId,
              connectionId,
              to,
              description: { type: "offer", sdp },
            })
          : client.request("webrtc:answer", {
              sessionId,
              connectionId,
              to,
              description: { type: "answer", sdp },
            });
      break;
    }
    case "candidate":
      request = client.request("webrtc:ice-candidate", {
        sessionId,
        connectionId,
        to,
        candidate: message.candidate
          ? {
              candidate: message.candidate.candidate ?? "",
              sdpMid: message.candidate.sdpMid ?? null,
              sdpMLineIndex: message.candidate.sdpMLineIndex ?? null,
              usernameFragment: message.candidate.usernameFragment ?? null,
            }
          : null,
      });
      break;
    case "restart":
      request = client.request("webrtc:restart", { sessionId, connectionId, to });
      break;
  }
  request.catch(() => undefined); // Signaling is best effort; recovery logic retries.
}

function toRtcIceServers(response: IceServersResponse): RTCIceServer[] {
  return response.iceServers.map((s) => ({
    urls: s.urls,
    username: s.username,
    credential: s.credential,
  }));
}

/** Fetches ICE servers (with temporary TURN credentials) and remembers when they expire. */
class IceServerCache {
  private servers: RTCIceServer[] = [];
  private expiresAt: number | null = null;
  private loaded = false;

  constructor(private readonly client: TogetherClient) {}

  async get(): Promise<RTCIceServer[]> {
    const stale = this.expiresAt !== null && this.expiresAt - Date.now() < 5 * 60_000;
    if (!this.loaded || stale) {
      try {
        const response = await this.client.request("webrtc:ice-servers", {});
        this.servers = toRtcIceServers(response);
        this.expiresAt = response.expiresAt;
        this.loaded = true;
      } catch {
        // Fall back to the last known servers (host candidates still work on a LAN).
      }
    }
    return this.servers;
  }
}

export interface PeerInfo {
  address: PeerAddress;
  state: RTCPeerConnectionState;
  stats: StreamStats | null;
}

interface PresenterPeer {
  address: PeerAddress;
  connectionId: string;
  peer: PeerSession;
  video: RTCRtpTransceiver;
  audio: RTCRtpTransceiver;
  stats: StatsCollector;
  state: RTCPeerConnectionState;
  latest: StreamStats | null;
}

export type PresenterEndReason = "stopped" | "track-ended" | "server" | "error";

type PresenterEvents = {
  peers: PeerInfo[];
  ended: PresenterEndReason;
  screen: ScreenState;
};

export interface PresenterOptions {
  client: TogetherClient;
  stream: MediaStream;
  source: CaptureSource;
  quality: QualitySettings;
  audio: boolean;
  logger?: Pick<Console, "debug" | "warn">;
}

/**
 * Presenter side of a screen-sharing session: one capture stream, one peer connection per
 * viewer (other participants' web clients). Peer connections are kept in sync with the room.
 */
export class PresenterSession {
  readonly events = new TypedEmitter<PresenterEvents>();
  private readonly client: TogetherClient;
  private readonly ice: IceServerCache;
  private readonly peers = new Map<string, PresenterPeer>();
  private readonly offs: Array<() => void> = [];
  private stream: MediaStream;
  private source: CaptureSource;
  private quality: QualitySettings;
  private audioEnabled: boolean;
  private codecOrder: Codec[] = [];
  private sessionIdValue: string | null = null;
  private stopped = false;
  private readonly logger: PresenterOptions["logger"];

  constructor(options: PresenterOptions) {
    this.client = options.client;
    this.ice = new IceServerCache(options.client);
    this.stream = options.stream;
    this.source = options.source;
    this.quality = options.quality;
    this.audioEnabled = options.audio;
    this.logger = options.logger;
  }

  get sessionId(): string | null {
    return this.sessionIdValue;
  }

  get mediaStream(): MediaStream {
    return this.stream;
  }

  get hasAudio(): boolean {
    return this.stream.getAudioTracks().length > 0;
  }

  async start(): Promise<ScreenState> {
    await this.ice.get();
    this.codecOrder = await this.resolveCodecOrder(this.quality);
    const video = this.stream.getVideoTracks()[0];
    if (video) await applyTrackQuality(video, this.quality);
    this.applyAudioEnabled();

    const screen = await this.client.request("screen:start", {
      source: this.source,
      audio: this.audioEnabled && this.hasAudio,
      quality: this.quality,
    });
    this.sessionIdValue = screen.sessionId;
    this.watchTracks(this.stream);
    this.offs.push(this.client.on("room", (room) => this.onRoom(room)));
    this.offs.push(onSignals(this.client, (signal) => void this.onSignal(signal)));
    this.onRoom(this.client.room);
    this.events.emit("screen", screen);
    return screen;
  }

  /** Stop sharing. `notify` tells the server (false when the server already ended it). */
  async stop(reason: PresenterEndReason = "stopped", notify = true): Promise<void> {
    if (this.stopped) return;
    this.stopped = true;
    this.offs.splice(0).forEach((off) => off());
    for (const entry of this.peers.values()) this.closePeer(entry, true);
    this.peers.clear();
    this.stream.getTracks().forEach((track) => track.stop());
    if (notify && this.sessionIdValue && this.client.socket.connected) {
      await this.client
        .request("screen:stop", { sessionId: this.sessionIdValue })
        .catch(() => undefined);
    }
    this.events.emit("ended", reason);
    this.events.clear();
  }

  /**
   * Change quality during an active session. Resolution, frame rate and bitrate apply live;
   * only a change of codec order renegotiates (without an ICE restart).
   */
  async setQuality(quality: QualitySettings): Promise<void> {
    // In "auto" mode the codec ranking depends on the preset's resolution and frame rate.
    const rerank =
      quality.codec !== this.quality.codec ||
      (quality.codec === "auto" && quality.presetId !== this.quality.presetId);
    this.quality = quality;
    const video = this.stream.getVideoTracks()[0];
    if (video) await applyTrackQuality(video, quality);
    let codecChanged = false;
    if (rerank) {
      const order = await this.resolveCodecOrder(quality);
      codecChanged = order.join() !== this.codecOrder.join();
      this.codecOrder = order;
    }
    await Promise.all(
      [...this.peers.values()].map(async (entry) => {
        await this.applyVideoQuality(entry);
        if (codecChanged) {
          // Codec preferences take effect with the next offer.
          applyCodecPreferences(entry.video, this.codecOrder);
          entry.peer.renegotiate();
        }
      }),
    );
    if (this.sessionIdValue) {
      await this.client
        .request("screen:quality:update", {
          sessionId: this.sessionIdValue,
          quality,
          audio: this.audioEnabled && this.hasAudio,
        })
        .catch(() => undefined);
    }
  }

  setAudioEnabled(enabled: boolean): void {
    this.audioEnabled = enabled;
    this.applyAudioEnabled();
    if (this.sessionIdValue) {
      void this.client
        .request("screen:quality:update", {
          sessionId: this.sessionIdValue,
          quality: this.quality,
          audio: enabled && this.hasAudio,
        })
        .catch(() => undefined);
    }
  }

  get audioOn(): boolean {
    return this.audioEnabled;
  }

  /** Switch to a new capture (different tab/window/screen) without renegotiating. */
  async replaceStream(stream: MediaStream, source: CaptureSource): Promise<void> {
    const old = this.stream;
    this.stream = stream;
    this.source = source;
    const video = stream.getVideoTracks()[0] ?? null;
    const audio = stream.getAudioTracks()[0] ?? null;
    if (video) await applyTrackQuality(video, this.quality);
    this.applyAudioEnabled();
    await Promise.all(
      [...this.peers.values()].map(async (entry) => {
        await entry.video.sender.replaceTrack(video);
        await entry.audio.sender.replaceTrack(audio);
        entry.video.sender.setStreams?.(stream);
        entry.audio.sender.setStreams?.(stream);
        await this.applyVideoQuality(entry);
      }),
    );
    this.watchTracks(stream);
    old.getTracks().forEach((track) => track.stop());
    if (this.sessionIdValue) {
      await this.client
        .request("screen:quality:update", {
          sessionId: this.sessionIdValue,
          quality: this.quality,
          audio: this.audioEnabled && this.hasAudio,
        })
        .catch(() => undefined);
    }
  }

  peerInfo(): PeerInfo[] {
    return [...this.peers.values()].map((p) => ({
      address: p.address,
      state: p.state,
      stats: p.latest,
    }));
  }

  // -------------------------------------------------------------------------

  /** Applies the current encoder parameters to one viewer's video sender. Never throws. */
  private async applyVideoQuality(entry: PresenterPeer): Promise<void> {
    try {
      await applyVideoSenderQuality(entry.video.sender, this.quality);
    } catch (error) {
      // Not fatal (the stream keeps the browser's defaults), but quality settings then have
      // no effect on this viewer, so say so.
      this.logger?.warn("[together] could not apply video quality settings", error);
    }
  }

  private applyAudioEnabled(): void {
    for (const track of this.stream.getAudioTracks()) track.enabled = this.audioEnabled;
  }

  private watchTracks(stream: MediaStream): void {
    const video = stream.getVideoTracks()[0];
    // Fired when the user clicks the browser's native "Stop sharing" button.
    video?.addEventListener(
      "ended",
      () => {
        if (this.stream === stream) void this.stop("track-ended");
      },
      { once: true },
    );
  }

  private async resolveCodecOrder(quality: QualitySettings): Promise<Codec[]> {
    if (quality.codec !== "auto") return [quality.codec];
    try {
      return await rankCodecsForHardware(getQualityPreset(quality.presetId));
    } catch {
      return [];
    }
  }

  private viewersOf(room: RoomState): PeerAddress[] {
    const me = this.client.participantId;
    return room.participants
      .filter((p) => p.id !== me && p.status === "connected" && p.clients.includes("web"))
      .map((p) => ({ participantId: p.id, client: "web" as const }));
  }

  private onRoom(room: RoomState | null): void {
    if (this.stopped) return;
    if (!room) {
      void this.stop("server", false);
      return;
    }
    if (room.screen.status !== "live" || room.screen.sessionId !== this.sessionIdValue) {
      // Ended by the server: owner stop, mode switch, or presenter grace expiry.
      void this.stop("server", false);
      return;
    }
    const viewers = this.viewersOf(room);
    const wanted = new Set(viewers.map(peerKey));
    for (const [key, entry] of this.peers) {
      if (!wanted.has(key)) {
        this.closePeer(entry, false);
        this.peers.delete(key);
      }
    }
    for (const viewer of viewers) {
      if (!this.peers.has(peerKey(viewer))) void this.createPeer(viewer);
    }
    this.emitPeers();
  }

  private async createPeer(address: PeerAddress): Promise<PresenterPeer | null> {
    if (this.stopped || !this.sessionIdValue) return null;
    const key = peerKey(address);
    const sessionId = this.sessionIdValue;
    const connectionId = randomBase64Url(9);
    const iceServers = await this.ice.get();
    if (this.stopped || this.peers.has(key)) return this.peers.get(key) ?? null;

    let entry: PresenterPeer | null = null;
    const peer = new PeerSession({
      polite: false,
      iceServers,
      logger: this.logger,
      signal: (message) => sendSignal(this.client, sessionId, connectionId, address, message),
      onStateChange: (state) => {
        if (!entry) return;
        entry.state = state;
        this.emitPeers();
      },
    });

    const videoTrack = this.stream.getVideoTracks()[0] ?? null;
    const audioTrack = this.stream.getAudioTracks()[0] ?? null;
    // Both transceivers always exist so a later source with/without audio needs no renegotiation.
    const video = peer.pc.addTransceiver(videoTrack ?? "video", {
      direction: "sendonly",
      streams: [this.stream],
      sendEncodings: [initialVideoEncoding(this.quality, videoTrack)],
    });
    const audio = peer.pc.addTransceiver(audioTrack ?? "audio", {
      direction: "sendonly",
      streams: [this.stream],
    });
    applyCodecPreferences(video, this.codecOrder);

    const stats = new StatsCollector(
      peer.pc,
      "outbound",
      (s) => {
        if (!entry) return;
        entry.latest = s;
        this.emitPeers();
      },
      { targetFps: () => getQualityPreset(this.quality.presetId).frameRate },
    );

    entry = {
      address,
      connectionId,
      peer,
      video,
      audio,
      stats,
      state: peer.pc.connectionState,
      latest: null,
    };
    this.peers.set(key, entry);
    stats.start();
    const created = entry;
    // Encoder parameters can be applied once the sender has negotiated parameters.
    peer.pc.addEventListener("connectionstatechange", () => {
      if (peer.pc.connectionState === "connected") {
        void this.applyVideoQuality(created);
        void applyAudioSenderQuality(created.audio.sender);
      }
    });
    return entry;
  }

  private closePeer(entry: PresenterPeer, notify: boolean): void {
    entry.stats.stop();
    entry.peer.close();
    if (notify && this.sessionIdValue && this.client.socket.connected) {
      void this.client
        .request("webrtc:disconnect", {
          sessionId: this.sessionIdValue,
          connectionId: entry.connectionId,
          to: entry.address,
        })
        .catch(() => undefined);
    }
  }

  private async onSignal(signal: IncomingSignal): Promise<void> {
    if (this.stopped || signal.sessionId !== this.sessionIdValue) return;
    const key = peerKey(signal.from);
    let entry = this.peers.get(key);

    if (
      signal.message.type === "restart" &&
      (!entry || entry.connectionId !== signal.connectionId)
    ) {
      // The viewer has no connection matching ours (reload or lost state): start fresh.
      if (entry) {
        this.closePeer(entry, false);
        this.peers.delete(key);
      }
      if (signal.disconnect) return;
      const room = this.client.room;
      if (room && this.viewersOf(room).some((v) => samePeer(v, signal.from)))
        await this.createPeer(signal.from);
      this.emitPeers();
      return;
    }
    if (!entry || entry.connectionId !== signal.connectionId) return;
    if (signal.disconnect) {
      this.closePeer(entry, false);
      this.peers.delete(key);
      this.emitPeers();
      return;
    }
    entry = this.peers.get(key)!;
    await entry.peer.handleSignal(signal.message);
  }

  private emitPeers(): void {
    this.events.emit("peers", this.peerInfo());
  }
}

export type ViewerState =
  "waiting" | "connecting" | "connected" | "reconnecting" | "failed" | "closed";

type ViewerEvents = {
  stream: MediaStream | null;
  state: ViewerState;
  stats: StreamStats;
};

export interface ViewerOptions {
  client: TogetherClient;
  sessionId: string;
  presenter: PeerAddress;
  /** Expected frame rate (for quality classification). */
  targetFps?: () => number | undefined;
  logger?: Pick<Console, "debug" | "warn">;
}

/**
 * Viewer side: answers the presenter's offers (polite peer), exposes the remote stream and
 * requests a fresh connection if none arrives or the connection fails for too long.
 */
export class ViewerSession {
  readonly events = new TypedEmitter<ViewerEvents>();
  private readonly client: TogetherClient;
  private readonly ice: IceServerCache;
  private readonly sessionIdValue: string;
  private readonly presenter: PeerAddress;
  private peer: PeerSession | null = null;
  private connectionId: string | null = null;
  private stats: StatsCollector | null = null;
  private stream: MediaStream | null = null;
  private stateValue: ViewerState = "waiting";
  private offs: Array<() => void> = [];
  private watchdog: ReturnType<typeof setInterval> | null = null;
  private lastProgressAt = Date.now();
  private closed = false;

  constructor(private readonly options: ViewerOptions) {
    this.client = options.client;
    this.ice = new IceServerCache(options.client);
    this.sessionIdValue = options.sessionId;
    this.presenter = options.presenter;
  }

  get sessionId(): string {
    return this.sessionIdValue;
  }

  get presenterAddress(): PeerAddress {
    return this.presenter;
  }

  get state(): ViewerState {
    return this.stateValue;
  }

  get mediaStream(): MediaStream | null {
    return this.stream;
  }

  start(): void {
    void this.ice.get();
    this.offs.push(onSignals(this.client, (signal) => void this.onSignal(signal)));
    // After a socket reconnect, ask for a fresh connection if ours is not healthy.
    this.offs.push(
      this.client.on("resumed", () => {
        if (this.stateValue !== "connected") this.requestConnection();
      }),
    );
    this.lastProgressAt = Date.now();
    this.watchdog = setInterval(() => this.checkHealth(), 1_000);
  }

  /** Ask the presenter for a (new) connection. */
  requestConnection(): void {
    if (this.closed || !this.client.socket.connected) return;
    this.lastProgressAt = Date.now();
    void this.client
      .request("webrtc:restart", {
        sessionId: this.sessionIdValue,
        connectionId: this.connectionId ?? NO_CONNECTION_ID,
        to: this.presenter,
      })
      .catch(() => undefined);
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    if (this.watchdog) clearInterval(this.watchdog);
    this.offs.splice(0).forEach((off) => off());
    if (this.connectionId && this.client.socket.connected) {
      void this.client
        .request("webrtc:disconnect", {
          sessionId: this.sessionIdValue,
          connectionId: this.connectionId,
          to: this.presenter,
        })
        .catch(() => undefined);
    }
    this.teardownPeer();
    this.setState("closed");
    this.events.emit("stream", null);
    this.events.clear();
  }

  private async onSignal(signal: IncomingSignal): Promise<void> {
    if (
      this.closed ||
      signal.sessionId !== this.sessionIdValue ||
      !samePeer(signal.from, this.presenter)
    )
      return;
    const isOffer =
      signal.message.type === "description" && signal.message.description.type === "offer";

    if (signal.connectionId !== this.connectionId) {
      if (!isOffer) return; // Message for a connection we do not have.
      this.teardownPeer();
      await this.createPeer(signal.connectionId);
    }
    if (signal.disconnect) {
      this.teardownPeer();
      this.setState("waiting");
      return;
    }
    await this.peer?.handleSignal(signal.message);
  }

  private async createPeer(connectionId: string): Promise<void> {
    const iceServers = await this.ice.get();
    this.connectionId = connectionId;
    this.setState("connecting");
    this.lastProgressAt = Date.now();
    const sessionId = this.sessionIdValue;
    const peer = new PeerSession({
      polite: true,
      iceServers,
      logger: this.options.logger,
      signal: (message) =>
        sendSignal(this.client, sessionId, connectionId, this.presenter, message),
      onTrack: (event) => this.onTrack(event),
      onStateChange: (state) => this.onPeerState(state),
    });
    this.peer = peer;
    this.stats = new StatsCollector(peer.pc, "inbound", (s) => this.events.emit("stats", s), {
      targetFps: this.options.targetFps,
    });
    this.stats.start();
  }

  private onTrack(event: RTCTrackEvent): void {
    const stream = event.streams[0] ?? this.stream ?? new MediaStream();
    if (!event.streams[0] && !stream.getTracks().includes(event.track))
      stream.addTrack(event.track);
    if (this.stream !== stream) {
      this.stream = stream;
      this.events.emit("stream", stream);
    } else {
      this.events.emit("stream", stream);
    }
  }

  private onPeerState(state: RTCPeerConnectionState): void {
    switch (state) {
      case "connected":
        this.lastProgressAt = Date.now();
        this.setState("connected");
        break;
      case "disconnected":
        this.setState("reconnecting");
        break;
      case "failed":
        this.setState("failed");
        break;
      case "connecting":
      case "new":
        if (this.stateValue !== "reconnecting") this.setState("connecting");
        break;
      case "closed":
        break;
    }
  }

  private checkHealth(): void {
    if (this.closed) return;
    const stuckFor = Date.now() - this.lastProgressAt;
    const healthy = this.stateValue === "connected";
    if (healthy) {
      this.lastProgressAt = Date.now();
      return;
    }
    // No offer yet, or the connection could not recover: request a fresh one.
    const limit = this.stateValue === "waiting" ? 3_000 : 10_000;
    if (stuckFor > limit) {
      if (this.stateValue === "failed" || this.stateValue === "reconnecting") {
        this.teardownPeer();
        this.setState("reconnecting");
      }
      this.requestConnection();
    }
  }

  private teardownPeer(): void {
    this.stats?.stop();
    this.stats = null;
    this.peer?.close();
    this.peer = null;
    this.connectionId = null;
  }

  private setState(state: ViewerState): void {
    if (this.stateValue === state) return;
    this.stateValue = state;
    this.events.emit("state", state);
  }
}
