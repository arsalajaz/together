import type { RoomRecord } from "./room";

/**
 * Storage abstraction for rooms.
 *
 * The service mutates records in place and calls `save` after every change. The in-memory
 * implementation keeps records in a Map; a persistent implementation (e.g. Redis) can act as
 * a write-through cache: keep the Map as the working set, serialize the record in `save`,
 * and hydrate it at startup. Running several server instances would additionally require
 * per-room ownership (sticky sessions) or distributed locking — see docs/DECISIONS.md.
 */
export interface RoomRepository {
  get(roomId: string): RoomRecord | undefined;
  save(room: RoomRecord): void;
  delete(roomId: string): void;
  all(): IterableIterator<RoomRecord>;
  count(): number;
}

export class InMemoryRoomRepository implements RoomRepository {
  private readonly rooms = new Map<string, RoomRecord>();

  get(roomId: string): RoomRecord | undefined {
    return this.rooms.get(roomId);
  }

  save(room: RoomRecord): void {
    this.rooms.set(room.id, room);
  }

  delete(roomId: string): void {
    this.rooms.delete(roomId);
  }

  all(): IterableIterator<RoomRecord> {
    return this.rooms.values();
  }

  count(): number {
    return this.rooms.size;
  }
}
