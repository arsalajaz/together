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
  /** New time frozen since the preceding report. */
  frozenMs: number | null;
  codec: string | null;
  /** Outbound only: why the encoder is limiting quality (cpu, bandwidth, …). */
  qualityLimitationReason: string | null;
}

export interface AudioStats {
  /** Portion of the last interval the receiver had to synthesize in place of speech. Excludes
   * comfort noise during silence where the browser reports it (`silentConcealedSamples`). */
  concealedPercent: number | null;
  bufferMs: number | null;
  bitrateKbps: number | null;
  /** Inbound: measured over at least {@link MIN_AUDIO_LOSS_PACKETS} packets, so it can be
   * null for a few seconds of silence. Outbound: the receiver's latest report. */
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
  /** Inbound audio: the cumulative counts where the open loss window began. */
  lossWindow: { packets: number; lost: number };
  samples: number | null;
  concealed: number | null;
  silent: number | null;
  delay: number | null;
  emitted: number | null;
  frozen: number | null;
}

const num = (v: unknown): number | null => (typeof v === "number" && Number.isFinite(v) ? v : null);
const str = (v: unknown): string | null => (typeof v === "string" ? v : null);

function delta(current: number | null, previous?: number | null): number | null {
  return current !== null && previous != null && current >= previous ? current - previous : null;
}

/** Opus DTX sends about five packets a second during silence, where a single lost packet would
 * read as 17–25% loss. Inbound audio loss is reported once a window holds this many packets:
 * about half a second of speech. */
export const MIN_AUDIO_LOSS_PACKETS = 25;

/** Parses one getStats() report into UI-friendly numbers, using the previous sample for rates. */
export class StatsParser {
  private prev = new Map<string, Counters>();
  private feedback = new Map<string, number>();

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
    const remoteLossPercent: Record<string, number> = {};
    const remoteJitter: Record<string, number> = {};
    let selectedPair: string | null = null;
    let totalVideoKbps: number | null = null;

    // Remote-inbound reports carry loss/RTT as seen by the receiver, for outbound streams.
    for (const entry of byId.values()) {
      if (entry.type === "transport")
        selectedPair = str(entry.selectedCandidatePairId) ?? selectedPair;
      if (entry.type === "remote-inbound-rtp" && direction === "outbound") {
        // RTCP may report less often than we poll. Never count one loss burst repeatedly.
        if (this.feedback.get(entry.id) === entry.timestamp) continue;
        this.feedback.set(entry.id, entry.timestamp);
        const kind = str(entry.kind) ?? "video";
        const fraction = num(entry.fractionLost);
        if (fraction !== null)
          remoteLossPercent[kind] = Math.max(remoteLossPercent[kind] ?? 0, fraction * 100);
        const jitter = num(entry.jitter);
        if (jitter !== null) remoteJitter[kind] = jitter;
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
        let packetLossPercent: number | null = null;
        let lossWindow = { packets, lost };
        if (direction === "inbound" && previous && kind === "audio") {
          // Keep the window open until it holds enough packets. A restarted stream starts over.
          const from = previous.lossWindow;
          const restarted = packets < from.packets;
          const counted = packets - from.packets + (lost - from.lost);
          if (!restarted && counted < MIN_AUDIO_LOSS_PACKETS) lossWindow = from;
          else if (!restarted)
            packetLossPercent = Math.max(0, ((lost - from.lost) / counted) * 100);
        } else if (direction === "inbound" && previous) {
          const dLost = lost - previous.lost;
          const dPackets = packets - previous.packets;
          packetLossPercent =
            dPackets + dLost > 0 ? Math.max(0, (dLost / (dPackets + dLost)) * 100) : 0;
        } else if (direction === "outbound") {
          packetLossPercent = remoteLossPercent[kind ?? "video"] ?? null;
        }
        const counters: Counters = {
          timestamp: entry.timestamp,
          bytes,
          packets,
          lost,
          lossWindow,
          samples: num(entry.totalSamplesReceived),
          concealed: num(entry.concealedSamples),
          silent: num(entry.silentConcealedSamples),
          delay: num(entry.jitterBufferDelay),
          emitted: num(entry.jitterBufferEmittedCount),
          frozen: num(entry.totalFreezesDuration),
        };
        this.prev.set(entry.id, counters);
        const seconds = previous ? (entry.timestamp - previous.timestamp) / 1000 : 0;
        const bitrateKbps =
          previous && seconds > 0
            ? Math.max(0, ((bytes - previous.bytes) * 8) / seconds / 1000)
            : null;
        const codecEntry = typeof entry.codecId === "string" ? byId.get(entry.codecId) : undefined;
        const codec = codecEntry ? (str(codecEntry.mimeType)?.split("/")[1] ?? null) : null;
        const jitter = num(entry.jitter) ?? remoteJitter[kind ?? ""] ?? null;

        if (kind === "video") {
          // Multiple simulcast layers may be present. Report the largest active layer and
          // aggregate the actual traffic without adding independent bandwidth estimates.
          if (bitrateKbps !== null) totalVideoKbps = (totalVideoKbps ?? 0) + bitrateKbps;
          if (
            entry.active === false ||
            (video && (video.height ?? 0) > (num(entry.frameHeight) ?? 0) && video.bitrateKbps)
          )
            continue;
          const frozen = delta(counters.frozen, previous?.frozen);
          video = {
            width: num(entry.frameWidth),
            height: num(entry.frameHeight),
            fps: num(entry.framesPerSecond),
            bitrateKbps,
            packetLossPercent,
            jitterMs: jitter === null ? null : jitter * 1000,
            framesDropped: num(entry.framesDropped),
            frozenMs: frozen === null ? null : frozen * 1000,
            codec,
            qualityLimitationReason: str(entry.qualityLimitationReason),
          };
        } else if (kind === "audio") {
          const samples = delta(counters.samples, previous?.samples);
          const concealed = delta(counters.concealed, previous?.concealed);
          // Comfort noise during silence, such as after a lost DTX packet, is not lost speech.
          // Browsers that don't report silent samples keep counting all concealment.
          const silent = delta(counters.silent, previous?.silent) ?? 0;
          const speech = concealed === null ? null : Math.max(0, concealed - silent);
          const emitted = delta(counters.emitted, previous?.emitted);
          const delay = delta(counters.delay, previous?.delay);
          audio = {
            concealedPercent:
              samples && speech !== null ? Math.min(100, (100 * speech) / samples) : null,
            bufferMs: emitted && delay !== null ? (1000 * delay) / emitted : null,
            bitrateKbps,
            packetLossPercent,
            jitterMs: jitter === null ? null : jitter * 1000,
            codec,
          };
        }
      } else if (
        entry.type === "candidate-pair" &&
        (selectedPair
          ? entry.id === selectedPair
          : entry.nominated === true || entry.selected === true) &&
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

    if (video) video.bitrateKbps = totalVideoKbps;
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
    this.feedback.clear();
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
