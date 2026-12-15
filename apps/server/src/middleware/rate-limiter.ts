import type { Clock } from "../lib/clock";

export interface BucketSpec {
  capacity: number;
  refillPerSecond: number;
}

interface Bucket {
  tokens: number;
  updatedAt: number;
}

/** Token-bucket rate limiter keyed by an arbitrary string (socket id, IP address, …). */
export class RateLimiter<Category extends string> {
  private readonly buckets = new Map<string, Bucket>();

  constructor(
    private readonly specs: Record<Category, BucketSpec>,
    private readonly clock: Clock,
  ) {}

  consume(key: string, category: Category, cost = 1): boolean {
    const spec = this.specs[category];
    const id = `${category}\u0000${key}`;
    const now = this.clock.now();
    const bucket = this.buckets.get(id) ?? { tokens: spec.capacity, updatedAt: now };
    const elapsed = Math.max(0, now - bucket.updatedAt) / 1000;
    bucket.tokens = Math.min(spec.capacity, bucket.tokens + elapsed * spec.refillPerSecond);
    bucket.updatedAt = now;
    if (bucket.tokens < cost) {
      this.buckets.set(id, bucket);
      return false;
    }
    bucket.tokens -= cost;
    this.buckets.set(id, bucket);
    return true;
  }

  /** Forget all buckets for a key (e.g. when a socket disconnects). */
  release(key: string): void {
    for (const id of this.buckets.keys()) {
      if (id.endsWith(`\u0000${key}`)) this.buckets.delete(id);
    }
  }

  /** Drop buckets that have fully refilled, to bound memory. */
  prune(): void {
    const now = this.clock.now();
    for (const [id, bucket] of this.buckets) {
      const category = id.slice(0, id.indexOf("\u0000")) as Category;
      const spec = this.specs[category];
      const full =
        bucket.tokens + ((now - bucket.updatedAt) / 1000) * spec.refillPerSecond >= spec.capacity;
      if (full) this.buckets.delete(id);
    }
  }

  get size(): number {
    return this.buckets.size;
  }
}

export type SocketRateCategory = "general" | "signaling" | "clock" | "status" | "chat";
export type IpRateCategory = "connection" | "join" | "create";

export const SOCKET_RATE_LIMITS: Record<SocketRateCategory, BucketSpec> = {
  general: { capacity: 30, refillPerSecond: 10 },
  // ICE candidates arrive in bursts during negotiation.
  signaling: { capacity: 300, refillPerSecond: 60 },
  clock: { capacity: 20, refillPerSecond: 4 },
  status: { capacity: 20, refillPerSecond: 4 },
  // A short burst of messages, then about one a second.
  chat: { capacity: 10, refillPerSecond: 1 },
};

export const IP_RATE_LIMITS: Record<IpRateCategory, BucketSpec> = {
  connection: { capacity: 30, refillPerSecond: 0.5 },
  join: { capacity: 20, refillPerSecond: 0.2 },
  create: { capacity: 10, refillPerSecond: 1 / 30 },
};

/** Scales every bucket's capacity and refill rate. */
export function scaleLimits<Category extends string>(
  specs: Record<Category, BucketSpec>,
  factor: number,
): Record<Category, BucketSpec> {
  const entries = Object.entries(specs) as Array<[Category, BucketSpec]>;
  return Object.fromEntries(
    entries.map(([key, spec]) => [
      key,
      { capacity: spec.capacity * factor, refillPerSecond: spec.refillPerSecond * factor },
    ]),
  ) as Record<Category, BucketSpec>;
}
