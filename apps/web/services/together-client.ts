import { TogetherClient } from "@together/socket-client";
import { useConnectionStore } from "@/stores/connection-store";
import { applyRoomSnapshot } from "@/stores/room-store";
import { roomSessions } from "./session-storage";

let instance: TogetherClient | null = null;

/** One TogetherClient per tab, shared across client-side navigations. */
export function getTogetherClient(socketUrl: string): TogetherClient {
  if (instance) return instance;
  const client = new TogetherClient({ url: socketUrl, client: "web" });
  instance = client;

  const connection = useConnectionStore.getState();
  client.on("status", (status) => connection.set({ status }));
  client.on("room", (room) => applyRoomSnapshot(room));
  client.on("session", (session) => {
    if (session) {
      roomSessions.save(session.roomId, session);
      useConnectionStore
        .getState()
        .set({ roomId: session.roomId, participantId: session.participantId });
    }
  });
  client.on("session-lost", (error) => {
    const { roomId } = useConnectionStore.getState();
    if (roomId && error.code !== "SESSION_ACTIVE") roomSessions.clear(roomId);
    useConnectionStore
      .getState()
      .set({ phase: "error", error: { code: error.code, message: error.message } });
  });

  // Surface clock-sync quality for the connection indicator (cheap, once every 2 s).
  setInterval(() => {
    useConnectionStore
      .getState()
      .set({ clockRttMs: client.clock.rttMs, clockOffsetMs: client.clock.offsetMs });
  }, 2_000);

  client.connect();
  return client;
}

export function peekTogetherClient(): TogetherClient | null {
  return instance;
}
