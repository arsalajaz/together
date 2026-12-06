export type ConnectionQuality =
  "excellent" | "good" | "fair" | "poor" | "reconnecting" | "disconnected";
export type ConnectionType = "direct" | "relay" | "unknown";

export interface VideoStats {
  width: number | null;
  height: number | null;
  fps: number | null;
  bitrateKbps: number | null;
  packetLossPercent: number | null;
  jitterMs: number | null;
  framesDropped: number | null;
  codec: string | null;
  /** Outbound only: why the encoder is limiting quality (cpu, bandwidth, …). */
  qualityLimitationReason: string | null;
}

export interface AudioStats {
  bitrateKbps: number | null;
  packetLossPercent: number | null;
  jitterMs: number | null;
  codec: string | null;
}

export interface StreamStats {
  timestamp: number;
  direction: "inbound" | "outbound";
  video: VideoStats | null;
  audio: AudioStats | null;
  rttMs: number | null;
  availableOutgoingKbps: number | null;
  connectionType: ConnectionType;
  /** Candidate types only (host/srflx/prflx/relay); addresses are never exposed. */
  localCandidateType: string | null;
  remoteCandidateType: string | null;
  transportProtocol: string | null;
  connectionState: RTCPeerConnectionState;
  quality: ConnectionQuality;
}

/** Minimal stats entry shape (RTCStats objects are plain records). */
type StatsEntry = Record<string, unknown> & { id: string; type: string; timestamp: number };

interface Counters {
  timestamp: number;
  bytes: number;
  packets: number;
  lost: number;
}

const num = (v: unknown): number | null => (typeof v === "number" && Number.isFinite(v) ? v : null);
const str = (v: unknown): string | null => (typeof v === "string" ? v : null);

/** Parses one getStats() report into UI-friendly numbers, using the previous sample for rates. */
export class StatsParser {
  private prev = new Map<string, Counters>();

  parse(
    entries: Iterable<StatsEntry>,
    direction: "inbound" | "outbound",
    connectionState: RTCPeerConnectionState,
    targetFps?: number,
  ): StreamStats {
    const byId = new Map<string, StatsEntry>();
    for (const entry of entries) byId.set(entry.id, entry);
    const rtpType = direction === "inbound" ? "inbound-rtp" : "outbound-rtp";

    let video: VideoStats | null = null;
    let audio: AudioStats | null = null;
    let rttMs: number | null = null;
    let availableOutgoingKbps: number | null = null;
    let localCandidateType: string | null = null;
    let remoteCandidateType: string | null = null;
    let transportProtocol: string | null = null;
    let timestamp = 0;
    let remoteLossPercent: Record<string, number | null> = {};

    // Remote-inbound reports carry loss/RTT as seen by the receiver, for outbound streams.
    for (const entry of byId.values()) {
      if (entry.type === "remote-inbound-rtp") {
        const kind = str(entry.kind) ?? "video";
        const fraction = num(entry.fractionLost);
        remoteLossPercent = {
          ...remoteLossPercent,
          [kind]: fraction === null ? null : fraction * 100,
        };
        const rtt = num(entry.roundTripTime);
        if (rtt !== null && rttMs === null) rttMs = rtt * 1000;
      }
    }

    for (const entry of byId.values()) {
      timestamp = Math.max(timestamp, entry.timestamp);
      if (entry.type === rtpType) {
        const kind = str(entry.kind);
        const bytes = num(direction === "inbound" ? entry.bytesReceived : entry.bytesSent) ?? 0;
        const packets =
          num(direction === "inbound" ? entry.packetsReceived : entry.packetsSent) ?? 0;
        const lost = num(entry.packetsLost) ?? 0;
        const previous = this.prev.get(entry.id);
        this.prev.set(entry.id, { timestamp: entry.timestamp, bytes, packets, lost });
        const seconds = previous ? (entry.timestamp - previous.timestamp) / 1000 : 0;
        const bitrateKbps =
          previous && seconds > 0
            ? Math.max(0, ((bytes - previous.bytes) * 8) / seconds / 1000)
            : null;
        let packetLossPercent: number | null = null;
        if (direction === "inbound" && previous) {
          const dLost = lost - previous.lost;
          const dPackets = packets - previous.packets;
          packetLossPercent =
            dPackets + dLost > 0 ? Math.max(0, (dLost / (dPackets + dLost)) * 100) : 0;
        } else if (direction === "outbound") {
          packetLossPercent = remoteLossPercent[kind ?? "video"] ?? null;
        }
        const codecEntry = typeof entry.codecId === "string" ? byId.get(entry.codecId) : undefined;
        const codec = codecEntry ? (str(codecEntry.mimeType)?.split("/")[1] ?? null) : null;
        const jitter = num(entry.jitter);

        if (kind === "video") {
          video = {
            width: num(entry.frameWidth),
            height: num(entry.frameHeight),
            fps: num(entry.framesPerSecond),
            bitrateKbps,
            packetLossPercent,
            jitterMs: jitter === null ? null : jitter * 1000,
            framesDropped: num(entry.framesDropped),
            codec,
            qualityLimitationReason: str(entry.qualityLimitationReason),
          };
        } else if (kind === "audio") {
          audio = {
            bitrateKbps,
            packetLossPercent,
            jitterMs: jitter === null ? null : jitter * 1000,
            codec,
          };
        }
      } else if (
        entry.type === "candidate-pair" &&
        (entry.nominated === true || entry.selected === true) &&
        entry.state === "succeeded"
      ) {
        const rtt = num(entry.currentRoundTripTime);
        if (rtt !== null) rttMs = rtt * 1000;
        const available = num(entry.availableOutgoingBitrate);
        if (available !== null) availableOutgoingKbps = available / 1000;
        const local =
          typeof entry.localCandidateId === "string" ? byId.get(entry.localCandidateId) : undefined;
        const remote =
          typeof entry.remoteCandidateId === "string"
            ? byId.get(entry.remoteCandidateId)
            : undefined;
        localCandidateType = str(local?.candidateType);
        remoteCandidateType = str(remote?.candidateType);
        transportProtocol = str(local?.protocol);
      }
    }

    const connectionType: ConnectionType =
      localCandidateType === null && remoteCandidateType === null
        ? "unknown"
        : localCandidateType === "relay" || remoteCandidateType === "relay"
          ? "relay"
          : "direct";

    const lossValues = [video?.packetLossPercent, audio?.packetLossPercent].filter(
      (v): v is number => typeof v === "number",
    );
    const quality = classifyConnection({
      connectionState,
      rttMs,
      packetLossPercent: lossValues.length > 0 ? Math.max(...lossValues) : null,
      fps: video?.fps ?? null,
      targetFps: targetFps ?? null,
    });

    return {
      timestamp,
      direction,
      video,
      audio,
      rttMs,
      availableOutgoingKbps,
      connectionType,
      localCandidateType,
      remoteCandidateType,
      transportProtocol,
      connectionState,
      quality,
    };
  }

  reset(): void {
    this.prev.clear();
  }
}

export interface ClassificationInput {
  connectionState: RTCPeerConnectionState;
  rttMs: number | null;
  packetLossPercent: number | null;
  fps: number | null;
  targetFps: number | null;
}

const LEVELS: ConnectionQuality[] = ["excellent", "good", "fair", "poor"];

/** Simplified connection indicator shown by default. */
export function classifyConnection(input: ClassificationInput): ConnectionQuality {
  switch (input.connectionState) {
    case "failed":
    case "closed":
      return "disconnected";
    case "disconnected":
    case "connecting":
    case "new":
      return "reconnecting";
    default:
      break;
  }
  const rtt = input.rttMs ?? 0;
  const loss = input.packetLossPercent ?? 0;
  let level = 0;
  if (loss > 1 || rtt > 120) level = 1;
  if (loss > 3 || rtt > 250) level = 2;
  if (loss > 8 || rtt > 400) level = 3;
  if (input.fps !== null && input.targetFps && input.fps > 0 && input.fps < input.targetFps * 0.5) {
    level = Math.min(3, level + 1);
  }
  return LEVELS[level]!;
}

/** Polls getStats() on a peer connection at a fixed interval. */
export class StatsCollector {
  private readonly parser = new StatsParser();
  private timer: ReturnType<typeof setInterval> | null = null;
  private latest: StreamStats | null = null;

  constructor(
    private readonly pc: RTCPeerConnection,
    private readonly direction: "inbound" | "outbound",
    private readonly onStats: (stats: StreamStats) => void,
    private readonly options: { intervalMs?: number; targetFps?: () => number | undefined } = {},
  ) {}

  start(): void {
    if (this.timer) return;
    this.timer = setInterval(() => void this.collect(), this.options.intervalMs ?? 1_000);
  }

  stop(): void {
    if (this.timer) clearInterval(this.timer);
    this.timer = null;
    this.parser.reset();
  }

  get stats(): StreamStats | null {
    return this.latest;
  }

  private async collect(): Promise<void> {
    if (this.pc.connectionState === "closed") return;
    try {
      const report = await this.pc.getStats();
      const entries: StatsEntry[] = [];
      report.forEach((value: StatsEntry) => entries.push(value));
      this.latest = this.parser.parse(
        entries,
        this.direction,
        this.pc.connectionState,
        this.options.targetFps?.(),
      );
      this.onStats(this.latest);
    } catch {
      // The connection may have closed between ticks.
    }
  }
}
