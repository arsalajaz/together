/**
 * Merges a burst of camera frames into one photo (burst.ts) and encodes it as a JPEG, off the
 * page's thread, so the call keeps running smoothly meanwhile.
 *
 * In: `{ frames: ImageBitmap[] }`, transferred. Out: `{ photo: CallPhoto, frames }`, frames being
 * how many were averaged per pixel, or `{ error }`.
 */
import { mergeBurst } from "./burst";

/** As a single frame's photo (`capturePhoto`): visually lossless. */
const PHOTO_QUALITY = 0.92;

export interface BurstRequest {
  frames: ImageBitmap[];
}

export type BurstReply =
  { photo: { blob: Blob; width: number; height: number }; frames: number } | { error: string };

interface WorkerScope {
  onmessage: ((event: MessageEvent<BurstRequest>) => void) | null;
  postMessage(message: BurstReply): void;
}

const scope = self as unknown as WorkerScope;

scope.onmessage = ({ data }) => {
  merge(data.frames)
    .then((reply) => scope.postMessage(reply))
    .catch((error: unknown) =>
      scope.postMessage({ error: error instanceof Error ? error.message : String(error) }),
    )
    .finally(() => {
      for (const frame of data.frames) frame.close();
    });
};

async function merge(frames: ImageBitmap[]): Promise<BurstReply> {
  const first = frames[0];
  if (!first) throw new Error("No frames to merge.");
  const { width, height } = first;
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context) throw new Error("No 2D canvas for the photo.");
  // A camera that changed size mid-burst: only frames the size of the first.
  const pixels = frames
    .filter((frame) => frame.width === width && frame.height === height)
    .map((frame) => {
      context.drawImage(frame, 0, 0);
      return context.getImageData(0, 0, width, height).data;
    });
  const merged = mergeBurst(pixels, width, height);
  context.putImageData(new ImageData(merged.pixels, width, height), 0, 0);
  const blob = await canvas.convertToBlob({ type: "image/jpeg", quality: PHOTO_QUALITY });
  return { photo: { blob, width, height }, frames: merged.frames };
}
