import type { IceServersResponse, PeerAddress } from "@together/shared";
import type { TogetherClient } from "@together/socket-client";
import type { SignalMessage } from "./peer-session";

/**
 * Signaling shared by screen sharing and calls. Both use the `webrtc:*` events; a message's
 * `sessionId` says which session it belongs to, and its `connectionId` which peer connection.
 */
export interface IncomingSignal {
  sessionId: string;
  connectionId: string;
  from: PeerAddress;
  message: SignalMessage;
  /** Only for "disconnect": the remote closed its side. */
  disconnect?: boolean;
}

/** Subscribes to every WebRTC signaling event of a client, normalised to SignalMessage. */
export function onSignals(
  client: TogetherClient,
  handler: (signal: IncomingSignal) => void,
): () => void {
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
export function sendSignal(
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
export class IceServerCache {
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
