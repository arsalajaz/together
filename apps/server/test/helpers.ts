import type { AppErrorShape, ServerToClientEvents } from "@together/shared";
import { loadConfig, type ServerConfig } from "../src/config/env";
import { ManualClock } from "../src/lib/clock";
import { SessionTokenService } from "../src/participants/session-tokens";
import { InMemoryRoomRepository } from "../src/rooms/room-repository";
import { RoomService, type ConnectionContext, type RoomEventSink } from "../src/rooms/room-service";

export function testConfig(overrides: Record<string, string> = {}): ServerConfig {
  return loadConfig({
    NODE_ENV: "test",
    SESSION_SECRET: "test-secret-test-secret-test-secret-1234",
    LOG_LEVEL: "silent",
    ...overrides,
  });
}

export interface RecordedEvent {
  target: string;
  event: keyof ServerToClientEvents;
  payload: unknown;
}

export class RecordingSink implements RoomEventSink {
  events: RecordedEvent[] = [];
  evictions: Array<{ socketId: string; error: AppErrorShape }> = [];
  channels = new Map<string, Set<string>>();

  broadcast<E extends keyof ServerToClientEvents>(
    roomId: string,
    event: E,
    payload: Parameters<ServerToClientEvents[E]>[0],
  ) {
    this.events.push({ target: `room:${roomId}`, event, payload });
  }
  send<E extends keyof ServerToClientEvents>(
    socketId: string,
    event: E,
    payload: Parameters<ServerToClientEvents[E]>[0],
  ) {
    this.events.push({ target: socketId, event, payload });
  }
  joinChannel(socketId: string, roomId: string) {
    if (!this.channels.has(roomId)) this.channels.set(roomId, new Set());
    this.channels.get(roomId)!.add(socketId);
  }
  leaveChannel(socketId: string, roomId: string) {
    this.channels.get(roomId)?.delete(socketId);
  }
  evict(socketId: string, roomId: string, error: AppErrorShape) {
    this.leaveChannel(socketId, roomId);
    this.evictions.push({ socketId, error });
  }
  named(event: keyof ServerToClientEvents) {
    return this.events.filter((e) => e.event === event);
  }
  clear() {
    this.events = [];
    this.evictions = [];
  }
}

export function createTestService(overrides: Record<string, string> = {}) {
  const config = testConfig(overrides);
  const clock = new ManualClock();
  const sink = new RecordingSink();
  const repository = new InMemoryRoomRepository();
  const tokens = new SessionTokenService(config.session.secret, config.session.ttlMs, clock);
  const service = new RoomService({ config, repository, tokens, clock, sink });
  let socketCounter = 0;
  const nextSocket = () => `socket-${++socketCounter}`;

  /** Creates a room and returns the owner's context and grant. */
  function create(displayName = "Alice", client: "web" | "extension" = "web") {
    const socketId = nextSocket();
    const grant = service.createRoom({ displayName, client, socketId });
    const ctx: ConnectionContext = {
      roomId: grant.roomId,
      participantId: grant.participantId,
      client,
      socketId,
    };
    return { grant, ctx };
  }

  function join(roomId: string, displayName = "Bob", client: "web" | "extension" = "web") {
    const socketId = nextSocket();
    const grant = service.joinRoom({ roomId, displayName, client, socketId });
    const ctx: ConnectionContext = { roomId, participantId: grant.participantId, client, socketId };
    return { grant, ctx };
  }

  function resume(
    roomId: string,
    sessionToken: string,
    client: "web" | "extension" = "web",
    exclusive = false,
  ) {
    const socketId = nextSocket();
    const grant = service.resumeRoom({ roomId, sessionToken, client, exclusive, socketId });
    const ctx: ConnectionContext = { roomId, participantId: grant.participantId, client, socketId };
    return { grant, ctx };
  }

  return { config, clock, sink, repository, tokens, service, create, join, resume, nextSocket };
}
