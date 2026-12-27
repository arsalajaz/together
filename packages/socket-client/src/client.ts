import {
  AppError,
  ClockSync,
  PROTOCOL_VERSION,
  SOCKET_PATH,
  type Ack,
  type AckResult,
  type AppErrorShape,
  type ClientKind,
  type ClientToServerEvents,
  type ErrorCode,
  type HandshakeAuth,
  type PlaybackState,
  type RoomPreview,
  type RoomState,
  type ServerToClientEvents,
  type SessionGrant,
} from "@vibe/shared";
import { io, type Socket } from "socket.io-client";
import { TypedEmitter } from "./emitter";

export type ConnectionStatus =
  "idle" | "connecting" | "connected" | "reconnecting" | "disconnected";

export interface StoredSession {
  roomId: string;
  participantId: string;
  sessionToken: string;
  sessionExpiresAt: number;
}

export interface VibeClientOptions {
  url: string;
  client: ClientKind;
  /** Transports; the extension uses websocket only. */
  transports?: Array<"websocket" | "polling">;
  ackTimeoutMs?: number;
  clockPingIntervalMs?: number;
}

type ClientEvents = {
  status: ConnectionStatus;
  room: RoomState | null;
  session: StoredSession | null;
  /** The session can no longer be resumed (room expired, removed, invalid token). */
  "session-lost": AppErrorShape;
  /** A resume after reconnect succeeded. */
  resumed: SessionGrant;
};

type EventName = keyof ClientToServerEvents;
type PayloadOf<E extends EventName> = Parameters<ClientToServerEvents[E]>[0];
type AckDataOf<E extends EventName> =
  Parameters<ClientToServerEvents[E]>[1] extends Ack<infer T> ? T : never;

export type VibeSocket = Socket<ServerToClientEvents, ClientToServerEvents>;

const SESSION_LOST_CODES: ReadonlySet<ErrorCode> = new Set([
  // Another tab/window took over this participant's connection: never fight it automatically.
  "SESSION_ACTIVE",
  "SESSION_INVALID",
  "SESSION_EXPIRED",
  "ROOM_NOT_FOUND",
  "REMOVED_FROM_ROOM",
  "UNAUTHORIZED",
]);

/**
 * Typed Socket.IO client shared by the web app and the extension. Handles acknowledgement
 * timeouts, clock synchronisation, session refresh and automatic session resume.
 */
export class VibeClient {
  readonly socket: VibeSocket;
  readonly clock = new ClockSync();
  readonly clientKind: ClientKind;

  private readonly events = new TypedEmitter<ClientEvents>();
  private readonly ackTimeoutMs: number;
  private readonly clockPingIntervalMs: number;
  private statusValue: ConnectionStatus = "idle";
  private roomValue: RoomState | null = null;
  private sessionValue: StoredSession | null = null;
  private clockTimer: ReturnType<typeof setInterval> | null = null;
  private refreshTimer: ReturnType<typeof setTimeout> | null = null;
  private resuming: Promise<void> | null = null;
  private everConnected = false;
  private closed = false;

  constructor(options: VibeClientOptions) {
    this.clientKind = options.client;
    this.ackTimeoutMs = options.ackTimeoutMs ?? 8_000;
    this.clockPingIntervalMs = options.clockPingIntervalMs ?? 15_000;
    const auth: HandshakeAuth = { protocolVersion: PROTOCOL_VERSION };
    this.socket = io(options.url, {
      path: SOCKET_PATH,
      // Request `/socket.io?…`, not `/socket.io/?…`: the web app proxies this path to the server
      // on its own origin, and Next.js would answer the trailing slash with a redirect, which a
      // WebSocket upgrade cannot follow.
      addTrailingSlash: false,
      autoConnect: false,
      transports: options.transports ?? ["websocket", "polling"],
      withCredentials: false,
      reconnection: true,
      reconnectionDelay: 500,
      reconnectionDelayMax: 5_000,
      randomizationFactor: 0.5,
      auth,
    });
    this.bindSocket();
  }

  // -------------------------------------------------------------------------
  // State accessors
  // -------------------------------------------------------------------------

  get status(): ConnectionStatus {
    return this.statusValue;
  }

  get room(): RoomState | null {
    return this.roomValue;
  }

  get session(): StoredSession | null {
    return this.sessionValue;
  }

  get participantId(): string | null {
    return this.sessionValue?.participantId ?? null;
  }

  serverNow(): number {
    return this.clock.serverNow();
  }

  on<K extends keyof ClientEvents>(
    event: K,
    handler: (payload: ClientEvents[K]) => void,
  ): () => void {
    return this.events.on(event, handler);
  }

  /** Subscribe to a raw server event. Returns an unsubscribe function. */
  onServer<K extends keyof ServerToClientEvents>(
    event: K,
    handler: ServerToClientEvents[K],
  ): () => void {
    // Socket.IO's typed overloads cannot express a generic event key; the cast is safe
    // because K constrains handler to that event's signature.
    const socket = this.socket as unknown as {
      on(event: string, handler: (...args: never[]) => void): void;
      off(event: string, handler: (...args: never[]) => void): void;
    };
    socket.on(event, handler as (...args: never[]) => void);
    return () => socket.off(event, handler as (...args: never[]) => void);
  }

  // -------------------------------------------------------------------------
  // Connection lifecycle
  // -------------------------------------------------------------------------

  connect(): void {
    this.closed = false;
    if (this.socket.connected || this.socket.active) return;
    this.setStatus("connecting");
    this.socket.connect();
  }

  /** Disconnect without leaving the room (the session can be resumed later). */
  disconnect(): void {
    this.closed = true;
    this.stopTimers();
    this.socket.disconnect();
    this.setStatus("disconnected");
  }

  async waitForConnection(timeoutMs = 10_000): Promise<void> {
    if (this.socket.connected) return;
    this.connect();
    await new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => {
        cleanup();
        reject(new AppError("TIMEOUT", "Could not reach the Vibe server."));
      }, timeoutMs);
      const onConnect = () => {
        cleanup();
        resolve();
      };
      const cleanup = () => {
        clearTimeout(timer);
        this.socket.off("connect", onConnect);
      };
      this.socket.on("connect", onConnect);
    });
  }

  // -------------------------------------------------------------------------
  // Requests
  // -------------------------------------------------------------------------

  /** Emit an event and await its acknowledgement. Throws AppError on failure. */
  async request<E extends EventName>(
    event: E,
    payload: PayloadOf<E>,
    timeoutMs = this.ackTimeoutMs,
  ): Promise<AckDataOf<E>> {
    if (!this.socket.connected) throw new AppError("DISCONNECTED");
    // Typed emitWithAck cannot be called with a generic event key; payloads are typed by
    // the signature of this method and validated by the server.
    const emitter = this.socket.timeout(timeoutMs) as unknown as {
      emitWithAck(event: string, payload: unknown): Promise<AckResult<AckDataOf<E>>>;
    };
    let result: AckResult<AckDataOf<E>>;
    try {
      result = await emitter.emitWithAck(event, payload);
    } catch {
      throw new AppError("TIMEOUT");
    }
    if (!result || typeof result !== "object" || !("ok" in result)) {
      throw new AppError("INTERNAL_ERROR", "Malformed server response.");
    }
    if (!result.ok) throw new AppError(result.error.code, result.error.message);
    return result.data;
  }

  /** A look at a room before joining it: whose it is, whether there is space, what's on. */
  async previewRoom(roomId: string): Promise<RoomPreview> {
    await this.waitForConnection();
    return this.request("room:preview", { roomId });
  }

  async createRoom(displayName: string): Promise<SessionGrant> {
    await this.waitForConnection();
    const grant = await this.request("room:create", { displayName, client: this.clientKind });
    this.adoptGrant(grant);
    return grant;
  }

  async joinRoom(roomId: string, displayName: string): Promise<SessionGrant> {
    await this.waitForConnection();
    const grant = await this.request("room:join", { roomId, displayName, client: this.clientKind });
    this.adoptGrant(grant);
    return grant;
  }

  /** Resume an existing participant session (after reload, or from another client). */
  async resumeRoom(roomId: string, sessionToken: string, exclusive = false): Promise<SessionGrant> {
    await this.waitForConnection();
    const grant = await this.request("room:resume", {
      roomId,
      sessionToken,
      client: this.clientKind,
      exclusive,
    });
    this.adoptGrant(grant);
    return grant;
  }

  /** The extension: take part as whoever made this code in the Vibe app. */
  async pair(code: string): Promise<SessionGrant> {
    await this.waitForConnection();
    const grant = await this.request("pairing:redeem", { code });
    this.adoptGrant(grant);
    return grant;
  }

  /** A paired extension: stop acting for that person, who stays in the room. */
  async unpair(): Promise<void> {
    try {
      if (this.socket.connected && this.sessionValue) await this.request("pairing:end", {});
    } finally {
      this.clearSession();
    }
  }

  /** Permanently leave the room. */
  async leaveRoom(): Promise<void> {
    try {
      if (this.socket.connected && this.sessionValue) await this.request("room:leave", {});
    } finally {
      this.clearSession();
    }
  }

  /** Forget the local session without notifying the server. */
  clearSession(): void {
    this.sessionValue = null;
    this.roomValue = null;
    if (this.refreshTimer) clearTimeout(this.refreshTimer);
    this.refreshTimer = null;
    this.events.emit("session", null);
    this.events.emit("room", null);
  }

  // -------------------------------------------------------------------------
  // Internals
  // -------------------------------------------------------------------------

  private bindSocket(): void {
    this.socket.on("connect", () => {
      this.everConnected = true;
      this.setStatus("connected");
      this.startClockSync();
      if (this.sessionValue) void this.resumeAfterReconnect();
    });

    this.socket.on("disconnect", (reason) => {
      this.stopClockSync();
      // The server only disconnects us deliberately (evicted, removed, room closed): do not retry.
      if (this.closed || reason === "io client disconnect" || reason === "io server disconnect") {
        this.setStatus("disconnected");
      } else {
        this.setStatus("reconnecting");
      }
    });

    this.socket.on("connect_error", () => {
      this.setStatus(this.everConnected || this.sessionValue ? "reconnecting" : "connecting");
    });

    this.socket.on("room:state", (state) => {
      if (this.sessionValue && state.id !== this.sessionValue.roomId) return;
      this.roomValue = state;
      this.events.emit("room", state);
    });

    this.socket.on("netflix:state", ({ state }) => this.patchPlayback(state));
    this.socket.on("netflix:sync:response", ({ state }) => this.patchPlayback(state));

    this.socket.on("screen:state", ({ screen }) => {
      if (!this.roomValue) return;
      this.roomValue = { ...this.roomValue, screen };
      this.events.emit("room", this.roomValue);
    });

    this.socket.on("call:state", ({ call }) => {
      if (!this.roomValue) return;
      this.roomValue = { ...this.roomValue, call };
      this.events.emit("room", this.roomValue);
    });

    this.socket.on("participant:ready", ({ participantId, playback }) => {
      if (!this.roomValue) return;
      this.roomValue = {
        ...this.roomValue,
        participants: this.roomValue.participants.map((p) =>
          p.id === participantId ? { ...p, playback } : p,
        ),
      };
      this.events.emit("room", this.roomValue);
    });

    this.socket.on("room:error", (error) => {
      if (SESSION_LOST_CODES.has(error.code)) {
        this.clearSession();
        this.events.emit("session-lost", error);
      }
    });
  }

  private patchPlayback(state: PlaybackState): void {
    if (!this.roomValue || state.revision < this.roomValue.playback.revision) return;
    this.roomValue = { ...this.roomValue, playback: state };
    this.events.emit("room", this.roomValue);
  }

  private async resumeAfterReconnect(): Promise<void> {
    if (this.resuming) return this.resuming;
    const session = this.sessionValue;
    if (!session) return;
    this.resuming = (async () => {
      try {
        const grant = await this.request("room:resume", {
          roomId: session.roomId,
          sessionToken: session.sessionToken,
          client: this.clientKind,
          exclusive: false,
        });
        this.adoptGrant(grant);
        this.events.emit("resumed", grant);
      } catch (error) {
        const code: ErrorCode = error instanceof AppError ? error.code : "INTERNAL_ERROR";
        if (SESSION_LOST_CODES.has(code)) {
          const message = error instanceof Error ? error.message : String(error);
          this.clearSession();
          this.events.emit("session-lost", { code, message });
        } else if (this.socket.connected) {
          // Transient failure (timeout, rate limit): retry shortly.
          setTimeout(() => {
            if (this.socket.connected && this.sessionValue) void this.resumeAfterReconnect();
          }, 2_000);
        }
      } finally {
        this.resuming = null;
      }
    })();
    return this.resuming;
  }

  private adoptGrant(grant: SessionGrant): void {
    this.sessionValue = {
      roomId: grant.roomId,
      participantId: grant.participantId,
      sessionToken: grant.sessionToken,
      sessionExpiresAt: grant.sessionExpiresAt,
    };
    this.roomValue = grant.state;
    this.events.emit("session", this.sessionValue);
    this.events.emit("room", grant.state);
    this.scheduleRefresh();
  }

  private scheduleRefresh(): void {
    if (this.refreshTimer) clearTimeout(this.refreshTimer);
    const session = this.sessionValue;
    if (!session) return;
    const remaining = session.sessionExpiresAt - Date.now();
    // Refresh at one third of the remaining lifetime (min 30 s, max 30 min).
    const delay = Math.min(Math.max(remaining / 3, 30_000), 30 * 60_000);
    this.refreshTimer = setTimeout(() => void this.refreshSession(), delay);
  }

  private async refreshSession(): Promise<void> {
    if (!this.sessionValue) return;
    try {
      const refreshed = await this.request("session:refresh", {});
      if (!this.sessionValue) return;
      this.sessionValue = { ...this.sessionValue, ...refreshed };
      this.events.emit("session", this.sessionValue);
    } catch {
      // Retried on the next schedule; resume after reconnect also issues a fresh token.
    }
    this.scheduleRefresh();
  }

  private startClockSync(): void {
    this.stopClockSync();
    // Short burst for a quick initial estimate, then periodic samples.
    let burst = 0;
    const burstTimer = setInterval(() => {
      void this.pingClock();
      burst += 1;
      if (burst >= 5) clearInterval(burstTimer);
    }, 250);
    void this.pingClock();
    this.clockTimer = setInterval(() => void this.pingClock(), this.clockPingIntervalMs);
    const stop = this.clockTimer;
    this.socket.once("disconnect", () => {
      clearInterval(burstTimer);
      clearInterval(stop);
    });
  }

  private stopClockSync(): void {
    if (this.clockTimer) clearInterval(this.clockTimer);
    this.clockTimer = null;
  }

  private stopTimers(): void {
    this.stopClockSync();
    if (this.refreshTimer) clearTimeout(this.refreshTimer);
    this.refreshTimer = null;
  }

  private async pingClock(): Promise<void> {
    if (!this.socket.connected) return;
    const t0 = Date.now();
    try {
      const response = await this.request("clock:ping", { t0 }, 5_000);
      this.clock.addSample(response.t0, response.serverTime, Date.now());
    } catch {
      // Ignore; next ping will retry.
    }
  }

  private setStatus(status: ConnectionStatus): void {
    if (this.statusValue === status) return;
    this.statusValue = status;
    this.events.emit("status", status);
  }
}
