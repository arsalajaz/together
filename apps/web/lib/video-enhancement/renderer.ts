import type WebSR from "@websr/websr";
import { createCamera, type CameraBuffers } from "./camera";
import { acquireDevice } from "./device";
import { createFilters } from "./filters";
import {
  AutoQuality,
  needsUpscale,
  type Level,
  type Model,
  type Profile,
  type VideoFit,
} from "./quality";

async function loadModel(size: Model, signal: AbortSignal) {
  const [{ default: WebSR }, response] = await Promise.all([
    import("@websr/websr"),
    fetch(`/websr/cnn-2x-${size}-rl.json`, { signal }),
  ]);
  if (!response.ok) throw new Error("WebSR weights unavailable");
  const weights = await response.json();
  if (weights?.name !== `anime4k/cnn-2x-${size}` || !weights.layers) {
    throw new Error("Unexpected WebSR weights");
  }
  return { WebSR, weights };
}

/** One renderer per visible video. Native playback continues underneath. */
export async function startRenderer(
  video: HTMLVideoElement,
  canvas: HTMLCanvasElement,
  controller: AbortController,
  report: (level: Level) => void,
  profile: Profile,
  fit: VideoFit,
) {
  const { signal } = controller;
  function fallback() {
    if (signal.aborted) return;
    report("native");
    controller.abort();
  }

  if (!video.requestVideoFrameCallback) return fallback();
  const acquired = await acquireDevice(signal, fallback);
  if (!acquired || signal.aborted) return fallback();
  const device = acquired;
  const context = canvas.getContext("webgpu");
  let frameId = 0;
  let watchdog = 0;
  let sr: WebSR | undefined;
  let buffers: ReturnType<NonNullable<typeof filters>> | undefined;
  let camera: CameraBuffers | undefined;
  let upscaled: GPUTexture | undefined;

  function releaseModel() {
    // WebSR.destroy() would destroy the device shared with the filters. Release only
    // the network resources here, including WebSR 0.2's reference to the last context.
    if (sr?.context) {
      sr.context.cleanup();
      sr.context.context.unconfigure();
      if (globalThis.context === sr.context) Reflect.deleteProperty(globalThis, "context");
    }
    sr = undefined;
  }

  signal.addEventListener(
    "abort",
    () => {
      video.cancelVideoFrameCallback(frameId);
      window.clearInterval(watchdog);
      releaseModel();
      buffers?.destroy();
      camera?.destroy();
      upscaled?.destroy();
      context?.unconfigure();
    },
    { once: true },
  );

  if (!context) return fallback();
  device.addEventListener("uncapturederror", fallback, { signal });
  const format = navigator.gpu.getPreferredCanvasFormat();
  context.configure({ device, format, alphaMode: "opaque" });
  // Webcams get denoising and exposure before WebSR; a shared screen keeps the edge filters.
  const [filters, cameraFor] =
    profile === "share"
      ? [await createFilters(device, format), undefined]
      : [undefined, await createCamera(device, format)];
  if (signal.aborted) return;

  const quality = new AutoQuality(false);
  const models = new Map<Model, Awaited<ReturnType<typeof loadModel>>>();
  let loading = false;
  let active: Level = "filters";
  let width = 0;
  let height = 0;
  let busy = false;
  let missed = false;
  let lastMediaTime = 0;
  let lastDraw = performance.now();

  function selectLevel() {
    const level = quality.level;
    if (level === "native" || level === active) return;
    if (level === "filters") {
      releaseModel();
    } else {
      // Keep rendering at the working level during code/weight downloads.
      const model = models.get(level);
      if (!model) {
        if (!loading) {
          loading = true;
          void loadModel(level, signal)
            .then((m) => models.set(level, m))
            .catch(() => quality.filtersOnly())
            .finally(() => {
              loading = false;
            });
        }
        return;
      }
      const name = `anime4k/cnn-2x-${level}` as const;
      if (sr) {
        sr.switchNetwork(name, model.weights);
      } else {
        sr = new model.WebSR({
          network_name: name,
          weights: model.weights,
          gpu: device,
          canvas: document.createElement("canvas"),
        });
      }
    }
    active = level;
  }

  async function draw(frameMs: number) {
    const start = performance.now();
    const limit = device.limits.maxTextureDimension2D;
    const w = video.videoWidth;
    const h = video.videoHeight;
    if (!w || !h || video.readyState < HTMLMediaElement.HAVE_CURRENT_DATA) return;
    if (Math.max(w, h) > limit || w * h > 3840 * 2160) return fallback();
    // Only the main tile can use WebSR. This bounds GPU memory in a group call and
    // keeps WebSR's global context exclusive to the main camera or shared screen.
    const upscale =
      profile !== "secondary-camera" &&
      needsUpscale(
        w,
        h,
        video.clientWidth * devicePixelRatio,
        video.clientHeight * devicePixelRatio,
        limit,
        fit,
      );
    if (width !== w || height !== h || upscale !== quality.upscale) {
      width = w;
      height = h;
      // Keeps what it learned about this device; a call changes resolution often.
      quality.resize(w * h, upscale);
    }

    selectLevel();
    const scale = sr ? 2 : 1;
    const size = { width: w * scale, height: h * scale };
    if (canvas.width !== size.width || canvas.height !== size.height) {
      canvas.width = size.width;
      canvas.height = size.height;
    }
    if (cameraFor) {
      if (camera?.source.width !== w || camera.source.height !== h) {
        camera?.destroy();
        camera = cameraFor(w, h);
      }
      device.queue.copyExternalImageToTexture({ source: video }, { texture: camera.source }, [
        w,
        h,
      ]);
      camera.denoise();
      if (sr) {
        if (upscaled?.width !== size.width || upscaled.height !== size.height) {
          upscaled?.destroy();
          upscaled = device.createTexture({
            size,
            format,
            usage:
              GPUTextureUsage.TEXTURE_BINDING |
              GPUTextureUsage.RENDER_ATTACHMENT |
              GPUTextureUsage.COPY_DST,
          });
        }
        // Upscale the clean picture rather than the noise. Without an OffscreenCanvas for
        // WebGPU, upscale the video and brighten afterwards.
        const bitmap = camera.bitmap();
        try {
          await sr.render(bitmap ?? video, { output: upscaled });
        } finally {
          bitmap?.close();
        }
        if (signal.aborted) return;
        camera.finish(upscaled, context!.getCurrentTexture(), !bitmap);
      } else {
        upscaled?.destroy();
        upscaled = undefined;
        camera.present(context!.getCurrentTexture());
      }
    } else {
      if (buffers?.picture.width !== size.width || buffers.picture.height !== size.height) {
        buffers?.destroy();
        buffers = filters!(size);
      }
      if (sr) {
        await sr.render(video, { output: buffers.picture });
        if (signal.aborted) return;
      } else {
        device.queue.copyExternalImageToTexture(
          { source: video },
          { texture: buffers.picture },
          size,
        );
      }
      buffers.draw(context!.getCurrentTexture());
    }
    // Measure completion, not just the time to enqueue work. Never build a queue of old frames.
    await device.queue.onSubmittedWorkDone();
    if (signal.aborted) return;
    lastDraw = performance.now();
    report(active);
    if (quality.level === active) quality.observe(lastDraw - start, frameMs, missed);
    if (quality.level === "native") fallback();
  }

  function render(mediaTime: number) {
    if (signal.aborted) return;
    const frameMs = (mediaTime - lastMediaTime) * 1000;
    lastMediaTime = mediaTime;
    if (busy) {
      missed = true;
      return;
    }
    busy = true;
    missed = false;
    void draw(frameMs)
      .catch(fallback)
      .finally(() => {
        busy = false;
      });
  }
  const frame: VideoFrameRequestCallback = (_, { mediaTime }) => {
    if (signal.aborted) return;
    frameId = video.requestVideoFrameCallback(frame);
    render(mediaTime);
  };

  frameId = video.requestVideoFrameCallback(frame);
  let lastFrames = video.getVideoPlaybackQuality().totalVideoFrames;
  let suspect = false;
  // A hung GPU or lost callback must never leave a frozen canvas over a playing video. A camera
  // that resumes after a freeze decodes a frame just before drawing it, so act only when the
  // canvas is still behind on the next check.
  watchdog = window.setInterval(() => {
    const frames = video.getVideoPlaybackQuality().totalVideoFrames;
    const stuck = performance.now() - lastDraw > 1000 && (busy || frames > lastFrames);
    if (stuck && suspect) fallback();
    suspect = stuck;
    lastFrames = frames;
  }, 500);
  // A static shared screen may go a long time without another video frame.
  render(video.currentTime);
}
