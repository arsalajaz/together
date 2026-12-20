import {
  AppError,
  NO_CONNECTION_ID,
  randomBase64Url,
  type CallMediaRequest,
  type CallMember,
  type CallState,
  type CallTransport,
  type PeerAddress,
  type RoomState,
} from "@vibe/shared";
import type { VibeClient } from "@vibe/socket-client";
import { TypedEmitter } from "@vibe/socket-client";
import { CallNetwork, MediaPath, tuneVoiceBuffer } from "./call-network";
import {
  cameraLimit,
  PAUSED,
  type CallMode,
  type CallDiagnostics,
  type SharePressure,
} from "./call-quality";
import { applyCodecPreferences, rankCodecsForHardware } from "./codecs";
import { AudioLevelMeter } from "./audio-level";
import {
  isNoiseReductionSupported,
  NoiseReducer,
  type NoiseReducerAssets,
} from "./noise-reduction";
import { PeerSession } from "./peer-session";
import { SfuLink, type SfuLocalMedia } from "./sfu";
import { IceServerCache, onSignals, sendSignal, type IncomingSignal } from "./signaling";
import { capturePhoto, SNAP_CHANNEL, SnapError, SnapLink, type CallPhoto } from "./snap";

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
  encoding: CallVideoEncoding & { active: boolean },
): Promise<void> {
  const params = sender.getParameters();
  if (!params.encodings || params.encodings.length === 0) params.encodings = [{}];
  for (const entry of params.encodings) Object.assign(entry, encoding);
  await sender.setParameters(params);
}

/** Voice goes first when the network is congested. */
async function applyVoicePriority(sender: RTCRtpSender, level: number): Promise<void> {
  const params = sender.getParameters();
  if (!params.encodings || params.encodings.length === 0) params.encodings = [{}];
  for (const entry of params.encodings) {
    entry.priority = "high";
    entry.networkPriority = "high";
    if (level >= 2) entry.maxBitrate = level >= 4 ? 18_000 : 24_000;
    else delete entry.maxBitrate;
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

/**
 * Which transport to show and hear a member through while a call runs on `preferred`: that one
 * once it carries them, otherwise the other one if it still does (the call is moving between
 * them), otherwise `preferred` (connecting).
 */
export function pickCallRoute(
  preferred: CallTransport,
  ready: Record<CallTransport, boolean>,
): CallTransport {
  if (ready[preferred]) return preferred;
  const other: CallTransport = preferred === "mesh" ? "livekit" : "mesh";
  return ready[other] ? other : preferred;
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
  /** How this member's media reaches us right now. */
  via: CallTransport;
  /**
   * This member can be asked for a photo now (`CallSession.takePhoto`): they are connected peer to
   * peer and allow photos of themselves. Their camera must also be on.
   */
  photos: boolean;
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
  network: CallDiagnostics[];
  media: CallLocalMedia;
  /** Participant ids of the members currently speaking, this one included. Sent on change. */
  speaking: string[];
  /** The transport the call runs on (the server decides it from the call's size). */
  transport: CallTransport;
  /** Could not connect to the call's LiveKit room, or lost it. It is retried. */
  sfuError: unknown;
  /** Another member took a photo of this one: their participant id. */
  photoTaken: string;
  ended: CallEndReason;
};

export interface CallSessionOptions {
  client: VibeClient;
  /** Microphone and camera tracks, either optional. The session owns them and stops them. */
  stream: MediaStream;
  mode?: CallMode;
  /** Coordinate with a web or extension presenter on the same device. */
  sharePressure?: (sessionId: string, pressure: SharePressure) => Promise<SharePressure | null>;
  /** Start with background noise reduction on. Needs `noiseReducerAssets`. */
  noiseReduction?: boolean;
  /** Where RNNoise's files are served. Without them, noise reduction is unavailable. */
  noiseReducerAssets?: NoiseReducerAssets;
  /** Let the others take photos of this member (snap.ts). Default true, as in FaceTime. */
  allowPhotos?: boolean;
  /**
   * Takes the photo another member asked for, from the live camera track. Default: the camera's
   * next frame as a JPEG (`capturePhoto`); an app can merge a burst of frames instead.
   */
  capturePhoto?: (camera: MediaStreamTrack) => Promise<CallPhoto>;
  /**
   * Creates LiveKit's end-to-end encryption worker (`livekit-client/e2ee-worker`), for servers
   * that encrypt calls on LiveKit. Without it, such calls cannot be joined over LiveKit.
   */
  createE2eeWorker?: () => Worker;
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
  /** Photos both ways over the connection's data channel, once it exists. */
  snap: SnapLink | null;
  state: CallPeerState;
  lastProgressAt: number;
  parameters: Promise<void>;
  applied: string;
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
/** Wait before connecting to LiveKit again after a failure. */
const SFU_RETRY_MS = 3_000;

/**
 * This participant's side of the room's call. Small calls are a full mesh with one peer
 * connection to every other member, each sending and receiving a microphone and a camera. From
 * `CALL_SFU_MIN_MEMBERS` members (when the server has LiveKit) the server switches the call's
 * `transport` to LiveKit, and every member sends once to the SFU instead (`SfuLink`).
 *
 * Moving between the two is make-before-break: the new transport connects while the old one keeps
 * playing, each member is switched over once the new transport carries them, and the old
 * transport is closed after that (docs/CALLS.md).
 *
 * Both media lines always exist, so turning the camera or microphone on and off, or switching
 * devices, only replaces tracks and never renegotiates. Connection ids, perfect negotiation and
 * ICE restarts work as for screen sharing (docs/WEBRTC.md).
 */
export class CallSession {
  readonly events = new TypedEmitter<CallEvents>();
  private readonly client: VibeClient;
  private readonly ice: IceServerCache;
  private readonly logger: CallSessionOptions["logger"];
  /** Mesh connections, by participant id. */
  private readonly peers = new Map<string, CallPeer>();
  /** The other members, in the order they joined, as the room state lists them. */
  private others: CallMember[] = [];
  private transport: CallTransport = "mesh";
  private sfu: SfuLink | null = null;
  private sfuConnecting = false;
  private sfuFailed = false;
  private sfuRetryAt = 0;
  private readonly createE2eeWorker: (() => Worker) | undefined;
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
  private photosAllowed: boolean;
  private readonly takeCameraPhoto: (camera: MediaStreamTrack) => Promise<CallPhoto>;
  private reducer: NoiseReducer | null = null;
  /** Outgoing microphone updates run one at a time (they wait for the reducer to start). */
  private micUpdates: Promise<void> = Promise.resolve();
  private previewStream = new MediaStream();
  private meter: AudioLevelMeter | null = null;
  private readonly loudAt = new Map<string, number>();
  private speakingKey = "";
  private sessionIdValue: string | null = null;
  private rejoining = false;
  private rejoinAttempt = 0;
  private rejoinGeneration = 0;
  private retryTimer: ReturnType<typeof setTimeout> | null = null;
  private readonly network = new CallNetwork();
  private readonly sharePressure: CallSessionOptions["sharePressure"];
  private sharing = false;
  private lastShareCheck = 0;
  private sfuPaused = false;
  private codecOrder: Awaited<ReturnType<typeof rankCodecsForHardware>> = [];
  private stopped = false;
  private timers: Array<ReturnType<typeof setInterval>> = [];

  constructor(options: CallSessionOptions) {
    this.client = options.client;
    this.network.mode = options.mode ?? "auto";
    this.sharePressure = options.sharePressure;
    this.ice = new IceServerCache(options.client);
    this.logger = options.logger;
    this.micTrack = options.stream.getAudioTracks()[0] ?? null;
    this.outgoingMic = this.micTrack;
    this.cameraTrack = options.stream.getVideoTracks()[0] ?? null;
    if (this.network.mode === "audio") {
      this.cameraTrack?.stop();
      this.cameraTrack = null;
    }
    this.noiseReducerAssets = options.noiseReducerAssets ?? null;
    this.noiseReduction = (options.noiseReduction ?? false) && this.canReduceNoise();
    this.photosAllowed = options.allowPhotos ?? true;
    this.takeCameraPhoto = options.capturePhoto ?? capturePhoto;
    this.createE2eeWorker = options.createE2eeWorker;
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
    // Probe in parallel with joining. Never delay media or renegotiate a working call.
    void rankCodecsForHardware(
      {
        id: "720p30",
        label: "camera",
        width: 1280,
        height: 720,
        frameRate: 30,
        maxBitrateKbps: 1500,
      },
      true,
    )
      .then((order) => {
        this.codecOrder = order;
      })
      .catch(() => undefined);
    this.iceServers = await this.ice.get();
    // Signals can arrive between the server adding us and the join acknowledgement: keep them.
    const early: IncomingSignal[] = [];
    this.offs.push(
      onSignals(this.client, (signal) => {
        if (this.sessionIdValue) this.onSignal(signal);
        else early.push(signal);
      }),
    );
    this.offs.push(
      this.client.onServer("call:quality", (message) => {
        if (message.sessionId !== this.sessionIdValue || message.from.client !== "web") return;
        const member = this.network.members.get(message.from.participantId);
        if (!member) return;
        member.remote = message;
        this.refreshQuality();
      }),
    );
    this.offs.push(this.client.on("room", (room) => this.onRoom(room)));
    this.offs.push(
      this.client.on("status", (status) => {
        if (status === "reconnecting") this.rejoining = true;
      }),
    );
    this.offs.push(this.client.on("resumed", () => void this.rejoin()));
    if (typeof window !== "undefined") {
      const online = () => {
        if (!this.client.socket.connected || this.rejoining) return;
        for (const entry of this.peers.values()) {
          if (entry.state === "reconnecting" || entry.state === "failed") entry.peer?.restartIce();
        }
      };
      window.addEventListener("online", online);
      this.offs.push(() => window.removeEventListener("online", online));
    }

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
    this.timers.push(setInterval(() => void this.sampleNetwork(), 1_000));
    this.timers.push(setInterval(() => this.sampleLevels(), LEVEL_SAMPLE_MS));
    this.timers.push(setInterval(() => void this.refreshIceServers(), 60_000));
    this.resetMeter();
    this.onRoom(this.client.room);
    early.splice(0).forEach((signal) => this.onSignal(signal));
    this.emitMedia();
    this.events.emit("transport", this.transport);
    return call;
  }

  /** Leave the call. `notify` tells the server (false when the server already removed us). */
  async stop(reason: CallEndReason = "left", notify = true): Promise<void> {
    if (this.stopped) return;
    this.stopped = true;
    if (this.retryTimer) clearTimeout(this.retryTimer);
    this.timers.splice(0).forEach((timer) => clearInterval(timer));
    this.offs.splice(0).forEach((off) => off());
    for (const entry of this.peers.values()) this.teardown(entry);
    this.peers.clear();
    this.closeSfu();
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

  /** Temporarily reducing traffic never changes camera consent. Audio only releases it. */
  async setMode(mode: CallMode): Promise<void> {
    this.network.mode = mode;
    if (mode === "audio") await this.setCamera(null);
    this.refreshQuality();
  }

  setLayout(limits: ReadonlyMap<string, number>): void {
    for (const [id, member] of this.network.members) member.layout = limits.get(id) ?? PAUSED;
    this.refreshQuality();
  }

  /** Turn the camera on with a track, switch cameras, or turn it off with null (stops it). */
  async setCamera(track: MediaStreamTrack | null): Promise<void> {
    if (this.stopped || (track && this.network.mode === "audio")) {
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

  /**
   * Asks a member's browser for a photo from their camera, sent straight back to this one
   * (snap.ts). Peer to peer only: unavailable while LiveKit carries the member.
   */
  takePhoto(participantId: string): Promise<CallPhoto> {
    const entry = this.peers.get(participantId);
    if (this.stopped || !entry?.snap || entry.state !== "connected")
      return Promise.reject(new SnapError("unavailable"));
    return entry.snap.request();
  }

  /** Whether the others may take photos of this member. Tells everyone connected at once. */
  setPhotosAllowed(allowed: boolean): void {
    if (this.photosAllowed === allowed) return;
    this.photosAllowed = allowed;
    for (const entry of this.peers.values()) entry.snap?.hello();
  }

  /** One entry per other member, through whichever transport carries them right now. */
  peerInfo(): CallPeerInfo[] {
    return this.others.map((member) => this.peerView(member.participantId));
  }

  /** The transport the call runs on. */
  get currentTransport(): CallTransport {
    return this.transport;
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
    this.others = room.call.members.filter((m) => m.participantId !== me);
    if (room.call.transport !== this.transport) {
      this.transport = room.call.transport;
      this.events.emit("transport", this.transport);
    }
    const wanted = new Set(this.others.map((m) => m.participantId));
    this.network.sync(wanted);
    const before = this.peers.size;
    for (const [id, entry] of this.peers) {
      if (!wanted.has(id)) {
        this.teardown(entry);
        this.peers.delete(id);
      }
    }
    for (const id of this.loudAt.keys()) {
      if (id !== me && !wanted.has(id)) this.loudAt.delete(id);
    }
    if (this.transport === "mesh") {
      for (const member of this.others) {
        if (!this.peers.has(member.participantId)) this.addPeer(member.participantId);
      }
    } else {
      // On LiveKit, no new mesh connections: the existing ones carry on until LiveKit carries
      // the same people (see retire()).
      void this.ensureSfu();
    }
    this.retire();
    if (this.peers.size !== before) this.applyVideoEncodings();
    this.refreshQuality();
    this.emitPeers();
  }

  // -------------------------------------------------------------------------
  // Transports
  // -------------------------------------------------------------------------

  /** The mesh connection to a member is up. */
  private meshReady(participantId: string): boolean {
    const entry = this.peers.get(participantId);
    if (entry?.state !== "connected") return false;
    return !this.sfu || this.mediaReady(participantId, entry.stream);
  }

  private mediaReady(id: string, stream: MediaStream | null): boolean {
    const member = this.others.find((m) => m.participantId === id);
    const live = (track: MediaStreamTrack) => track.readyState === "live" && !track.muted;
    if (member?.audio) return !!stream?.getAudioTracks().some(live);
    if (!member?.video || this.network.diagnostics(id, this.transport).receiveLevel === PAUSED)
      return true;
    return !!stream?.getVideoTracks().some(live);
  }

  /**
   * LiveKit carries a member: connected, with their tracks subscribed. Someone who sends
   * nothing (microphone and camera off) is carried as soon as they are in the LiveKit room.
   */
  private sfuReady(participantId: string): boolean {
    const remote = this.sfu?.state === "connected" ? this.sfu.remote(participantId) : null;
    if (!remote || !this.sfu?.voicePublished) return false;
    return this.mediaReady(participantId, remote.stream);
  }

  private routeOf(participantId: string): CallTransport {
    return pickCallRoute(this.transport, {
      mesh: this.meshReady(participantId),
      livekit: this.sfuReady(participantId),
    });
  }

  private peerView(participantId: string): CallPeerInfo {
    const mesh = this.peers.get(participantId);
    // Photos need the peer-to-peer connection, whichever transport carries the media.
    const photos = mesh?.state === "connected" && mesh.snap?.available === true;
    const meshView: CallPeerInfo | null = mesh
      ? { participantId, state: mesh.state, stream: mesh.stream, via: "mesh", photos }
      : null;
    const sfuView: CallPeerInfo | null =
      this.sfu || this.transport === "livekit"
        ? {
            participantId,
            state: this.sfuPeerState(participantId),
            stream: this.sfu?.remote(participantId)?.stream ?? null,
            via: "livekit",
            photos,
          }
        : null;
    const view = this.routeOf(participantId) === "mesh" ? meshView : sfuView;
    return (
      view ??
      meshView ??
      sfuView ?? { participantId, state: "connecting", stream: null, via: this.transport, photos }
    );
  }

  private sfuPeerState(participantId: string): CallPeerState {
    const sfu = this.sfu;
    if (!sfu || sfu.state === "closed") return this.sfuFailed ? "failed" : "connecting";
    if (sfu.state === "reconnecting") return "reconnecting";
    if (sfu.state === "connecting") return this.sfuFailed ? "reconnecting" : "connecting";
    return sfu.remote(participantId) ? "connected" : "connecting";
  }

  /**
   * Make before break: on LiveKit, each mesh connection closes once LiveKit carries that member;
   * back on the mesh, the LiveKit room is left once every member is connected peer to peer.
   * A member the new transport cannot reach keeps the old one.
   */
  private retire(): void {
    if (this.stopped) return;
    if (this.transport === "livekit") {
      let closed = false;
      for (const [id, entry] of this.peers) {
        if (!this.sfuReady(id)) continue;
        this.teardown(entry);
        this.peers.delete(id);
        closed = true;
      }
      if (closed) this.applyVideoEncodings();
    } else if (this.sfu && this.others.every((m) => this.meshReady(m.participantId))) {
      this.closeSfu();
    }
  }

  /** Connects to the call's LiveKit room, unless connected, connecting or waiting to retry. */
  private async ensureSfu(): Promise<void> {
    if (this.stopped || this.transport !== "livekit" || this.sfu || this.sfuConnecting) return;
    if (Date.now() < this.sfuRetryAt || !this.client.socket.connected) return;
    this.sfuConnecting = true;
    const sessionId = this.sessionIdValue;
    const link: SfuLink = new SfuLink({
      createE2eeWorker: this.createE2eeWorker,
      logger: this.logger,
      onChange: () => {
        if (this.sfu !== link) return;
        this.retire();
        this.emitPeers();
      },
      onClosed: (error) => {
        if (this.sfu === link) this.sfuLost(error);
      },
    });
    try {
      const access = await this.client.request("call:livekit:token", {});
      if (this.stopped || sessionId !== this.sessionIdValue) {
        link.close();
        return;
      }
      this.sfu = link;
      for (const [id] of this.network.members)
        link.setVideoLimit(id, this.network.diagnostics(id, "livekit").receiveLevel);
      void link.update(this.sfuMedia());
      await link.connect(access);
      if (this.sfu === link) this.sfuFailed = false;
    } catch (error) {
      link.close();
      if (this.sfu === link || this.sfu === null) this.sfuLost(error);
    } finally {
      this.sfuConnecting = false;
    }
    this.retire();
    this.emitPeers();
  }

  /** The LiveKit connection failed or dropped: try again shortly (from checkHealth). */
  private sfuLost(error: unknown): void {
    this.closeSfu();
    if (this.stopped || this.transport !== "livekit") return;
    this.sfuRetryAt = Date.now() + SFU_RETRY_MS;
    // The call just moved back to the mesh and we have not heard yet: nothing is wrong.
    if (error instanceof AppError && error.code === "LIVEKIT_UNAVAILABLE") return;
    this.sfuFailed = true;
    this.logger?.warn("[vibe] could not connect to the call server", error);
    this.events.emit("sfuError", error);
    this.emitPeers();
  }

  private closeSfu(): void {
    this.sfu?.close();
    this.sfu = null;
    this.network.publisher = new MediaPath();
    for (const member of this.network.members.values()) member.sfu = new MediaPath();
    this.sfuPaused = false;
    this.sfuFailed = false;
  }

  private sfuMedia(): SfuLocalMedia {
    return {
      microphone: this.outgoingMic,
      microphoneEnabled: this.flags().audio,
      camera: this.cameraTrack,
      cameraEnabled: !this.sfuPaused,
    };
  }

  private syncSfu(): Promise<void> {
    return this.sfu?.update(this.sfuMedia()) ?? Promise.resolve();
  }

  /** After a socket reconnect: reclaim our seat (or join again) and repair broken connections. */
  private async rejoin(): Promise<void> {
    if (this.stopped || !this.sessionIdValue) return;
    if (this.retryTimer) clearTimeout(this.retryTimer);
    this.retryTimer = null;
    this.rejoining = true;
    const generation = ++this.rejoinGeneration;
    try {
      const call = await this.client.request("call:join", this.flags());
      if (this.stopped || generation !== this.rejoinGeneration) return;
      if (call.sessionId !== this.sessionIdValue) {
        // The old call ended while we were away; this is a new one.
        for (const entry of this.peers.values()) this.teardown(entry);
        this.peers.clear();
        this.closeSfu();
        this.sessionIdValue = call.sessionId;
      }
      this.rejoining = false;
      this.rejoinAttempt = 0;
      for (const member of this.network.members.values()) member.lastSent = "";
      this.onRoom(this.client.room);
      if (this.transport === "mesh") {
        for (const entry of this.peers.values()) {
          if (!entry.offerer && entry.state !== "connected") this.requestConnection(entry);
        }
      }
    } catch (error) {
      if (this.stopped || generation !== this.rejoinGeneration) return;
      if (
        error instanceof AppError &&
        ["DISCONNECTED", "TIMEOUT", "RATE_LIMITED", "INTERNAL_ERROR"].includes(error.code)
      ) {
        // A lost acknowledgement does not mean our seat or working media is gone.
        const wait = Math.min(5_000, 500 * 2 ** this.rejoinAttempt++);
        this.retryTimer = setTimeout(() => {
          if (this.client.socket.connected) void this.rejoin();
        }, wait);
        return;
      }
      this.logger?.warn("[vibe] could not rejoin the call", error);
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
      snap: null,
      state: "connecting",
      lastProgressAt: Date.now(),
      parameters: Promise.resolve(),
      applied: "",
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
      sendEncodings: [this.videoEncoding(entry)],
    });
    // Opened before the first offer, so the offer carries it: the answering side accepts it.
    this.attachSnap(entry, peer, peer.pc.createDataChannel(SNAP_CHANNEL));
    this.preferCodecs(entry);
  }

  private createPeer(entry: CallPeer, connectionId: string, polite: boolean): PeerSession {
    const sessionId = this.sessionIdValue!;
    this.network.members.get(entry.participantId)!.mesh = new MediaPath();
    entry.applied = "";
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
    if (polite) {
      // The offering side opens the photo channel (connect()); nothing else is accepted.
      peer.pc.addEventListener("datachannel", ({ channel }) => {
        if (entry.peer !== peer || channel.label !== SNAP_CHANNEL || entry.snap) channel.close();
        else this.attachSnap(entry, peer, channel);
      });
    }
    entry.peer = peer;
    return peer;
  }

  private attachSnap(entry: CallPeer, peer: PeerSession, channel: RTCDataChannel): void {
    entry.snap = new SnapLink(channel, {
      allowed: () => this.photosAllowed,
      capture: () => this.capturePhoto(),
      onSnapped: () => this.events.emit("photoTaken", entry.participantId),
      onChange: () => {
        if (entry.peer === peer) this.emitPeers();
      },
      logger: this.logger,
    });
  }

  /** A photo from the camera, for another member who asked; null while the camera is off. */
  private async capturePhoto(): Promise<CallPhoto | null> {
    const track = this.cameraTrack;
    return track?.readyState === "live" ? this.takeCameraPhoto(track) : null;
  }

  /** Answering side: send our tracks on the transceivers the offer created. */
  private async attachLocalTracks(entry: CallPeer, pc: RTCPeerConnection): Promise<void> {
    for (const transceiver of pc.getTransceivers()) {
      const kind = transceiver.receiver.track.kind;
      if (kind === "audio" && !entry.audio) entry.audio = transceiver;
      else if (kind === "video" && !entry.video) entry.video = transceiver;
    }
    this.preferCodecs(entry);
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
        this.logger?.warn("[vibe] could not attach a call track", error);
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
        // The other side has no connection matching ours (it reloaded or gave up): start fresh,
        // unless the call is moving to LiveKit, where this connection is on its way out anyway.
        if (!signal.disconnect && this.transport === "mesh") this.connect(entry);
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
        entry.applied = "";
        void this.applySenderParameters(entry);
        // Back on the mesh, this may be the last member LiveKit was still needed for.
        if (this.transport === "mesh") queueMicrotask(() => this.retire());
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
    if (this.transport === "livekit") void this.ensureSfu();
    if (this.sfu && this.peers.size) {
      this.retire();
      this.emitPeers();
    }
    const now = Date.now();
    let changed = false;
    for (const entry of this.peers.values()) {
      if (entry.state === "connected") {
        entry.lastProgressAt = now;
        continue;
      }
      // On LiveKit the remaining mesh connections are on their way out: never rebuilt.
      if (this.transport !== "mesh") continue;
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
    const snap = entry.snap;
    entry.snap = null;
    entry.peer?.close();
    entry.peer = null;
    entry.connectionId = null;
    entry.audio = null;
    entry.video = null;
    entry.stream = null;
    // Photos in progress fail now, not when the channel gets round to closing.
    snap?.close();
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
    void this.syncSfu();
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
    this.logger?.warn("[vibe] background noise reduction is unavailable", error);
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
    await Promise.all([
      ...[...this.peers.values()].map(async (entry) => {
        const transceiver = kind === "audio" ? entry.audio : entry.video;
        try {
          await transceiver?.sender.replaceTrack(track);
        } catch (error) {
          this.logger?.warn("[vibe] could not replace a call track", error);
        }
      }),
      // LiveKit publishes copies; done before the caller stops or retires the old track.
      this.syncSfu(),
    ]);
  }

  private preferCodecs(entry: CallPeer) {
    // Only change the browser's order for new, constrained paths.
    if (entry.video && this.network.diagnostics(entry.participantId, "mesh").sendLevel >= 2)
      applyCodecPreferences(entry.video, this.codecOrder);
  }

  private videoEncoding(entry: CallPeer) {
    const height = this.cameraTrack?.getSettings().height ?? null;
    const base = callVideoEncoding(Math.max(1, this.peers.size), height);
    const level = this.network.diagnostics(entry.participantId, "mesh").sendLevel;
    const limit = cameraLimit(level, height);
    return {
      active: limit.active,
      maxBitrate: Math.min(base.maxBitrate, limit.maxBitrate),
      maxFramerate: Math.min(base.maxFramerate, limit.maxFramerate),
      scaleResolutionDownBy: Math.max(base.scaleResolutionDownBy, limit.scaleResolutionDownBy),
    };
  }

  private async sampleNetwork() {
    const reads: Promise<void>[] = [];
    const { mode, publisher } = this.network;
    for (const [id, entry] of this.peers) {
      if (entry.state !== "connected" || !entry.peer) continue;
      const pc = entry.peer.pc;
      const member = this.network.members.get(id)!;
      // Either end can lift a camera limit. Both judge the larger picture.
      const { sendLevel, receiveLevel } = member.limits(mode, "mesh", publisher);
      reads.push(
        member.mesh.sample(async () => [await pc.getStats()], undefined, {
          up: sendLevel,
          down: receiveLevel,
        }),
      );
    }
    const sfu = this.sfu;
    if (sfu?.state === "connected") {
      reads.push(publisher.sample(() => sfu.stats(), "outbound"));
      for (const [id, member] of this.network.members) {
        const down = member.limits(mode, "livekit", publisher).receiveLevel;
        reads.push(member.sfu.sample(() => sfu.stats(id), "inbound", { down }));
      }
    }
    await Promise.all(reads);
    if (this.stopped) return;
    this.refreshQuality();
    void this.coordinateShare();
  }

  private async coordinateShare() {
    const screen = this.client.room?.screen;
    if (!this.sharePressure || this.sharing) return;
    if (!screen?.sessionId || screen.presenterId !== this.client.participantId) {
      for (const member of this.network.members.values()) member.share = 0;
      return;
    }
    if (Date.now() - this.lastShareCheck < 1800) return;
    this.lastShareCheck = Date.now();
    this.sharing = true;
    try {
      const result = await this.sharePressure(
        screen.sessionId,
        this.network.sharePressure(this.transport),
      ).catch(() => null);
      if (this.stopped || this.client.room?.screen.sessionId !== screen.sessionId) return;
      for (const [id, member] of this.network.members) {
        const viewer = result?.viewers.find((v) => v.participantId === id);
        member.share = Math.max(result?.uplink ?? 0, viewer?.level ?? 0);
      }
      this.refreshQuality();
    } finally {
      this.sharing = false;
    }
  }

  private refreshQuality() {
    if (this.stopped || !this.sessionIdValue) return;
    const now = Date.now();
    const diagnostics: CallDiagnostics[] = [];
    const { mode, publisher } = this.network;
    // Muted rather than unpublished: subscribers keep their subscription, and the
    // camera's reports keep arriving for the decision to resume.
    const pause = publisher.up.level === PAUSED;
    if (this.sfu && this.sfuPaused !== pause) {
      this.sfuPaused = pause;
      void this.syncSfu();
    }
    for (const [id, member] of this.network.members) {
      const route = this.routeOf(id);
      const { hint, ...stats } = member.limits(mode, route, publisher);
      diagnostics.push({ participantId: id, ...stats });
      const entry = this.peers.get(id);
      if (entry?.state === "connected") {
        this.applySenderParameters(entry);
        tuneVoiceBuffer(entry.audio?.receiver, member.mesh.down);
      }
      if (this.sfu) {
        this.sfu.setVideoLimit(id, member.limits(mode, "livekit", publisher).receiveLevel);
        tuneVoiceBuffer(this.sfu.audioReceiver(id), member.sfu.down);
      }
      const key = JSON.stringify(hint);
      const refreshMs = hint.sendNetwork || hint.receiveNetwork ? 3000 : 10000;
      if (
        !this.rejoining &&
        this.client.socket.connected &&
        (member.lastSent !== key || now - member.lastSentAt >= refreshMs)
      ) {
        member.lastSent = key;
        member.lastSentAt = now;
        void this.client
          .request("call:quality", {
            sessionId: this.sessionIdValue,
            to: { participantId: id, client: "web" },
            ...hint,
          })
          .catch(() => {
            if (member.lastSent === key) member.lastSent = "";
          });
      }
    }
    this.events.emit("network", diagnostics);
  }

  private applyVideoEncodings(): void {
    for (const entry of this.peers.values()) {
      if (entry.state === "connected") void this.applySenderParameters(entry);
    }
  }

  private applySenderParameters(entry: CallPeer) {
    const video = this.videoEncoding(entry);
    const member = this.network.members.get(entry.participantId)!;
    // A small or hidden tile must never reduce the microphone bitrate.
    const voice = Math.max(
      member.mesh.up.level,
      member.remote.congestion,
      this.network.mode === "saver" ? 2 : 0,
    );
    const key = JSON.stringify([video, voice]);
    if (entry.applied === key) return;
    entry.applied = key;
    const peer = entry.peer;
    entry.parameters = entry.parameters.then(async () => {
      if (entry.peer !== peer || entry.applied !== key || entry.state !== "connected") return;
      const changes = [];
      if (entry.audio) changes.push(applyVoicePriority(entry.audio.sender, voice));
      if (entry.video) changes.push(applyCallVideoEncoding(entry.video.sender, video));
      for (const result of await Promise.allSettled(changes)) {
        if (result.status === "rejected") {
          this.logger?.debug("[vibe] could not apply call encoder settings", result.reason);
          if (entry.peer === peer && entry.applied === key) entry.applied = "";
        }
      }
    });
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
      this.logger?.debug("[vibe] no microphone level meter", error);
    }
  }

  private sampleLevels(): void {
    const now = Date.now();
    const me = this.client.participantId;
    if (me && this.meter && this.flags().audio && this.meter.level() >= SPEAKING_LEVEL) {
      this.loudAt.set(me, now);
    }
    for (const member of this.others) {
      const id = member.participantId;
      let level: number;
      if (this.routeOf(id) === "livekit") {
        level = this.sfu?.audioLevel(id) ?? 0;
      } else {
        const entry = this.peers.get(id);
        if (entry?.state !== "connected" || !entry.audio) continue;
        const [source] = entry.audio.receiver.getSynchronizationSources?.() ?? [];
        level = source?.audioLevel ?? 0;
      }
      if (level >= SPEAKING_LEVEL) this.loudAt.set(id, now);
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
