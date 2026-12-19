import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  MAX_PHOTO_BYTES,
  PHOTO_CHUNK_BYTES,
  SNAP_IDLE_TIMEOUT_MS,
  SNAP_MIN_INTERVAL_MS,
  SnapError,
  SnapLink,
  parseSnapMessage,
  type CallPhoto,
  type SnapChannel,
  type SnapLinkOptions,
} from "../src/snap";

type Listener = (event: { data?: unknown }) => void;

/** One end of an in-memory data channel: messages reach the other end on a later task. */
class FakeChannel {
  readyState: RTCDataChannelState = "connecting";
  bufferedAmount = 0;
  bufferedAmountLowThreshold = 0;
  binaryType: BinaryType = "blob";
  other: FakeChannel | null = null;
  sent: unknown[] = [];
  private listeners = new Map<string, Set<Listener>>();

  addEventListener(type: string, listener: Listener) {
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type)!.add(listener);
  }
  removeEventListener(type: string, listener: Listener) {
    this.listeners.get(type)?.delete(listener);
  }
  emit(type: string, event: { data?: unknown } = {}) {
    for (const listener of [...(this.listeners.get(type) ?? [])]) listener(event);
  }
  send(data: string | ArrayBufferView) {
    if (this.readyState !== "open") throw new Error("InvalidStateError");
    // What a data channel delivers: a string, or a copy of exactly the bytes in the view.
    const copy =
      typeof data === "string"
        ? data
        : data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength);
    this.sent.push(copy);
    const target = this.other;
    setTimeout(() => target?.readyState === "open" && target.emit("message", { data: copy }), 0);
  }
  close() {
    if (this.readyState === "closed") return;
    this.readyState = "closed";
    this.emit("close");
    this.other?.close();
  }
  open() {
    this.readyState = "open";
    this.emit("open");
  }
}

function channelPair(): [FakeChannel, FakeChannel] {
  const a = new FakeChannel();
  const b = new FakeChannel();
  a.other = b;
  b.other = a;
  return [a, b];
}

/** A JPEG-looking photo of `size` bytes (start-of-image marker, then a pattern). */
function jpeg(size: number, width = 1280, height = 720): CallPhoto {
  const bytes = new Uint8Array(size);
  for (let i = 0; i < size; i++) bytes[i] = (i * 7 + 3) % 251;
  bytes.set([0xff, 0xd8, 0xff], 0);
  return { blob: new Blob([bytes], { type: "image/jpeg" }), width, height };
}

function options(overrides: Partial<SnapLinkOptions> = {}): SnapLinkOptions {
  return {
    allowed: () => true,
    capture: async () => jpeg(1000),
    onSnapped: vi.fn(),
    onChange: vi.fn(),
    ...overrides,
  };
}

async function connected(
  taker: Partial<SnapLinkOptions> = {},
  subject: Partial<SnapLinkOptions> = {},
) {
  const [a, b] = channelPair();
  const takerOptions = options(taker);
  const subjectOptions = options(subject);
  const alice = new SnapLink(a as unknown as SnapChannel, takerOptions);
  const bob = new SnapLink(b as unknown as SnapChannel, subjectOptions);
  a.open();
  b.open();
  await vi.advanceTimersByTimeAsync(1);
  return { a, b, alice, bob, takerOptions, subjectOptions };
}

/** Marks a request's rejection as handled: the test awaits it later. */
function handled<T>(promise: Promise<T>): Promise<T> {
  promise.catch(() => undefined);
  return promise;
}

async function bytesOf(blob: Blob): Promise<Uint8Array> {
  return new Uint8Array(await blob.arrayBuffer());
}

describe("call photos", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("learns whether the other member allows photos, and when that changes", async () => {
    let allowed = true;
    const { alice, bob, takerOptions } = await connected({}, { allowed: () => allowed });
    expect(alice.available).toBe(true);
    expect(bob.available).toBe(true);
    expect(takerOptions.onChange).toHaveBeenCalledTimes(1);

    allowed = false;
    bob.hello();
    await vi.advanceTimersByTimeAsync(1);
    expect(alice.available).toBe(false);
    expect(alice.remote).toEqual({ photos: false });
    expect(takerOptions.onChange).toHaveBeenCalledTimes(2);
    await expect(alice.request()).rejects.toMatchObject({ reason: "not-allowed" });
  });

  it("brings back the photo the other member's camera took, byte for byte", async () => {
    const photo = jpeg(5 * PHOTO_CHUNK_BYTES + 123, 1920, 1080);
    const capture = vi.fn(async () => photo);
    const { a, b, alice, subjectOptions, takerOptions } = await connected({}, { capture });
    const result = handled(alice.request());
    await vi.advanceTimersByTimeAsync(10);
    const received = await result;
    expect(capture).toHaveBeenCalledTimes(1);
    expect(subjectOptions.onSnapped).toHaveBeenCalledTimes(1);
    expect(takerOptions.onSnapped).not.toHaveBeenCalled();
    expect(received.width).toBe(1920);
    expect(received.height).toBe(1080);
    expect(received.blob.type).toBe("image/jpeg");
    expect(await bytesOf(received.blob)).toEqual(await bytesOf(photo.blob));
    // Sent in chunks every browser accepts, between a header and an end marker.
    const chunks = b.sent.filter((m) => m instanceof ArrayBuffer) as ArrayBuffer[];
    expect(chunks).toHaveLength(6);
    expect(Math.max(...chunks.map((c) => c.byteLength))).toBe(PHOTO_CHUNK_BYTES);
    expect(a.binaryType).toBe("arraybuffer");
  });

  it("says why there is no photo", async () => {
    const off = await connected({}, { capture: async () => null });
    const camera = handled(off.alice.request());
    await vi.advanceTimersByTimeAsync(10);
    await expect(camera).rejects.toMatchObject({ reason: "camera-off" });

    const broken = await connected(
      {},
      {
        capture: async () => {
          throw new Error("NotReadableError");
        },
      },
    );
    const failed = handled(broken.alice.request());
    await vi.advanceTimersByTimeAsync(10);
    await expect(failed).rejects.toMatchObject({ reason: "failed" });
    expect(broken.subjectOptions.onSnapped).not.toHaveBeenCalled();

    // Turned off between the hello and the request: the subject's choice wins.
    let allowed = true;
    const late = await connected({}, { allowed: () => allowed });
    allowed = false;
    const declined = handled(late.alice.request());
    await vi.advanceTimersByTimeAsync(10);
    await expect(declined).rejects.toMatchObject({ reason: "not-allowed" });
    expect(late.subjectOptions.onSnapped).not.toHaveBeenCalled();
  });

  it("answers one request at a time, and not too often", async () => {
    let release: (photo: CallPhoto) => void = () => undefined;
    const capture = vi.fn(
      () =>
        new Promise<CallPhoto>((resolve) => {
          release = resolve;
        }),
    );
    const { alice } = await connected({}, { capture });
    const first = handled(alice.request());
    const second = handled(alice.request());
    await vi.advanceTimersByTimeAsync(10);
    await expect(second).rejects.toMatchObject({ reason: "failed" });
    release(jpeg(2000));
    await vi.advanceTimersByTimeAsync(10);
    await expect(first).resolves.toMatchObject({ width: 1280 });
    expect(capture).toHaveBeenCalledTimes(1);

    await vi.advanceTimersByTimeAsync(SNAP_MIN_INTERVAL_MS);
    const third = handled(alice.request());
    await vi.advanceTimersByTimeAsync(10);
    release(jpeg(2000));
    await vi.advanceTimersByTimeAsync(10);
    await expect(third).resolves.toMatchObject({ height: 720 });
  });

  it("fails a request when nothing arrives, or the connection closes", async () => {
    const { alice, b } = await connected({}, { capture: () => new Promise(() => undefined) });
    const slow = handled(alice.request());
    const assertion = expect(slow).rejects.toMatchObject({ reason: "failed" });
    await vi.advanceTimersByTimeAsync(SNAP_IDLE_TIMEOUT_MS + 10);
    await assertion;

    const lost = handled(alice.request());
    await vi.advanceTimersByTimeAsync(10);
    b.close();
    await expect(lost).rejects.toBeInstanceOf(SnapError);
    expect(alice.available).toBe(false);
    await expect(alice.request()).rejects.toMatchObject({ reason: "unavailable" });
  });

  it("ignores what it never asked for, and refuses malformed photos", async () => {
    const { a, alice, takerOptions } = await connected();
    const deliver = (data: unknown) => a.emit("message", { data });
    // A photo nobody asked for is dropped, with its bytes.
    deliver(
      JSON.stringify({ t: "photo", id: "nope", size: 4, width: 2, height: 2, type: "image/jpeg" }),
    );
    deliver(new Uint8Array([0xff, 0xd8, 0xff, 0]).buffer);
    deliver(JSON.stringify({ t: "end", id: "nope" }));
    expect(takerOptions.onSnapped).not.toHaveBeenCalled();

    // More bytes than announced.
    const big = handled(alice.request());
    const [, id] = /"id":"([^"]+)"/.exec(String(a.sent.at(-1)))!;
    deliver(JSON.stringify({ t: "photo", id, size: 4, width: 2, height: 2, type: "image/jpeg" }));
    deliver(new Uint8Array([0xff, 0xd8, 0xff, 0, 1]).buffer);
    await expect(big).rejects.toMatchObject({ reason: "failed" });

    // The same photo announced twice: broken, and nothing more is collected for it.
    const twice = handled(alice.request());
    const [, id3] = /"id":"([^"]+)"/.exec(String(a.sent.at(-1)))!;
    const header = JSON.stringify({
      t: "photo",
      id: id3,
      size: 3,
      width: 2,
      height: 2,
      type: "image/jpeg",
    });
    deliver(header);
    deliver(header);
    await expect(twice).rejects.toMatchObject({ reason: "failed" });
    deliver(new Uint8Array([0xff, 0xd8, 0xff]).buffer);
    deliver(JSON.stringify({ t: "end", id: id3 }));
    expect((alice as unknown as { incoming: unknown }).incoming).toBeNull();

    // Not a JPEG, whatever the header says.
    const fake = handled(alice.request());
    const [, id2] = /"id":"([^"]+)"/.exec(String(a.sent.at(-1)))!;
    deliver(
      JSON.stringify({ t: "photo", id: id2, size: 3, width: 2, height: 2, type: "image/jpeg" }),
    );
    deliver(new TextEncoder().encode("<h1").buffer);
    deliver(JSON.stringify({ t: "end", id: id2 }));
    await expect(fake).rejects.toMatchObject({ reason: "failed" });
  });

  it("validates every message", () => {
    expect(parseSnapMessage("not json")).toBeNull();
    expect(parseSnapMessage(JSON.stringify({ t: "snap", id: "a b" }))).toBeNull();
    expect(parseSnapMessage(JSON.stringify({ t: "hello", v: 1, photos: "yes" }))).toBeNull();
    expect(parseSnapMessage(JSON.stringify({ t: "decline", id: "x", reason: "nah" }))).toBeNull();
    const photo = { t: "photo", id: "x", size: 10, width: 640, height: 480, type: "image/jpeg" };
    expect(parseSnapMessage(JSON.stringify(photo))).toEqual(photo);
    expect(parseSnapMessage(JSON.stringify({ ...photo, type: "text/html" }))).toBeNull();
    expect(parseSnapMessage(JSON.stringify({ ...photo, size: MAX_PHOTO_BYTES + 1 }))).toBeNull();
    expect(parseSnapMessage(JSON.stringify({ ...photo, width: 0 }))).toBeNull();
    expect(parseSnapMessage(JSON.stringify({ ...photo, height: 1.5 }))).toBeNull();
  });
});
