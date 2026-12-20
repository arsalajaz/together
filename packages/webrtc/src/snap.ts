import { randomBase64Url } from "@vibe/shared";

/**
 * Photos of call members, as in FaceTime: one member asks, the other member's browser takes a
 * still from its own camera, at the resolution the camera captures, and sends it back over the
 * peer-to-peer call connection (a data channel). The photo never passes through the server, and
 * it skips the video encoder, so it is not limited by the video's compression or bitrate.
 *
 * The offering side of each mesh connection opens the channel before its first offer, and the
 * answering side accepts it. Each side then says `hello`: that it understands photos, and whether
 * this member lets others take photos of them. An older client never says hello, so photos stay
 * unavailable with it.
 */
export const SNAP_CHANNEL = "vibe-snap";
const PROTOCOL = 1;

/** Largest photo accepted (a 4K JPEG is a few megabytes). */
export const MAX_PHOTO_BYTES = 10 * 1024 * 1024;
const MAX_PHOTO_SIDE = 8192;
/** Message size every browser accepts on a data channel. */
export const PHOTO_CHUNK_BYTES = 16 * 1024;
/** Stop queueing above this, and continue once the channel drains to `LOW_WATER`. */
const HIGH_WATER = 1024 * 1024;
const LOW_WATER = 256 * 1024;
/** A request fails when nothing about it arrives for this long. */
export const SNAP_IDLE_TIMEOUT_MS = 15_000;
/** Each member answers at most one request per this long from the same person. */
export const SNAP_MIN_INTERVAL_MS = 750;

export interface CallPhoto {
  /** A JPEG. */
  blob: Blob;
  width: number;
  height: number;
}

/**
 * - `unavailable`: no peer-to-peer connection to them, or their app can't take photos.
 * - `not-allowed`: they turned off photos of themselves.
 * - `camera-off`: their camera is off.
 * - `failed`: the camera, the connection or the transfer failed.
 */
export type SnapFailure = "unavailable" | "not-allowed" | "camera-off" | "failed";

export class SnapError extends Error {
  readonly reason: SnapFailure;

  constructor(reason: SnapFailure, message?: string) {
    super(message ?? reason);
    this.name = "SnapError";
    this.reason = reason;
  }
}

type DeclineReason = "not-allowed" | "camera-off" | "busy" | "failed";

type SnapMessage =
  | { t: "hello"; v: number; photos: boolean }
  | { t: "snap"; id: string }
  | { t: "decline"; id: string; reason: DeclineReason }
  | { t: "photo"; id: string; size: number; width: number; height: number; type: "image/jpeg" }
  | { t: "end"; id: string };

/** The parts of an RTCDataChannel this uses (tests pass a fake). */
export type SnapChannel = Pick<
  RTCDataChannel,
  | "readyState"
  | "bufferedAmount"
  | "bufferedAmountLowThreshold"
  | "binaryType"
  | "send"
  | "close"
  | "addEventListener"
  | "removeEventListener"
>;

export interface SnapLinkOptions {
  /** Whether this member lets others take photos of them right now. */
  allowed: () => boolean;
  /** Takes a photo for the other member: null while the camera is off. */
  capture: () => Promise<CallPhoto | null>;
  /** The other member just took a photo of this one. */
  onSnapped?: () => void;
  /** The other member's support for photos, or their choice, changed. */
  onChange?: () => void;
  logger?: Pick<Console, "debug" | "warn">;
}

interface PendingSnap {
  resolve: (photo: CallPhoto) => void;
  reject: (error: SnapError) => void;
  timer?: ReturnType<typeof setTimeout>;
}

interface IncomingPhoto {
  id: string;
  size: number;
  width: number;
  height: number;
  received: number;
  parts: ArrayBuffer[];
}

const ID = /^[A-Za-z0-9_-]{1,64}$/;
const DECLINE_REASONS: readonly DeclineReason[] = ["not-allowed", "camera-off", "busy", "failed"];

function isSide(value: unknown): value is number {
  return Number.isInteger(value) && (value as number) > 0 && (value as number) <= MAX_PHOTO_SIDE;
}

/** Validates a message from the other member: anything unexpected is ignored. */
export function parseSnapMessage(data: string): SnapMessage | null {
  let value: unknown;
  try {
    value = JSON.parse(data);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null) return null;
  const message = value as Record<string, unknown>;
  switch (message.t) {
    case "hello":
      return typeof message.v === "number" && typeof message.photos === "boolean"
        ? { t: "hello", v: message.v, photos: message.photos }
        : null;
    case "snap":
    case "end":
      return typeof message.id === "string" && ID.test(message.id)
        ? { t: message.t, id: message.id }
        : null;
    case "decline":
      return typeof message.id === "string" &&
        ID.test(message.id) &&
        DECLINE_REASONS.includes(message.reason as DeclineReason)
        ? { t: "decline", id: message.id, reason: message.reason as DeclineReason }
        : null;
    case "photo":
      return typeof message.id === "string" &&
        ID.test(message.id) &&
        Number.isInteger(message.size) &&
        (message.size as number) > 0 &&
        (message.size as number) <= MAX_PHOTO_BYTES &&
        isSide(message.width) &&
        isSide(message.height) &&
        message.type === "image/jpeg"
        ? {
            t: "photo",
            id: message.id,
            size: message.size as number,
            width: message.width as number,
            height: message.height as number,
            type: "image/jpeg",
          }
        : null;
    default:
      return null;
  }
}

/** Every JPEG starts with a start-of-image marker. */
function isJpeg(parts: ArrayBuffer[]): boolean {
  const first = parts[0] ? new Uint8Array(parts[0]) : null;
  return (
    !!first && first.length >= 3 && first[0] === 0xff && first[1] === 0xd8 && first[2] === 0xff
  );
}

/**
 * Photos over one mesh connection's data channel, both ways: asking the other member for one,
 * and answering when they ask. Requests come only from the other end of this connection, so the
 * call knows who took each photo.
 */
export class SnapLink {
  /** What the other member said in their last hello; null until they say it. */
  remote: { photos: boolean } | null = null;
  private readonly channel: SnapChannel;
  private readonly options: SnapLinkOptions;
  private readonly pending = new Map<string, PendingSnap>();
  private incoming: IncomingPhoto | null = null;
  /** Outgoing photos, one at a time, so their chunks never interleave. */
  private sending: Promise<void> = Promise.resolve();
  private answering = false;
  private lastAnswer = -Infinity;
  private closed = false;

  constructor(channel: SnapChannel, options: SnapLinkOptions) {
    this.channel = channel;
    this.options = options;
    channel.binaryType = "arraybuffer";
    channel.bufferedAmountLowThreshold = LOW_WATER;
    channel.addEventListener("open", () => this.hello());
    channel.addEventListener("message", (event) => this.onMessage(event.data));
    channel.addEventListener("close", () => this.close());
    if (channel.readyState === "open") this.hello();
  }

  /** The other member can be asked for a photo now. */
  get available(): boolean {
    return !this.closed && this.channel.readyState === "open" && this.remote?.photos === true;
  }

  /** Tells the other member whether photos are allowed (again, after the choice changes). */
  hello(): void {
    this.send({ t: "hello", v: PROTOCOL, photos: this.options.allowed() });
  }

  /** Asks the other member's browser for a photo from their camera. */
  request(): Promise<CallPhoto> {
    if (!this.available) {
      const reason = this.remote?.photos === false && !this.closed ? "not-allowed" : "unavailable";
      return Promise.reject(new SnapError(reason));
    }
    const id = randomBase64Url(9);
    return new Promise<CallPhoto>((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.touch(id);
      if (!this.send({ t: "snap", id })) this.fail(id, new SnapError("unavailable"));
    });
  }

  /** The connection is gone: requests in progress fail. */
  close(): void {
    if (this.closed) return;
    this.closed = true;
    this.incoming = null;
    for (const id of [...this.pending.keys()])
      this.fail(id, new SnapError("failed", "The connection closed."));
    this.channel.close();
    this.options.onChange?.();
  }

  private onMessage(data: unknown): void {
    if (this.closed) return;
    if (typeof data !== "string") {
      if (data instanceof ArrayBuffer) this.onChunk(data);
      return;
    }
    const message = parseSnapMessage(data);
    if (!message) return;
    switch (message.t) {
      case "hello": {
        const changed = this.remote?.photos !== message.photos;
        this.remote = { photos: message.photos };
        if (changed) this.options.onChange?.();
        break;
      }
      case "snap":
        void this.answer(message.id);
        break;
      case "decline":
        this.fail(
          message.id,
          new SnapError(
            message.reason === "busy" ? "failed" : message.reason,
            message.reason === "busy" ? "They’re still sending the last photo." : undefined,
          ),
        );
        break;
      case "photo":
        // A photo still arriving is broken by a new one: never mix the two.
        if (this.incoming) this.fail(this.incoming.id, new SnapError("failed"));
        if (!this.pending.has(message.id)) return;
        this.incoming = { ...message, received: 0, parts: [] };
        this.touch(message.id);
        break;
      case "end":
        this.finish(message.id);
        break;
    }
  }

  private onChunk(chunk: ArrayBuffer): void {
    const incoming = this.incoming;
    if (!incoming) return;
    if (incoming.received + chunk.byteLength > incoming.size) {
      this.fail(incoming.id, new SnapError("failed", "The photo was larger than announced."));
      return;
    }
    incoming.parts.push(chunk);
    incoming.received += chunk.byteLength;
    this.touch(incoming.id);
  }

  private finish(id: string): void {
    const incoming = this.incoming;
    const entry = this.pending.get(id);
    if (!incoming || incoming.id !== id || !entry) return;
    if (incoming.received !== incoming.size || !isJpeg(incoming.parts)) {
      this.fail(id, new SnapError("failed", "The photo arrived incomplete."));
      return;
    }
    this.incoming = null;
    this.pending.delete(id);
    clearTimeout(entry.timer);
    // The type is ours, whatever the other side claims: the app only ever shows a JPEG.
    const blob = new Blob(incoming.parts, { type: "image/jpeg" });
    entry.resolve({ blob, width: incoming.width, height: incoming.height });
  }

  private fail(id: string, error: SnapError): void {
    if (this.incoming?.id === id) this.incoming = null;
    const entry = this.pending.get(id);
    if (!entry) return;
    this.pending.delete(id);
    clearTimeout(entry.timer);
    entry.reject(error);
  }

  /** Something about a request arrived: restart its timeout. */
  private touch(id: string): void {
    const entry = this.pending.get(id);
    if (!entry) return;
    clearTimeout(entry.timer);
    entry.timer = setTimeout(
      () => this.fail(id, new SnapError("failed", "The photo took too long to arrive.")),
      SNAP_IDLE_TIMEOUT_MS,
    );
  }

  /** The other member asked for a photo. */
  private async answer(id: string): Promise<void> {
    if (!this.options.allowed()) {
      this.send({ t: "decline", id, reason: "not-allowed" });
      return;
    }
    const now = Date.now();
    if (this.answering || now - this.lastAnswer < SNAP_MIN_INTERVAL_MS) {
      this.send({ t: "decline", id, reason: "busy" });
      return;
    }
    this.answering = true;
    this.lastAnswer = now;
    let photo: CallPhoto | null;
    try {
      photo = await this.options.capture();
    } catch (error) {
      this.options.logger?.warn("[vibe] could not take a photo", error);
      this.answering = false;
      this.send({ t: "decline", id, reason: "failed" });
      return;
    }
    this.answering = false;
    if (this.closed) return;
    // The choice may have changed while the camera was read.
    if (!this.options.allowed()) {
      this.send({ t: "decline", id, reason: "not-allowed" });
      return;
    }
    if (!photo) {
      this.send({ t: "decline", id, reason: "camera-off" });
      return;
    }
    if (photo.blob.size === 0 || photo.blob.size > MAX_PHOTO_BYTES) {
      this.send({ t: "decline", id, reason: "failed" });
      return;
    }
    this.options.onSnapped?.();
    await this.sendPhoto(id, photo);
  }

  private sendPhoto(id: string, photo: CallPhoto): Promise<void> {
    const task = this.sending.then(async () => {
      const bytes = new Uint8Array(await photo.blob.arrayBuffer());
      const header: SnapMessage = {
        t: "photo",
        id,
        size: bytes.byteLength,
        width: photo.width,
        height: photo.height,
        type: "image/jpeg",
      };
      if (!this.send(header)) return;
      for (let offset = 0; offset < bytes.byteLength; offset += PHOTO_CHUNK_BYTES) {
        if (this.channel.bufferedAmount > HIGH_WATER) await this.drained();
        if (this.closed || this.channel.readyState !== "open") return;
        this.channel.send(bytes.subarray(offset, offset + PHOTO_CHUNK_BYTES));
      }
      this.send({ t: "end", id });
    });
    this.sending = task.catch((error) => {
      this.options.logger?.debug("[vibe] could not send a photo", error);
    });
    return this.sending;
  }

  private drained(): Promise<void> {
    return new Promise((resolve) => {
      const done = () => {
        this.channel.removeEventListener("bufferedamountlow", done);
        this.channel.removeEventListener("close", done);
        resolve();
      };
      this.channel.addEventListener("bufferedamountlow", done);
      this.channel.addEventListener("close", done);
    });
  }

  private send(message: SnapMessage): boolean {
    if (this.closed || this.channel.readyState !== "open") return false;
    try {
      this.channel.send(JSON.stringify(message));
      return true;
    } catch (error) {
      this.options.logger?.debug("[vibe] could not send on the photo channel", error);
      return false;
    }
  }
}

// ---------------------------------------------------------------------------
// Capture
// ---------------------------------------------------------------------------

/** Visually lossless: about 0.2–0.5 MB for a 720p camera. */
const PHOTO_QUALITY = 0.92;
const FRAME_TIMEOUT_MS = 3_000;
const NO_FRAME = "The camera sent no frame.";

type ImageCaptureLike = new (track: MediaStreamTrack) => { grabFrame(): Promise<ImageBitmap> };

function withTimeout<T>(promise: Promise<T>, ms: number, message: string): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  return Promise.race([
    promise,
    new Promise<never>((_, reject) => {
      timer = setTimeout(() => reject(new Error(message)), ms);
    }),
  ]).finally(() => clearTimeout(timer));
}

/** The frame, or null if it takes longer than `ms`: one that arrives later is closed. */
function frameWithin(frame: Promise<ImageBitmap>, ms: number): Promise<ImageBitmap | null> {
  return new Promise((resolve, reject) => {
    let late = false;
    const timer = setTimeout(() => {
      late = true;
      resolve(null);
    }, ms);
    frame.then(
      (image) => {
        if (late) return image.close();
        clearTimeout(timer);
        resolve(image);
      },
      (error: unknown) => {
        if (late) return;
        clearTimeout(timer);
        reject(error instanceof Error ? error : new Error(String(error)));
      },
    );
  });
}

/**
 * Up to `count` consecutive frames of a camera track, as the camera captures them: the first
 * within a few seconds, the rest within `burstMs` of it. Never none: it throws instead.
 *
 * `ImageCapture` reads the track itself, so it also works while the page is hidden (say, with the
 * call in its picture-in-picture window), and each grab waits for the camera's next frame.
 * Browsers without it play the track in a detached video element instead, and take a frame each
 * time the element shows a new one.
 */
export async function grabFrames(
  track: MediaStreamTrack,
  count = 1,
  burstMs = 0,
): Promise<ImageBitmap[]> {
  if (track.kind !== "video" || track.readyState !== "live") throw new Error("The camera is off.");
  const ImageCapture = (globalThis as { ImageCapture?: ImageCaptureLike }).ImageCapture;
  if (ImageCapture) {
    const frames: ImageBitmap[] = [];
    try {
      const capture = new ImageCapture(track);
      let deadline = Infinity;
      while (frames.length < count) {
        const left = frames.length === 0 ? FRAME_TIMEOUT_MS : deadline - performance.now();
        const frame = left > 0 ? await frameWithin(capture.grabFrame(), left) : null;
        if (!frame) break;
        frames.push(frame);
        if (frames.length === 1) deadline = performance.now() + burstMs;
      }
    } catch {
      // Some cameras refuse it, or stop giving frames: keep what came.
    }
    if (frames.length > 0) return frames;
  }
  return grabFromVideo(track, count, burstMs);
}

type FrameCallbackVideo = HTMLVideoElement & {
  requestVideoFrameCallback?(callback: () => void): number;
  cancelVideoFrameCallback?(handle: number): void;
};

async function grabFromVideo(
  track: MediaStreamTrack,
  count: number,
  burstMs: number,
): Promise<ImageBitmap[]> {
  const video: FrameCallbackVideo = document.createElement("video");
  video.muted = true;
  video.playsInline = true;
  video.srcObject = new MediaStream([track]);
  const frames: ImageBitmap[] = [];
  try {
    const playing = video.play().then(async () => {
      if (video.videoWidth) return;
      await new Promise((resolve) => video.addEventListener("resize", resolve, { once: true }));
    });
    await withTimeout(playing, FRAME_TIMEOUT_MS, NO_FRAME);
    frames.push(await createImageBitmap(video));
    const deadline = performance.now() + burstMs;
    // Without a callback for each new frame, a burst would repeat frames: one is enough.
    while (frames.length < count && video.requestVideoFrameCallback) {
      const left = deadline - performance.now();
      if (left <= 0) break;
      const shown = await new Promise<boolean>((resolve) => {
        let handle = 0;
        const timer = setTimeout(() => {
          video.cancelVideoFrameCallback?.(handle);
          resolve(false);
        }, left);
        handle = video.requestVideoFrameCallback!(() => {
          clearTimeout(timer);
          resolve(true);
        });
      });
      if (!shown) break;
      frames.push(await createImageBitmap(video));
    }
    return frames;
  } catch (error) {
    if (frames.length > 0) return frames;
    throw error;
  } finally {
    video.pause();
    video.srcObject = null;
  }
}

async function encodeJpeg(image: ImageBitmap): Promise<Blob> {
  const { width, height } = image;
  if (typeof OffscreenCanvas !== "undefined") {
    const canvas = new OffscreenCanvas(width, height);
    const context = canvas.getContext("2d");
    if (!context) throw new Error("No 2D canvas for the photo.");
    context.drawImage(image, 0, 0);
    return canvas.convertToBlob({ type: "image/jpeg", quality: PHOTO_QUALITY });
  }
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d");
  if (!context) throw new Error("No 2D canvas for the photo.");
  context.drawImage(image, 0, 0);
  return new Promise((resolve, reject) =>
    canvas.toBlob(
      (blob) => (blob ? resolve(blob) : reject(new Error("Could not encode the photo."))),
      "image/jpeg",
      PHOTO_QUALITY,
    ),
  );
}

/**
 * A photo from a camera track: its next frame at the resolution the camera captures, before any
 * video encoding, as a JPEG. It is not mirrored (only the self view is), and it shows the same
 * field of view as the video, nothing more of the room.
 */
export async function capturePhoto(track: MediaStreamTrack): Promise<CallPhoto> {
  const [image, ...rest] = await grabFrames(track);
  for (const extra of rest) extra.close();
  if (!image) throw new Error(NO_FRAME);
  try {
    const blob = await encodeJpeg(image);
    return { blob, width: image.width, height: image.height };
  } finally {
    image.close();
  }
}
