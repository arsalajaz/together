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

  async sample(
    read: () => Promise<(RTCStatsReport | undefined)[]>,
    direction?: "inbound" | "outbound",
  ) {
    if (this.pending) return;
    this.pending = true;
    try {
      const reports = await read();
      const entries = reports.flatMap((report) => (report ? [...report.values()] : []));
      if (!entries.length) return;
      if (direction !== "outbound")
        this.down.observe(this.parser.parse(entries, "inbound", "connected"));
      if (direction !== "inbound")
        this.up.observe(this.parser.parse(entries, "outbound", "connected"));
    } catch {
      // Older browsers or a retiring transport may not provide statistics.
    } finally {
      this.pending = false;
    }
  }
}

type Hint = Pick<CallQualityMessage, "send" | "receive" | "congestion">;

export class MemberNetwork {
  mesh = new MediaPath();
  sfu = new MediaPath();
  layout = 0;
  remote: Hint = { send: 0, receive: 0, congestion: 0 };
  share = 0;
  lastSent = "";
  lastSentAt = 0;

  limits(mode: CallMode, route: CallTransport, publisher: MediaPath) {
    const up = route === "mesh" ? this.mesh.up : publisher.up;
    const down = route === "mesh" ? this.mesh.down : this.sfu.down;
    const preference = modeLimit(mode);
    // No feedback loop: never echo remote or layout limits back as congestion.
    const hint: Hint = {
      send: Math.max(preference, up.level, this.share),
      receive: Math.max(preference, this.layout, down.level),
      congestion: down.level,
    };
    return {
      hint,
      inbound: down.latest,
      outbound: up.latest,
      sendLevel: Math.max(hint.send, this.remote.receive),
      receiveLevel: Math.max(hint.receive, this.remote.send),
      congestion: Math.max(up.level, down.level, this.remote.congestion, this.share),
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
      uplink: route === "livekit" ? this.publisher.up.level : 0,
      viewers: Array.from(this.members, ([participantId, member]) => ({
        participantId,
        level: Math.max(member.remote.congestion, route === "mesh" ? member.mesh.up.level : 0),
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
      ? down.level >= PAUSED - 1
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
