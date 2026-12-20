import { capturePhoto, grabFrames, type CallPhoto } from "@vibe/webrtc";
import type { BurstReply, BurstRequest } from "./burst-worker";

/** Frames merged into a photo: noise falls by up to their square root. */
const BURST_FRAMES = 6;
/** How long the rest of the burst may take after the first frame (6 frames at 30 fps: 170 ms). */
const BURST_MS = 400;
/** A merge (about half a second for 720p) that takes longer than this has gone wrong. */
const MERGE_TIMEOUT_MS = 10_000;

/**
 * The photo another member asked for, taken the way phones take one in low light: a burst of
 * frames at the camera's full resolution, merged into one with less noise (burst.ts), in a
 * worker. If the merge fails, a single frame as it is.
 */
export async function captureBurstPhoto(camera: MediaStreamTrack): Promise<CallPhoto> {
  if (typeof Worker === "undefined" || typeof OffscreenCanvas === "undefined") {
    return capturePhoto(camera);
  }
  let worker: Worker;
  try {
    // Started first: it loads while the camera gives the frames.
    worker = new Worker(new URL("./burst-worker.ts", import.meta.url), { type: "module" });
  } catch {
    return capturePhoto(camera);
  }
  try {
    const frames = await grabFrames(camera, BURST_FRAMES, BURST_MS);
    try {
      return await merge(worker, frames);
    } catch (error) {
      console.warn("[vibe] could not merge the photo's frames", error);
      return await capturePhoto(camera);
    }
  } finally {
    worker.terminate();
  }
}

function merge(worker: Worker, frames: ImageBitmap[]): Promise<CallPhoto> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("The merge took too long.")), MERGE_TIMEOUT_MS);
    const done = () => clearTimeout(timer);
    worker.onmessage = ({ data }: MessageEvent<BurstReply>) => {
      done();
      if ("photo" in data) resolve(data.photo);
      else reject(new Error(data.error));
    };
    worker.onmessageerror = () => {
      done();
      reject(new Error("The merged photo could not be read."));
    };
    worker.onerror = (event) => {
      done();
      event.preventDefault();
      reject(new Error(event.message || "The merge failed."));
    };
    try {
      const request: BurstRequest = { frames };
      worker.postMessage(request, frames);
    } catch (error) {
      done();
      for (const frame of frames) frame.close();
      reject(error instanceof Error ? error : new Error(String(error)));
    }
  });
}
