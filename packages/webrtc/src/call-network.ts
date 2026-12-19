import type { CallQualityMessage, CallTransport } from "@vibe/shared";
import {
  LinkQuality,
  modeLimit,
  PAUSED,
  type CallMode,
  type CallDiagnostics,
  type SharePressure,
} from "./call-quality";
import { StatsParser } from "./stats";

/** One sample per connection, shared by the inbound and outbound parsers. */
export class MediaPath {
  readonly up = new LinkQuality();
  readonly down = new LinkQuality();
  private readonly parser = new StatsParser();
  private pending = false;

  /** `ceilings` are the camera limits in force in each direction, from every source. */
  async sample(
    read: () => Promise<(RTCStatsReport | undefined)[]>,
    direction?: "inbound" | "outbound",
    ceilings: { up?: number; down?: number } = {},
  ) {
    if (this.pending) return;
    this.pending = true;
    try {
      const reports = await read();
      const entries = reports.flatMap((report) => (report ? [...report.values()] : []));
      if (!entries.length) return;
      if (direction !== "outbound")
        this.down.observe(this.parser.parse(entries, "inbound", "connected"), ceilings.down);
      if (direction !== "inbound")
        this.up.observe(this.parser.parse(entries, "outbound", "connected"), ceilings.up);
    } catch {
      // Older browsers or a retiring transport may not provide statistics.
    } finally {
      this.pending = false;
    }
  }
}

type Hint = Omit<CallQualityMessage, "from" | "sessionId">;

const legacyLevel = (level: number) => (level === PAUSED ? 5 : Math.min(4, level));
const localLevel = (level: number, network: number | undefined, expired: boolean) => {
  if (network !== undefined) return expired ? 4 : network;
  return level === 5 ? PAUSED : level;
};

export class MemberNetwork {
  mesh = new MediaPath();
  sfu = new MediaPath();
  private visibleLevel = 0;
  private hiddenSince: number | null = null;

  set layout(level: number) {
    if (level === PAUSED) this.hiddenSince ??= Date.now();
    else {
      this.hiddenSince = null;
      this.visibleLevel = level;
    }
  }

  get layout() {
    // Layout changes and moving a tile into a pop-out can briefly remove the
    // old element before the replacement becomes visible.
    return this.hiddenSince !== null && Date.now() - this.hiddenSince >= 1500
      ? PAUSED
      : this.visibleLevel;
  }
  private received: Hint = { send: 0, receive: 0, congestion: 0 };
  private receivedAt = 0;

  set remote(hint: Hint) {
    this.received = hint;
    this.receivedAt = Date.now();
  }

  get remote() {
    const hint = this.received;
    // Only short-lived network limits expire. Respect Audio only and hidden
    // tiles even during signaling interruptions.
    const expired = Date.now() - this.receivedAt >= 8000;
    return {
      send: localLevel(hint.send, hint.sendNetwork, expired),
      receive: localLevel(hint.receive, hint.receiveNetwork, expired),
      congestion: localLevel(hint.congestion, hint.receiveNetwork, expired),
    };
  }
  share = 0;
  lastSent = "";
  lastSentAt = 0;

  limits(mode: CallMode, route: CallTransport, publisher: MediaPath) {
    const up = route === "mesh" ? this.mesh.up : publisher.up;
    const down = route === "mesh" ? this.mesh.down : this.sfu.down;
    const preference = modeLimit(mode);
    // No feedback loop: never echo remote or layout limits back as congestion.
    const send = Math.max(preference, up.level, this.share);
    const receive = Math.max(preference, this.layout, down.level);
    const hint: Hint = {
      send: legacyLevel(send),
      receive: legacyLevel(receive),
      congestion: legacyLevel(down.level),
      ...(send >= 5 && preference !== PAUSED && { sendNetwork: send }),
      ...(receive >= 5 &&
        preference !== PAUSED &&
        this.layout !== PAUSED && { receiveNetwork: receive }),
    };
    const remote = this.remote;
    return {
      hint,
      inbound: down.latest,
      outbound: up.latest,
      sendLevel: Math.max(send, remote.receive),
      receiveLevel: Math.max(receive, remote.send),
      congestion: Math.max(up.level, down.level, remote.congestion, this.share),
    };
  }
}

export class CallNetwork {
  readonly members = new Map<string, MemberNetwork>();
  publisher = new MediaPath();
  mode: CallMode = "auto";

  sync(ids: Set<string>) {
    for (const id of this.members.keys()) if (!ids.has(id)) this.members.delete(id);
    for (const id of ids) if (!this.members.has(id)) this.members.set(id, new MemberNetwork());
  }

  diagnostics(participantId: string, route: CallTransport): CallDiagnostics {
    const { hint: _hint, ...stats } = this.members
      .get(participantId)!
      .limits(this.mode, route, this.publisher);
    return { participantId, ...stats };
  }

  sharePressure(route: CallTransport): SharePressure {
    return {
      uplink: route === "livekit" ? Math.min(5, this.publisher.up.level) : 0,
      viewers: Array.from(this.members, ([participantId, member]) => ({
        participantId,
        level: Math.min(
          5,
          Math.max(member.remote.congestion, route === "mesh" ? member.mesh.up.level : 0),
        ),
      })),
    };
  }
}

/** Leave the browser's adaptive buffer alone on healthy paths. Only request extra
 * playout time for late audio, and release it again when the path recovers. */
export function tuneVoiceBuffer(receiver: RTCRtpReceiver | undefined, down: LinkQuality) {
  if (!receiver || !("jitterBufferTarget" in receiver)) return;
  const audio = down.latest?.audio;
  const jitter = audio?.jitterMs ?? 0;
  const late = (audio?.concealedPercent ?? 0) >= 2 && jitter >= 25;
  const target =
    down.level >= 2 && late
      ? down.level >= 4
        ? 100
        : 70
      : down.level === 0
        ? null
        : receiver.jitterBufferTarget;
  try {
    if (receiver.jitterBufferTarget !== target) receiver.jitterBufferTarget = target;
  } catch {
    // Optional hint. WebRTC still manages its own jitter buffer.
  }
}
