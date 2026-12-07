import {
  NO_CONNECTION_ID,
  randomBase64Url,
  type CallMediaRequest,
  type CallState,
  type PeerAddress,
  type RoomState,
} from "@together/shared";
import type { TogetherClient } from "@together/socket-client";
import { TypedEmitter } from "@together/socket-client";
import { AudioLevelMeter } from "./audio-level";
import {
  isNoiseReductionSupported,
  NoiseReducer,
  type NoiseReducerAssets,
} from "./noise-reduction";
import { PeerSession } from "./peer-session";
import { IceServerCache, onSignals, sendSignal, type IncomingSignal } from "./signaling";

// ---------------------------------------------------------------------------
// Capture
// ---------------------------------------------------------------------------

/** Microphone audio for voice: unlike shared media audio, voice processing stays on. */
export const VOICE_AUDIO_CONSTRAINTS: MediaTrackConstraints = {
  echoCancellation: true,
  noiseSuppression: true,
  autoGainControl: true,
  channelCount: { ideal: 1 },
};

export const CAMERA_VIDEO_CONSTRAINTS: MediaTrackConstraints = {
  width: { ideal: 1280 },
  height: { ideal: 720 },
  frameRate: { ideal: 30, max: 30 },
};

export function isUserMediaSupported(): boolean {
  return typeof navigator !== "undefined" && !!navigator.mediaDevices?.getUserMedia;
}

/** `ideal`, not `exact`: a remembered device that was unplugged falls back to the default one. */
function withDevice(constraints: MediaTrackConstraints, deviceId?: string | null) {
  return deviceId ? { ...constraints, deviceId: { ideal: deviceId } } : constraints;
}

export async function captureMicrophone(deviceId?: string | null): Promise<MediaStreamTrack> {
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: withDevice(VOICE_AUDIO_CONSTRAINTS, deviceId),
  });
  return stream.getAudioTracks()[0]!;
}

export async function captureCamera(deviceId?: string | null): Promise<MediaStreamTrack> {
  const stream = await navigator.mediaDevices.getUserMedia({
    video: withDevice(CAMERA_VIDEO_CONSTRAINTS, deviceId),
  });
  return stream.getVideoTracks()[0]!;
}

export interface CallMediaOptions {
  audio: boolean;
  video: boolean;
  audioDeviceId?: string | null;
  videoDeviceId?: string | null;
}

export interface CallMediaCapture {
  /** Whatever could be captured: a microphone track, a camera track, both or neither. */
  stream: MediaStream;
  /** Why the microphone could not be captured, if it was requested and failed. */
  audioError: unknown;
  /** Why the camera could not be captured, if it was requested and failed. */
  videoError: unknown;
}

/**
 * Captures the microphone and camera for a call. Asks for both at once (one permission prompt);
 * if that fails, tries each on its own, so a missing or busy camera never costs the microphone.
 */
export async function captureCallMedia(options: CallMediaOptions): Promise<CallMediaCapture> {
  const stream = new MediaStream();
  const result: CallMediaCapture = { stream, audioError: null, videoError: null };
  if (!options.audio && !options.video) return result;
  if (!isUserMediaSupported()) {
    const error = new Error("This browser cannot use a microphone or camera.");
    if (options.audio) result.audioError = error;
    if (options.video) result.videoError = error;
    return result;
  }
  try {
    const captured = await navigator.mediaDevices.getUserMedia({
      audio: options.audio ? withDevice(VOICE_AUDIO_CONSTRAINTS, options.audioDeviceId) : false,
      video: options.video ? withDevice(CAMERA_VIDEO_CONSTRAINTS, options.videoDeviceId) : false,
    });
    captured.getTracks().forEach((track) => stream.addTrack(track));
    return result;
  } catch (error) {
    if (!(options.audio && options.video)) {
      if (options.audio) result.audioError = error;
      else result.videoError = error;
      return result;
    }
  }
  try {
    stream.addTrack(await captureMicrophone(options.audioDeviceId));
  } catch (error) {
    result.audioError = error;
  }
  try {
    stream.addTrack(await captureCamera(options.videoDeviceId));
  } catch (error) {
    result.videoError = error;
  }
  return result;
}

// ---------------------------------------------------------------------------
// Encoding
// ---------------------------------------------------------------------------

export interface CallVideoEncoding {
  maxBitrate: number;
  maxFramerate: number;
  scaleResolutionDownBy: number;
}

/** Per-connection camera targets: in a mesh every peer gets its own copy of the camera. */
const CALL_VIDEO_TIERS = [
  { maxPeers: 1, height: 720, bitrate: 1_500_000, fps: 30 },
  { maxPeers: 2, height: 720, bitrate: 1_000_000, fps: 30 },
  { maxPeers: 4, height: 480, bitrate: 600_000, fps: 30 },
  { maxPeers: Infinity, height: 360, bitrate: 350_000, fps: 24 },
] as const;

/**
 * Camera encoder limits for each peer connection, given how many peers this member sends to
 * and the captured height. The camera is never upscaled.
 */
export function callVideoEncoding(peers: number, captureHeight: number | null): CallVideoEncoding {
  const tier = CALL_VIDEO_TIERS.find((t) => peers <= t.maxPeers) ?? CALL_VIDEO_TIERS[3];
  const scale = captureHeight && captureHeight > tier.height ? captureHeight / tier.height : 1;
  return { maxBitrate: tier.bitrate, maxFramerate: tier.fps, scaleResolutionDownBy: scale };
}

/** Upload a member needs for camera video to `peers` others, in kbps (voice adds ~32 each). */
export function callUploadKbps(peers: number): number {
  return peers <= 0 ? 0 : (callVideoEncoding(peers, null).maxBitrate / 1000) * peers;
}

async function applyCallVideoEncoding(
  sender: RTCRtpSender,
  encoding: CallVideoEncoding,
): Promise<void> {
  const params = sender.getParameters();
  if (!params.encodings || params.encodings.length === 0) params.encodings = [{}];
  for (const entry of params.encodings) Object.assign(entry, encoding);
  await sender.setParameters(params);
}

/** Voice goes first when the network is congested. */
async function applyVoicePriority(sender: RTCRtpSender): Promise<void> {
  const params = sender.getParameters();
  if (!params.encodings || params.encodings.length === 0) params.encodings = [{}];
  for (const entry of params.encodings) {
    entry.priority = "high";
    entry.networkPriority = "high";
  }
  await sender.setParameters(params);
}

/**
 * In each pair of call members, the one with the smaller participant id offers: it is the
 * impolite peer and owns the pair's connection id. The other answers, and asks for a fresh
 * connection when none arrives.
 */
export function isCallOfferer(self: string, remote: string): boolean {
  return self < remote;
}

// ---------------------------------------------------------------------------
// Session
// ---------------------------------------------------------------------------

export type CallPeerState = "connecting" | "connected" | "reconnecting" | "failed";

export interface CallPeerInfo {
  participantId: string;
  state: CallPeerState;
  /** Received camera and microphone. A new stream object whenever its tracks change. */
  stream: MediaStream | null;
}

export interface CallLocalMedia {
  /** Microphone captured and unmuted. */
  audio: boolean;
  /** Camera on. */
  video: boolean;
  /** Whether a microphone track exists at all (muted or not). */
  hasMicrophone: boolean;
  /**
   * Background noise reduction (RNNoise) is on: chosen, and it did not fail to start. Applies
   * whenever there is a microphone.
   */
  noiseReduction: boolean;
  /** Local tracks for the self view. A new stream object whenever its tracks change. */
  stream: MediaStream;
}

export type CallEndReason = "left" | "server" | "error";

type CallEvents = {
  peers: CallPeerInfo[];
  media: CallLocalMedia;
  /** Participant ids of the members currently speaking, this one included. Sent on change. */
  speaking: string[];
  ended: CallEndReason;
};

export interface CallSessionOptions {
  client: TogetherClient;
  /** Microphone and camera tracks, either optional. The session owns them and stops them. */
  stream: MediaStream;
  /** Start with background noise reduction on. Needs `noiseReducerAssets`. */
  noiseReduction?: boolean;
  /** Where RNNoise's files are served. Without them, noise reduction is unavailable. */
  noiseReducerAssets?: NoiseReducerAssets;
  logger?: Pick<Console, "debug" | "warn">;
}

interface CallPeer {
  participantId: string;
  address: PeerAddress;
  offerer: boolean;
  connectionId: string | null;
  peer: PeerSession | null;
  audio: RTCRtpTransceiver | null;
  video: RTCRtpTransceiver | null;
  stream: MediaStream | null;
  state: CallPeerState;
  lastProgressAt: number;
}

/** A level of 0.04 RMS is quiet speech; background noise after suppression stays well below. */
const SPEAKING_LEVEL = 0.04;
const SPEAKING_HOLD_MS = 450;
const LEVEL_SAMPLE_MS = 150;
/** Answering side: how long to wait for an offer, then for the connection, before asking again. */
const OFFER_TIMEOUT_MS = 3_000;
const CONNECT_TIMEOUT_MS = 10_000;
/** Offering side: rebuild a connection still not up after this long (normally the answerer asks first). */
const OFFERER_REBUILD_MS = 15_000;

/**
 * This participant's side of the room's call: a full mesh with one peer connection to every
 * other member, each sending and receiving a microphone and a camera.
 *
 * Both media lines always exist, so turning the camera or microphone on and off, or switching
 * devices, only replaces tracks and never renegotiates. Connection ids, perfect negotiation and
 * ICE restarts work as for screen sharing (docs/WEBRTC.md).
 */
export class CallSession {
  readonly events = new TypedEmitter<CallEvents>();
  private readonly client: TogetherClient;
  private readonly ice: IceServerCache;
  private readonly logger: CallSessionOptions["logger"];
  private readonly peers = new Map<string, CallPeer>();
  private readonly offs: Array<() => void> = [];
  /** Groups the outgoing tracks under one msid, so receivers keep audio and video in sync. */
  private readonly syncStream = new MediaStream();
  private iceServers: RTCIceServer[] = [];
  /** The captured microphone: muting, the self view and device ids use it. */
  private micTrack: MediaStreamTrack | null;
  /** What the peers receive: the noise reducer's output while it runs, otherwise `micTrack`. */
  private outgoingMic: MediaStreamTrack | null;
  private cameraTrack: MediaStreamTrack | null;
  private readonly noiseReducerAssets: NoiseReducerAssets | null;
  private noiseReduction: boolean;
  private reducer: NoiseReducer | null = null;
  /** Outgoing microphone updates run one at a time (they wait for the reducer to start). */
  private micUpdates: Promise<void> = Promise.resolve();
  private previewStream = new MediaStream();
  private meter: AudioLevelMeter | null = null;
  private readonly loudAt = new Map<string, number>();
  private speakingKey = "";
  private sessionIdValue: string | null = null;
  private rejoining = false;
  private stopped = false;
  private timers: Array<ReturnType<typeof setInterval>> = [];

  constructor(options: CallSessionOptions) {
    this.client = options.client;
    this.ice = new IceServerCache(options.client);
    this.logger = options.logger;
    this.micTrack = options.stream.getAudioTracks()[0] ?? null;
    this.outgoingMic = this.micTrack;
    this.cameraTrack = options.stream.getVideoTracks()[0] ?? null;
    this.noiseReducerAssets = options.noiseReducerAssets ?? null;
    this.noiseReduction = (options.noiseReduction ?? false) && this.canReduceNoise();
    this.watchTrack(this.micTrack);
    this.watchTrack(this.cameraTrack);
    this.rebuildPreview();
  }

  get sessionId(): string | null {
    return this.sessionIdValue;
  }

  get media(): CallLocalMedia {
    return {
      audio: this.flags().audio,
      video: this.flags().video,
      hasMicrophone: this.micTrack !== null,
      noiseReduction: this.noiseReduction,
      stream: this.previewStream,
    };
  }

  /** Joins the call (starting it if needed) and connects to every other member. */
  async start(): Promise<CallState> {
    // Not awaited: the call starts with the plain microphone and switches once RNNoise is ready.
    void this.updateOutgoingMic();
    this.iceServers = await this.ice.get();
    // Signals can arrive between the server adding us and the join acknowledgement: keep them.
    const early: IncomingSignal[] = [];
    this.offs.push(
      onSignals(this.client, (signal) => {
        if (this.sessionIdValue) this.onSignal(signal);
        else early.push(signal);
      }),
    );
    this.offs.push(this.client.on("room", (room) => this.onRoom(room)));
    this.offs.push(
      this.client.on("status", (status) => {
        if (status === "reconnecting") this.rejoining = true;
      }),
    );
    this.offs.push(this.client.on("resumed", () => void this.rejoin()));

    let call: CallState;
    try {
      call = await this.client.request("call:join", this.flags());
    } catch (error) {
      await this.stop("error", false);
      throw error;
    }
    if (this.stopped) {
      // Stopped while joining: the server added us anyway, so leave again.
      void this.client.request("call:leave", {}).catch(() => undefined);
      return call;
    }
    this.sessionIdValue = call.sessionId;
    this.timers.push(setInterval(() => this.checkHealth(), 1_000));
    this.timers.push(setInterval(() => this.sampleLevels(), LEVEL_SAMPLE_MS));
    this.timers.push(setInterval(() => void this.refreshIceServers(), 60_000));
    this.resetMeter();
    this.onRoom(this.client.room);
    early.splice(0).forEach((signal) => this.onSignal(signal));
    this.emitMedia();
    return call;
  }

  /** Leave the call. `notify` tells the server (false when the server already removed us). */
  async stop(reason: CallEndReason = "left", notify = true): Promise<void> {
    if (this.stopped) return;
    this.stopped = true;
    this.timers.splice(0).forEach((timer) => clearInterval(timer));
    this.offs.splice(0).forEach((off) => off());
    for (const entry of this.peers.values()) this.teardown(entry);
    this.peers.clear();
    this.meter?.close();
    this.meter = null;
    this.reducer?.close();
    this.reducer = null;
    this.micTrack?.stop();
    this.cameraTrack?.stop();
    if (notify && this.sessionIdValue && this.client.socket.connected) {
      await this.client.request("call:leave", {}).catch(() => undefined);
    }
    this.events.emit("ended", reason);
    this.events.clear();
  }

  /** Mute or unmute the microphone (keeps the track: unmuting needs no new permission). */
  setMicrophoneEnabled(enabled: boolean): void {
    if (!this.micTrack || this.micTrack.enabled === enabled) return;
    this.micTrack.enabled = enabled;
    this.publishMedia();
  }

  /** Use another microphone track (first capture, or a device switch), or none. */
  async setMicrophone(track: MediaStreamTrack | null): Promise<void> {
    if (this.stopped) {
      track?.stop();
      return;
    }
    const old = this.micTrack;
    if (old === track) return;
    this.micTrack = track;
    this.watchTrack(track);
    await this.updateOutgoingMic();
    old?.stop();
    this.rebuildPreview();
    this.publishMedia();
  }

  /**
   * Turn background noise reduction on or off. Resolves once the peers receive the result;
   * `media.noiseReduction` is then false if it could not start.
   */
  async setNoiseReduction(enabled: boolean): Promise<void> {
    if (this.stopped) return;
    this.noiseReduction = enabled && this.canReduceNoise();
    // At once, not after RNNoise has loaded; a failure to start is reported again.
    this.emitMedia();
    await this.updateOutgoingMic();
  }

  /** Turn the camera on with a track, switch cameras, or turn it off with null (stops it). */
  async setCamera(track: MediaStreamTrack | null): Promise<void> {
    if (this.stopped) {
      track?.stop();
      return;
    }
    const old = this.cameraTrack;
    if (old === track) return;
    this.cameraTrack = track;
    this.watchTrack(track);
    await this.replaceOutgoing("video", track);
    old?.stop();
    this.applyVideoEncodings();
    this.rebuildPreview();
    this.publishMedia();
  }

  peerInfo(): CallPeerInfo[] {
    return [...this.peers.values()].map((entry) => ({
      participantId: entry.participantId,
      state: entry.state,
      stream: entry.stream,
    }));
  }

  // -------------------------------------------------------------------------
  // Membership
  // -------------------------------------------------------------------------

  private onRoom(room: RoomState | null): void {
    if (this.stopped || !this.sessionIdValue) return;
    if (!room) {
      void this.stop("server", false);
      return;
    }
    const me = this.client.participantId;
    const inCall =
      room.call.sessionId === this.sessionIdValue &&
      room.call.members.some((m) => m.participantId === me);
    if (!inCall) {
      // While reconnecting the server may have let our seat go; rejoin() reclaims it.
      if (!this.rejoining) void this.stop("server", false);
      return;
    }
    const others = room.call.members.filter((m) => m.participantId !== me);
    const wanted = new Set(others.map((m) => m.participantId));
    const before = this.peers.size;
    for (const [id, entry] of this.peers) {
      if (!wanted.has(id)) {
        this.teardown(entry);
        this.peers.delete(id);
        this.loudAt.delete(id);
      }
    }
    for (const member of others) {
      if (!this.peers.has(member.participantId)) this.addPeer(member.participantId);
    }
    if (this.peers.size !== before) this.applyVideoEncodings();
    this.emitPeers();
  }

  /** After a socket reconnect: reclaim our seat (or join again) and repair broken connections. */
  private async rejoin(): Promise<void> {
    if (this.stopped || !this.sessionIdValue) return;
    try {
      const call = await this.client.request("call:join", this.flags());
      if (this.stopped) return;
      if (call.sessionId !== this.sessionIdValue) {
        // The old call ended while we were away; this is a new one.
        for (const entry of this.peers.values()) this.teardown(entry);
        this.peers.clear();
        this.sessionIdValue = call.sessionId;
      }
      this.rejoining = false;
      this.onRoom(this.client.room);
      for (const entry of this.peers.values()) {
        if (!entry.offerer && entry.state !== "connected") this.requestConnection(entry);
      }
    } catch (error) {
      this.logger?.warn("[together] could not rejoin the call", error);
      this.rejoining = false;
      void this.stop("server", false);
    }
  }

  private addPeer(participantId: string): void {
    const me = this.client.participantId ?? "";
    const entry: CallPeer = {
      participantId,
      address: { participantId, client: "web" },
      offerer: isCallOfferer(me, participantId),
      connectionId: null,
      peer: null,
      audio: null,
      video: null,
      stream: null,
      state: "connecting",
      lastProgressAt: Date.now(),
    };
    this.peers.set(participantId, entry);
    if (entry.offerer) this.connect(entry);
  }

  // -------------------------------------------------------------------------
  // Connections
  // -------------------------------------------------------------------------

  /** Offering side: replace the pair's connection with a fresh one (new connection id). */
  private connect(entry: CallPeer): void {
    if (this.stopped) return;
    this.teardown(entry);
    const peer = this.createPeer(entry, randomBase64Url(9), false);
    entry.audio = peer.pc.addTransceiver(this.outgoingMic ?? "audio", {
      direction: "sendrecv",
      streams: [this.syncStream],
    });
    entry.video = peer.pc.addTransceiver(this.cameraTrack ?? "video", {
      direction: "sendrecv",
      streams: [this.syncStream],
      // Limits set before the first offer let bandwidth probing aim for them from the start.
      sendEncodings: [this.videoEncoding()],
    });
  }

  private createPeer(entry: CallPeer, connectionId: string, polite: boolean): PeerSession {
    const sessionId = this.sessionIdValue!;
    entry.connectionId = connectionId;
    entry.state = "connecting";
    entry.lastProgressAt = Date.now();
    const peer = new PeerSession({
      polite,
      iceServers: this.iceServers,
      opusStereo: false,
      logger: this.logger,
      signal: (message) => sendSignal(this.client, sessionId, connectionId, entry.address, message),
      onTrack: (event) => {
        if (entry.peer !== peer) return;
        const tracks = entry.stream?.getTracks() ?? [];
        if (!tracks.includes(event.track)) {
          // A new stream object, so media elements showing the old one pick up the new track.
          entry.stream = new MediaStream([...tracks, event.track]);
          this.emitPeers();
        }
      },
      onStateChange: (state) => {
        if (entry.peer === peer) this.onPeerState(entry, state);
      },
      beforeAnswer: polite ? (pc) => this.attachLocalTracks(entry, pc) : undefined,
    });
    entry.peer = peer;
    return peer;
  }

  /** Answering side: send our tracks on the transceivers the offer created. */
  private async attachLocalTracks(entry: CallPeer, pc: RTCPeerConnection): Promise<void> {
    for (const transceiver of pc.getTransceivers()) {
      const kind = transceiver.receiver.track.kind;
      if (kind === "audio" && !entry.audio) entry.audio = transceiver;
      else if (kind === "video" && !entry.video) entry.video = transceiver;
    }
    const pairs = [
      [entry.audio, this.outgoingMic],
      [entry.video, this.cameraTrack],
    ] as const;
    for (const [transceiver, track] of pairs) {
      if (!transceiver) continue;
      transceiver.direction = "sendrecv";
      transceiver.sender.setStreams?.(this.syncStream);
      try {
        await transceiver.sender.replaceTrack(track);
      } catch (error) {
        this.logger?.warn("[together] could not attach a call track", error);
      }
    }
  }

  private onSignal(signal: IncomingSignal): void {
    if (this.stopped || signal.sessionId !== this.sessionIdValue || signal.from.client !== "web")
      return;
    const entry = this.peers.get(signal.from.participantId);
    if (!entry) return;
    const { message } = signal;

    if (entry.offerer) {
      if (message.type === "restart" && signal.connectionId !== entry.connectionId) {
        // The other side has no connection matching ours (it reloaded or gave up): start fresh.
        if (!signal.disconnect) this.connect(entry);
        return;
      }
      if (signal.connectionId !== entry.connectionId) return;
      if (signal.disconnect) {
        this.teardown(entry);
        this.emitPeers();
        return;
      }
      void entry.peer?.handleSignal(message);
      return;
    }

    const isOffer = message.type === "description" && message.description.type === "offer";
    if (signal.connectionId !== entry.connectionId) {
      if (!isOffer || signal.disconnect) return; // For a connection we do not have.
      this.teardown(entry);
      this.createPeer(entry, signal.connectionId, true);
    }
    if (signal.disconnect) {
      this.teardown(entry);
      entry.state = "connecting";
      entry.lastProgressAt = Date.now();
      this.emitPeers();
      return;
    }
    void entry.peer?.handleSignal(message);
  }

  private onPeerState(entry: CallPeer, state: RTCPeerConnectionState): void {
    switch (state) {
      case "connected":
        entry.state = "connected";
        entry.lastProgressAt = Date.now();
        void this.applySenderParameters(entry);
        break;
      case "disconnected":
        entry.state = "reconnecting";
        break;
      case "failed":
        entry.state = "failed";
        break;
      case "new":
      case "connecting":
        if (entry.state !== "reconnecting") entry.state = "connecting";
        break;
      case "closed":
        return;
    }
    this.emitPeers();
  }

  /** Answering side: ask the offerer for a connection (a fresh one when we have none). */
  private requestConnection(entry: CallPeer): void {
    entry.lastProgressAt = Date.now();
    if (!this.sessionIdValue || !this.client.socket.connected) return;
    void this.client
      .request("webrtc:restart", {
        sessionId: this.sessionIdValue,
        connectionId: entry.connectionId ?? NO_CONNECTION_ID,
        to: entry.address,
      })
      .catch(() => undefined);
  }

  private checkHealth(): void {
    if (this.stopped || this.rejoining) return;
    const now = Date.now();
    let changed = false;
    for (const entry of this.peers.values()) {
      if (entry.state === "connected") {
        entry.lastProgressAt = now;
        continue;
      }
      const stuckFor = now - entry.lastProgressAt;
      if (entry.offerer) {
        if (stuckFor > OFFERER_REBUILD_MS) {
          this.connect(entry);
          changed = true;
        }
        continue;
      }
      if (stuckFor > (entry.peer ? CONNECT_TIMEOUT_MS : OFFER_TIMEOUT_MS)) {
        if (entry.peer && (entry.state === "failed" || entry.state === "reconnecting")) {
          // Beyond repair: drop it and ask for a fresh connection instead of an ICE restart.
          this.teardown(entry);
          entry.state = "reconnecting";
          changed = true;
        }
        this.requestConnection(entry);
      }
    }
    if (changed) this.emitPeers();
  }

  private teardown(entry: CallPeer): void {
    entry.peer?.close();
    entry.peer = null;
    entry.connectionId = null;
    entry.audio = null;
    entry.video = null;
    entry.stream = null;
  }

  private async refreshIceServers(): Promise<void> {
    this.iceServers = await this.ice.get();
    for (const entry of this.peers.values()) entry.peer?.setIceServers(this.iceServers);
  }

  // -------------------------------------------------------------------------
  // Local media
  // -------------------------------------------------------------------------

  private flags(): CallMediaRequest {
    const live = (track: MediaStreamTrack | null) => !!track && track.readyState === "live";
    return {
      audio: live(this.micTrack) && this.micTrack!.enabled,
      video: live(this.cameraTrack),
    };
  }

  private publishMedia(): void {
    this.emitMedia();
    if (!this.sessionIdValue || this.stopped || !this.client.socket.connected) return;
    void this.client.request("call:media:update", this.flags()).catch(() => undefined);
  }

  private canReduceNoise(): boolean {
    return this.noiseReducerAssets !== null && isNoiseReductionSupported();
  }

  /** Brings what the peers receive in line with the microphone and the noise reduction choice. */
  private updateOutgoingMic(): Promise<void> {
    const update = this.micUpdates.then(() => this.syncOutgoingMic());
    this.micUpdates = update.catch(() => undefined);
    return update;
  }

  private async syncOutgoingMic(): Promise<void> {
    if (this.stopped) return;
    if (this.micTrack && this.noiseReduction) {
      if (!this.reducer) {
        await this.startReducer(this.micTrack);
        if (this.stopped) return;
      } else {
        try {
          this.reducer.setInput(this.micTrack);
        } catch (error) {
          this.noiseReductionFailed(error);
        }
      }
    }
    // The microphone or the choice may have changed while the reducer started. Another update
    // is queued then, but what is sent from here on must already match them.
    const retired = this.reducer && (!this.micTrack || !this.noiseReduction) ? this.reducer : null;
    if (retired) this.reducer = null;
    const outgoing = this.reducer?.output ?? this.micTrack;
    if (outgoing !== this.outgoingMic) {
      this.outgoingMic = outgoing;
      await this.replaceOutgoing("audio", outgoing);
      this.resetMeter();
    }
    // Only once nobody receives its output any more.
    retired?.close();
  }

  private async startReducer(input: MediaStreamTrack): Promise<void> {
    let created: NoiseReducer | null = null;
    try {
      created = await NoiseReducer.create(input, this.noiseReducerAssets!, (error) => {
        if (created && created === this.reducer) this.noiseReductionFailed(error);
      });
    } catch (error) {
      this.noiseReductionFailed(error);
      return;
    }
    if (this.stopped) {
      created.close();
      return;
    }
    if (created.failed) {
      created.close();
      this.noiseReductionFailed(new Error("The noise reduction processor stopped."));
      return;
    }
    this.reducer = created;
  }

  /** Noise reduction could not start or stopped working: the plain microphone is sent instead. */
  private noiseReductionFailed(error: unknown): void {
    if (this.stopped) return;
    this.logger?.warn("[together] background noise reduction is unavailable", error);
    this.noiseReduction = false;
    this.emitMedia();
    // Needed when the processor fails later, outside an update; otherwise a no-op.
    void this.updateOutgoingMic();
  }

  /** A device unplugged or its permission revoked: treat it as turned off. */
  private watchTrack(track: MediaStreamTrack | null): void {
    track?.addEventListener(
      "ended",
      () => {
        if (this.stopped) return;
        if (track === this.micTrack) void this.setMicrophone(null);
        else if (track === this.cameraTrack) void this.setCamera(null);
      },
      { once: true },
    );
  }

  private async replaceOutgoing(kind: "audio" | "video", track: MediaStreamTrack | null) {
    await Promise.all(
      [...this.peers.values()].map(async (entry) => {
        const transceiver = kind === "audio" ? entry.audio : entry.video;
        try {
          await transceiver?.sender.replaceTrack(track);
        } catch (error) {
          this.logger?.warn("[together] could not replace a call track", error);
        }
      }),
    );
  }

  private videoEncoding(): CallVideoEncoding {
    const height = this.cameraTrack?.getSettings().height ?? null;
    return callVideoEncoding(Math.max(1, this.peers.size), height);
  }

  private applyVideoEncodings(): void {
    for (const entry of this.peers.values()) {
      if (entry.state === "connected") void this.applySenderParameters(entry);
    }
  }

  private async applySenderParameters(entry: CallPeer): Promise<void> {
    try {
      if (entry.video) await applyCallVideoEncoding(entry.video.sender, this.videoEncoding());
      if (entry.audio) await applyVoicePriority(entry.audio.sender);
    } catch (error) {
      this.logger?.debug("[together] could not apply call encoder settings", error);
    }
  }

  /** Keeps the captured microphone, not the noise reducer's output: the app reads its device id. */
  private rebuildPreview(): void {
    const tracks = [this.micTrack, this.cameraTrack].filter((t): t is MediaStreamTrack => !!t);
    this.previewStream = new MediaStream(tracks);
  }

  private resetMeter(): void {
    this.meter?.close();
    this.meter = null;
    // Measures what the others hear: with noise reduction on, typing does not count as speaking.
    const track = this.outgoingMic;
    if (!track || this.stopped || typeof AudioContext === "undefined") return;
    try {
      this.meter = new AudioLevelMeter(track);
    } catch (error) {
      this.logger?.debug("[together] no microphone level meter", error);
    }
  }

  private sampleLevels(): void {
    const now = Date.now();
    const me = this.client.participantId;
    if (me && this.meter && this.flags().audio && this.meter.level() >= SPEAKING_LEVEL) {
      this.loudAt.set(me, now);
    }
    for (const entry of this.peers.values()) {
      if (entry.state !== "connected" || !entry.audio) continue;
      const [source] = entry.audio.receiver.getSynchronizationSources?.() ?? [];
      if ((source?.audioLevel ?? 0) >= SPEAKING_LEVEL) this.loudAt.set(entry.participantId, now);
    }
    const speaking = [...this.loudAt]
      .filter(([, at]) => now - at < SPEAKING_HOLD_MS)
      .map(([id]) => id)
      .sort();
    const key = speaking.join(",");
    if (key !== this.speakingKey) {
      this.speakingKey = key;
      this.events.emit("speaking", speaking);
    }
  }

  private emitPeers(): void {
    this.events.emit("peers", this.peerInfo());
  }

  private emitMedia(): void {
    this.events.emit("media", this.media);
  }
}
