import type WebSR from "@websr/websr";
import { createFilters } from "./filters";
import { AutoQuality, needsUpscale, type Level, type Model } from "./quality";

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

/** One renderer per visible share. Native video keeps playing underneath, including its audio. */
export async function startRenderer(
  video: HTMLVideoElement,
  canvas: HTMLCanvasElement,
  controller: AbortController,
  report: (level: Level) => void,
) {
  const { signal } = controller;
  const adapter = await navigator.gpu?.requestAdapter();
  if (signal.aborted) return;
  if (!adapter || adapter.info?.isFallbackAdapter || !video.requestVideoFrameCallback) {
    report("native");
    return;
  }

  const device = await adapter.requestDevice();
  if (signal.aborted) return device.destroy();
  const context = canvas.getContext("webgpu");
  let frameId = 0;
  let watchdog = 0;
  let sr: WebSR | undefined;
  let buffers: ReturnType<typeof filters> | undefined;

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
      context?.unconfigure();
      device.destroy();
    },
    { once: true },
  );

  function fallback() {
    if (signal.aborted) return;
    report("native");
    controller.abort();
  }

  if (!context) return fallback();
  void device.lost.then(fallback);
  device.addEventListener("uncapturederror", fallback, { signal });
  const format = navigator.gpu.getPreferredCanvasFormat();
  context.configure({ device, format, alphaMode: "opaque" });
  const filters = await createFilters(device, format);
  if (signal.aborted) return;

  let quality = new AutoQuality(false);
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
    const upscale = needsUpscale(
      w,
      h,
      video.clientWidth * devicePixelRatio,
      video.clientHeight * devicePixelRatio,
      limit,
    );
    if (width !== w || height !== h || upscale !== quality.upscale) {
      width = w;
      height = h;
      quality = new AutoQuality(upscale);
    }

    selectLevel();
    const scale = sr ? 2 : 1;
    const size = { width: w * scale, height: h * scale };
    if (!buffers || canvas.width !== size.width || canvas.height !== size.height) {
      buffers?.destroy();
      buffers = filters(size);
      canvas.width = size.width;
      canvas.height = size.height;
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
  // A hung GPU or lost callback must never leave a frozen canvas over a playing video.
  watchdog = window.setInterval(() => {
    const frames = video.getVideoPlaybackQuality().totalVideoFrames;
    if (performance.now() - lastDraw > 1000 && (busy || frames > lastFrames)) {
      fallback();
    }
    lastFrames = frames;
  }, 500);
  // A static shared screen may go a long time without another video frame.
  render(video.currentTime);
}
