import { SerialQueue } from "@vibe/shared/playback";
import { enableOpusStereo, enableOpusVoice } from "./sdp";

export type SignalMessage =
  | { type: "description"; description: RTCSessionDescriptionInit }
  | { type: "candidate"; candidate: RTCIceCandidateInit | null }
  /** Ask the remote (offering) side to restart ICE / renegotiate. */
  | { type: "restart" };

export interface PeerSessionOptions {
  /** Polite peers yield on offer collisions (perfect negotiation). */
  polite: boolean;
  iceServers: RTCIceServer[];
  signal: (message: SignalMessage) => void;
  onTrack?: (event: RTCTrackEvent) => void;
  onStateChange?: (state: RTCPeerConnectionState) => void;
  /**
   * Runs after a remote offer is applied and before the answer is created: the answering side
   * can attach its own tracks to the offered transceivers here, so the answer already sends them.
   */
  beforeAnswer?: (pc: RTCPeerConnection) => void | Promise<void>;
  /**
   * Ask the remote side for stereo, high-bitrate Opus (shared media audio). Default true; calls
   * turn it off, because voice needs neither.
   */
  opusStereo?: boolean;
  /** Max automatic ICE restarts before giving up. */
  maxRestarts?: number;
  /** How long "disconnected" may last before an ICE restart. */
  disconnectedTimeoutMs?: number;
  logger?: Pick<Console, "debug" | "warn">;
}

/**
 * One RTCPeerConnection implementing the WebRTC "perfect negotiation" pattern:
 * - negotiationneeded → offer (guarded by makingOffer)
 * - offer collisions: the impolite peer ignores the incoming offer, the polite peer rolls back
 * - ICE candidates received before the remote description are queued
 * - signaling messages are processed strictly in order
 * - automatic ICE restart on failure (the impolite/offering side restarts; the polite side asks)
 */
export class PeerSession {
  readonly pc: RTCPeerConnection;
  private readonly options: PeerSessionOptions;
  private readonly queue = new SerialQueue();
  private makingOffer = false;
  private ignoreOffer = false;
  private isSettingRemoteAnswerPending = false;
  private renegotiationPending = false;
  private pendingCandidates: RTCIceCandidateInit[] = [];
  private restarts = 0;
  private lastRestart = -Infinity;
  private disconnectedTimer: ReturnType<typeof setTimeout> | null = null;
  private closed = false;

  constructor(options: PeerSessionOptions) {
    this.options = options;
    this.pc = new RTCPeerConnection({
      iceServers: options.iceServers,
      bundlePolicy: "max-bundle",
      rtcpMuxPolicy: "require",
    });

    this.pc.onnegotiationneeded = () => void this.negotiate();
    this.pc.onicecandidate = ({ candidate }) => {
      if (this.closed) return;
      this.options.signal({ type: "candidate", candidate: candidate ? candidate.toJSON() : null });
    };
    this.pc.ontrack = (event) => this.options.onTrack?.(event);
    this.pc.onconnectionstatechange = () => this.handleConnectionState();
    this.pc.onsignalingstatechange = () => this.flushRenegotiation();
    this.pc.oniceconnectionstatechange = () => {
      if (this.pc.iceConnectionState === "failed") this.recover();
    };
  }

  get polite(): boolean {
    return this.options.polite;
  }

  get state(): RTCPeerConnectionState {
    return this.pc.connectionState;
  }

  /** Handle a signaling message from the remote peer. */
  handleSignal(message: SignalMessage): Promise<void> {
    return this.queue.run(async () => {
      if (this.closed) return;
      try {
        switch (message.type) {
          case "description":
            await this.handleDescription(message.description);
            break;
          case "candidate":
            await this.handleCandidate(message.candidate);
            break;
          case "restart":
            this.restartIce();
            break;
        }
      } catch (error) {
        this.options.logger?.warn("[vibe] signaling error", error);
      }
    });
  }

  /** Restart ICE (offering side) or ask the remote side to do it. */
  restartIce(): void {
    if (this.closed || Date.now() - this.lastRestart < 1_000) return;
    this.lastRestart = Date.now();
    if (this.options.polite) {
      this.options.signal({ type: "restart" });
    } else {
      this.pc.restartIce();
    }
  }

  /**
   * Send a fresh offer without restarting ICE, e.g. after `setCodecPreferences()`, which does
   * not fire `negotiationneeded` by itself. Unlike an ICE restart, this keeps the transport
   * and its bandwidth estimate. Waits for an in-flight negotiation to finish first.
   */
  renegotiate(): void {
    if (this.closed) return;
    if (this.options.polite) {
      // Only the offering side can renegotiate; ask it to.
      this.options.signal({ type: "restart" });
      return;
    }
    this.renegotiationPending = true;
    this.flushRenegotiation();
  }

  /** Update ICE servers (e.g. refreshed TURN credentials) for future gathering. */
  setIceServers(iceServers: RTCIceServer[]): void {
    try {
      this.pc.setConfiguration({ ...this.pc.getConfiguration(), iceServers });
    } catch {
      // Configuration changes can fail on closed connections.
    }
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    if (this.disconnectedTimer) clearTimeout(this.disconnectedTimer);
    this.pc.onnegotiationneeded = null;
    this.pc.onicecandidate = null;
    this.pc.ontrack = null;
    this.pc.onconnectionstatechange = null;
    this.pc.onsignalingstatechange = null;
    this.pc.oniceconnectionstatechange = null;
    for (const transceiver of this.pc.getTransceivers()) {
      try {
        transceiver.stop();
      } catch {
        // Already stopped.
      }
    }
    this.pc.close();
    this.options.onStateChange?.("closed");
  }

  private localDescription(description: RTCSessionDescription): RTCSessionDescriptionInit {
    const payload = description.toJSON();
    if (this.options.opusStereo === false && payload.sdp)
      payload.sdp = enableOpusVoice(payload.sdp);
    return payload;
  }

  private async negotiate(): Promise<void> {
    if (this.closed) return;
    try {
      this.makingOffer = true;
      const offer = await this.pc.createOffer();
      if (this.pc.signalingState !== "stable") return;
      await this.pc.setLocalDescription(offer);
      if (this.pc.localDescription) {
        this.options.signal({
          type: "description",
          description: this.localDescription(this.pc.localDescription),
        });
      }
    } catch (error) {
      this.options.logger?.warn("[vibe] negotiation failed", error);
    } finally {
      this.makingOffer = false;
      this.flushRenegotiation();
    }
  }

  private flushRenegotiation(): void {
    if (!this.renegotiationPending || this.closed) return;
    if (this.makingOffer || this.pc.signalingState !== "stable") return;
    this.renegotiationPending = false;
    void this.negotiate();
  }

  private async handleDescription(description: RTCSessionDescriptionInit): Promise<void> {
    const readyForOffer =
      !this.makingOffer &&
      (this.pc.signalingState === "stable" || this.isSettingRemoteAnswerPending);
    const offerCollision = description.type === "offer" && !readyForOffer;
    this.ignoreOffer = !this.options.polite && offerCollision;
    if (this.ignoreOffer) return;

    this.isSettingRemoteAnswerPending = description.type === "answer";
    await this.pc.setRemoteDescription(description); // Polite peers roll back implicitly.
    this.isSettingRemoteAnswerPending = false;
    await this.flushCandidates();

    if (description.type === "offer") {
      await this.options.beforeAnswer?.(this.pc);
      const answer = await this.pc.createAnswer();
      if (answer.sdp && this.options.opusStereo !== false)
        answer.sdp = enableOpusStereo(answer.sdp);
      await this.pc.setLocalDescription(answer);
      if (this.pc.localDescription) {
        this.options.signal({
          type: "description",
          description: this.localDescription(this.pc.localDescription),
        });
      }
    }
  }

  private async handleCandidate(candidate: RTCIceCandidateInit | null): Promise<void> {
    if (!candidate || !candidate.candidate) return; // End-of-candidates needs no action.
    if (!this.pc.remoteDescription) {
      this.pendingCandidates.push(candidate);
      return;
    }
    try {
      await this.pc.addIceCandidate(candidate);
    } catch (error) {
      if (!this.ignoreOffer) throw error;
    }
  }

  private async flushCandidates(): Promise<void> {
    const queued = this.pendingCandidates;
    this.pendingCandidates = [];
    for (const candidate of queued) {
      try {
        await this.pc.addIceCandidate(candidate);
      } catch (error) {
        this.options.logger?.debug("[vibe] dropped stale ICE candidate", error);
      }
    }
  }

  private handleConnectionState(): void {
    const state = this.pc.connectionState;
    this.options.onStateChange?.(state);
    if (state === "connected") {
      this.restarts = 0;
      this.lastRestart = -Infinity;
      if (this.disconnectedTimer) clearTimeout(this.disconnectedTimer);
      this.disconnectedTimer = null;
    } else if (state === "disconnected") {
      if (this.disconnectedTimer) clearTimeout(this.disconnectedTimer);
      this.disconnectedTimer = setTimeout(() => {
        if (this.pc.connectionState === "disconnected") this.recover();
      }, this.options.disconnectedTimeoutMs ?? 4_000);
    } else if (state === "failed") {
      this.recover();
    }
  }

  private recover(): void {
    if (this.closed) return;
    if (this.restarts >= (this.options.maxRestarts ?? 5) || Date.now() - this.lastRestart < 1000)
      return;
    this.restarts += 1;
    this.restartIce();
  }
}
