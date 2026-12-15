import { createHmac, randomBytes } from "node:crypto";
import type { LiveKitAccess } from "@vibe/shared";
import type { LiveKitConfig } from "../config/env";

/**
 * How long a LiveKit access token can be used to connect. Clients connect right after asking for
 * one, LiveKit refreshes the token of a connected client itself, and a client that has to start
 * over asks Vibe again. Kept short so that someone who left the call cannot reuse an old token to
 * get back in.
 */
export const LIVEKIT_TOKEN_TTL_SECONDS = 2 * 60;

/** LiveKit's video grant (the subset Vibe uses). */
export interface LiveKitVideoGrant {
  room: string;
  roomJoin?: boolean;
  roomAdmin?: boolean;
  canPublish?: boolean;
  canSubscribe?: boolean;
  canPublishData?: boolean;
  canPublishSources?: Array<"camera" | "microphone" | "screen_share" | "screen_share_audio">;
  canUpdateOwnMetadata?: boolean;
}

function base64url(input: string | Buffer): string {
  return Buffer.from(input).toString("base64url");
}

/**
 * A LiveKit access token: a JWT signed with HS256 by the API secret, the format LiveKit's server
 * SDKs produce (`iss` is the API key, `sub` the participant identity, grants under `video`).
 */
export function createLiveKitToken(input: {
  apiKey: string;
  apiSecret: string;
  grant: LiveKitVideoGrant;
  identity?: string;
  ttlSeconds: number;
  nowMs: number;
}): string {
  const header = { alg: "HS256", typ: "JWT" };
  const now = Math.floor(input.nowMs / 1000);
  const claims: Record<string, unknown> = {
    iss: input.apiKey,
    nbf: 0,
    exp: now + input.ttlSeconds,
    video: input.grant,
  };
  if (input.identity) {
    claims.sub = input.identity;
    claims.jti = input.identity;
  }
  const body = `${base64url(JSON.stringify(header))}.${base64url(JSON.stringify(claims))}`;
  const signature = createHmac("sha256", input.apiSecret).update(body).digest("base64url");
  return `${body}.${signature}`;
}

/** The LiveKit room of a Vibe call. Named after the call's session id, never the room id. */
export function liveKitRoomName(callSessionId: string): string {
  return `vibe-call-${callSessionId}`;
}

/** A random key for one call's end-to-end encryption (256 bits). */
export function generateE2eeKey(): string {
  return randomBytes(32).toString("base64url");
}

/** What the room service needs from LiveKit. Tests substitute a fake. */
export interface LiveKitGateway {
  /** Credentials for one participant to join one call's LiveKit room. */
  access(input: {
    callSessionId: string;
    participantId: string;
    e2eeKey: string | null;
    nowMs: number;
  }): LiveKitAccess;
  /** Whether calls use end-to-end encryption (the room service then keeps a key per call). */
  readonly e2ee: boolean;
  /**
   * Disconnects a participant from a call's LiveKit room, e.g. when they leave the call or the
   * room. Best effort: failures are logged, never thrown.
   */
  removeParticipant(callSessionId: string, participantId: string): void;
}

export interface LiveKitLogger {
  warn(obj: object, msg?: string): void;
}

/** The real gateway: signs tokens locally, and calls LiveKit's RoomService API to remove people. */
export class LiveKitClient implements LiveKitGateway {
  readonly e2ee: boolean;

  constructor(
    private readonly config: LiveKitConfig,
    private readonly logger?: LiveKitLogger,
    private readonly fetchImpl: typeof fetch = fetch,
  ) {
    this.e2ee = config.e2ee;
  }

  access(input: {
    callSessionId: string;
    participantId: string;
    e2eeKey: string | null;
    nowMs: number;
  }): LiveKitAccess {
    const token = createLiveKitToken({
      apiKey: this.config.apiKey,
      apiSecret: this.config.apiSecret,
      identity: input.participantId,
      ttlSeconds: LIVEKIT_TOKEN_TTL_SECONDS,
      nowMs: input.nowMs,
      // Only what a call member needs: their microphone and camera, and everyone else's.
      grant: {
        room: liveKitRoomName(input.callSessionId),
        roomJoin: true,
        canPublish: true,
        canSubscribe: true,
        canPublishData: false,
        canPublishSources: ["camera", "microphone"],
        canUpdateOwnMetadata: false,
      },
    });
    return { url: this.config.url, token, e2eeKey: input.e2eeKey };
  }

  removeParticipant(callSessionId: string, participantId: string): void {
    const room = liveKitRoomName(callSessionId);
    const token = createLiveKitToken({
      apiKey: this.config.apiKey,
      apiSecret: this.config.apiSecret,
      ttlSeconds: 60,
      nowMs: Date.now(),
      grant: { room, roomAdmin: true },
    });
    const endpoint = new URL(
      "/twirp/livekit.RoomService/RemoveParticipant",
      httpOrigin(this.config.url),
    );
    void this.fetchImpl(endpoint, {
      method: "POST",
      headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
      body: JSON.stringify({ room, identity: participantId }),
      signal: AbortSignal.timeout(5_000),
    })
      .then(async (response) => {
        // 404: they had already left, or the room is gone. Either way they're out.
        if (!response.ok && response.status !== 404) {
          this.logger?.warn({ status: response.status }, "LiveKit did not remove a call member");
        }
        await response.body?.cancel();
      })
      .catch((error: unknown) => {
        this.logger?.warn(
          { err: error instanceof Error ? error.message : String(error) },
          "could not reach LiveKit to remove a call member",
        );
      });
  }
}

/** wss://host → https://host (LiveKit serves its API on the same host as its WebSocket). */
export function httpOrigin(liveKitUrl: string): string {
  const url = new URL(liveKitUrl);
  url.protocol = url.protocol === "ws:" ? "http:" : "https:";
  return url.origin;
}
