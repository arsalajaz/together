/// <reference types="@webgpu/types" />

/**
 * Looks for a photo taken in a call, applied on the GPU of the member who took it, to their own
 * copy: the photo as it came stays as it is, and any of the three can be saved.
 *
 * Enhanced, as phone cameras finish a photo:
 * 1. Measure noise and brightness, and denoise with non-local means, as incoming video is
 *    (camera.ts). The burst merge (burst.ts) took out most of the noise already; this cleans up
 *    what is left, mostly where something moved.
 * 2. Sharpen detail lightly: only above a threshold, so leftover noise isn't sharpened, and less
 *    on skin, so pores and blemishes don't stand out.
 * 3. Brighten the picture only if it is dim (as incoming video), then add contrast and some
 *    vibrance to everything but skin. Skin keeps the brightness and colour the camera saw, for
 *    every skin tone: a contrast curve would darken darker skin most, and in shade.
 *
 * Smooth skin: the same, after an edge-preserving blur of skin. Skin is told apart by its hue,
 * which skin of every tone shares, and by its smoothness, which hair, eyes and eyebrows lack. A
 * quarter of its texture stays, so it still looks like skin.
 */
import { acquireDevice } from "../video-enhancement/device";
import {
  common,
  denoiseShader,
  NOISE_GAIN,
  noiseCap,
  statsShader,
  tone,
} from "../video-enhancement/camera";

export interface PhotoLooks {
  enhanced: Blob;
  smooth: Blob;
}

/** As the photo itself (`capturePhoto`): visually lossless. */
const QUALITY = 0.92;

const lookShader = /* wgsl */ `
${common}
${tone}
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> stats: Stats;
@group(0) @binding(2) var original: texture_2d<f32>;

// 1 for the smooth skin look: its skin keeps none of the grain, and isn't sharpened.
override SMOOTH: f32 = 0.0;

const DENOISE = 0.7;
const SHARPEN = 0.6;
const CORING = 1.5 / 255.0;
const CONTRAST = 0.3;
const VIBRANCE = 0.35;
const SMOOTHING = 0.75;
const BUSY = 0.45;

fn at(p: vec2i) -> vec3f {
  return textureLoad(picture, clamp(p, vec2i(0), vec2i(textureDimensions(picture)) - 1), 0).rgb;
}

fn luma(c: vec3f) -> f32 {
  return dot(c, vec3f(0.299, 0.587, 0.114));
}

// How skin-coloured a colour is, 0 to 1. Skin of every tone has much the same hue, between red
// and yellow (Cr about 0.5 to 1.5 times -Cb), and as much colour for its brightness, from the
// lightest to the darkest skin of the Monk Skin Tone scale, lit or in shade.
fn skinColour(c: vec3f) -> f32 {
  let y = luma(c);
  let cb = (c.b - y) * 0.564;
  let cr = (c.r - y) * 0.713;
  let relative = length(vec2f(cb, cr)) / max(y, 0.02);
  let hue = 1.0 - smoothstep(0.3, 0.5, abs(atan2(cr, -cb) - 0.8));
  let saturation = smoothstep(0.005, 0.025, relative) * (1.0 - smoothstep(0.5, 0.7, relative));
  let light = smoothstep(0.02, 0.06, y) * (1.0 - smoothstep(0.95, 0.995, y));
  return hue * saturation * light;
}

// Edge-preserving blur of skin: a bilateral filter over every other pixel within 8 (at 720p).
// Where many of those pixels differ too much to count (hair, eyes, eyebrows), it is left out.
@fragment fn smoothSkin(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
  let p = vec2i(pixel.xy);
  let c = at(p);
  var amount = skinColour(c);
  if (amount < 0.01) { return vec4f(c, 1.0); }
  let step = 2 * max(1, i32(round(f32(textureDimensions(picture).y) / 720.0)));
  let centre = luma(c);
  var sum = vec3f(0);
  var total = 0.0;
  var near = 0.0;
  for (var dy = -4; dy <= 4; dy++) {
    for (var dx = -4; dx <= 4; dx++) {
      let q = at(p + vec2i(dx, dy) * step);
      let d = luma(q) - centre;
      let w = exp(-f32(dx * dx + dy * dy) / 12.5);
      let similar = w * exp(-d * d / 0.0072);
      sum += similar * q;
      total += similar;
      near += w;
    }
  }
  amount *= smoothstep(BUSY, BUSY + 0.25, total / near);
  return vec4f(mix(c, sum / total, amount * SMOOTHING), 1.0);
}

@fragment fn finish(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
  let p = vec2i(pixel.xy);
  let cleaned = at(p);
  let skin = skinColour(cleaned);
  // Some of the grain stays: a little texture looks like a photo, none looks painted.
  var c = mix(textureLoad(original, p, 0).rgb, cleaned, mix(DENOISE, 1.0, SMOOTH * skin));
  // Unsharp mask on luma with a 5x5 binomial blur, cored, and less on skin.
  var blur = 0.0;
  let taps = array(1.0, 4.0, 6.0, 4.0, 1.0);
  for (var j = 0; j < 5; j++) {
    for (var i = 0; i < 5; i++) {
      blur += taps[i] * taps[j] * luma(at(p + vec2i(i - 2, j - 2)));
    }
  }
  let detail = luma(cleaned) - blur / 256.0;
  let cored = sign(detail) * max(abs(detail) - CORING, 0.0);
  c += clamp(cored * SHARPEN * (1.0 - mix(0.6, 1.0, SMOOTH) * skin), -0.06, 0.06);
  // Brighter only if dim.
  let gain = exp2(stats.stops);
  if (gain > 1.01) { c = expose(c, gain); }
  // A gentle S-curve on luma around middle grey (black and white stay where they are), and
  // vibrance, which saturates muted colours more than strong ones: neither for skin.
  let y = luma(c);
  c += CONTRAST * (1.0 - skin) * y * (1.0 - y) * (2.0 * y - 1.0);
  let grey = luma(c);
  let saturation = max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b));
  c = vec3f(grey) + (c - vec3f(grey)) * (1.0 + VIBRANCE * (1.0 - saturation) * (1.0 - skin));
  return vec4f(clamp(c, vec3f(0), vec3f(1)) + bayer(vec2u(p)) / 255.0, 1.0);
}
`;

async function createPipelines(device: GPUDevice) {
  const stats = device.createShaderModule({ code: statsShader });
  const denoise = device.createShaderModule({ code: denoiseShader });
  const look = device.createShaderModule({ code: lookShader });
  const render = (
    module: GPUShaderModule,
    entryPoint: string,
    format: GPUTextureFormat,
    constants?: Record<string, number>,
  ) =>
    device.createRenderPipelineAsync({
      layout: "auto",
      vertex: { module, entryPoint: "vertex" },
      fragment: { module, entryPoint, targets: [{ format }], constants },
    });
  const [measure, update, nlm, smooth, finish, finishSmooth] = await Promise.all([
    device.createComputePipelineAsync({
      layout: "auto",
      compute: { module: stats, entryPoint: "measure" },
    }),
    device.createComputePipelineAsync({
      layout: "auto",
      compute: { module: stats, entryPoint: "update" },
    }),
    render(denoise, "fragment", "rgba16float"),
    render(look, "smoothSkin", "rgba16float"),
    render(look, "finish", "rgba8unorm"),
    render(look, "finish", "rgba8unorm", { SMOOTH: 1 }),
  ]);
  return { measure, update, nlm, smooth, finish, finishSmooth };
}

type Pipelines = Awaited<ReturnType<typeof createPipelines>>;
const pipelines = new WeakMap<GPUDevice, Promise<Pipelines>>();

function pipelinesFor(device: GPUDevice): Promise<Pipelines> {
  let made = pipelines.get(device);
  if (!made) {
    made = createPipelines(device);
    pipelines.set(device, made);
  }
  return made;
}

async function encodeJpeg(pixels: ImageData): Promise<Blob> {
  if (typeof OffscreenCanvas !== "undefined") {
    const canvas = new OffscreenCanvas(pixels.width, pixels.height);
    const context = canvas.getContext("2d");
    if (!context) throw new Error("No 2D canvas for the photo.");
    context.putImageData(pixels, 0, 0);
    return canvas.convertToBlob({ type: "image/jpeg", quality: QUALITY });
  }
  const canvas = document.createElement("canvas");
  canvas.width = pixels.width;
  canvas.height = pixels.height;
  const context = canvas.getContext("2d");
  if (!context) throw new Error("No 2D canvas for the photo.");
  context.putImageData(pixels, 0, 0);
  return new Promise((resolve, reject) =>
    canvas.toBlob(
      (blob) => (blob ? resolve(blob) : reject(new Error("Could not encode the photo."))),
      "image/jpeg",
      QUALITY,
    ),
  );
}

async function render(device: GPUDevice, image: ImageBitmap): Promise<PhotoLooks> {
  const { width, height } = image;
  const { measure, update, nlm, smooth, finish, finishSmooth } = await pipelinesFor(device);
  const made: Array<GPUTexture | GPUBuffer> = [];
  const texture = (format: GPUTextureFormat, usage: number) => {
    const t = device.createTexture({ size: [width, height], format, usage });
    made.push(t);
    return t;
  };
  const buffer = (size: number, usage: number) => {
    const b = device.createBuffer({ size, usage });
    made.push(b);
    return b;
  };
  const group = (
    pipeline: GPURenderPipeline | GPUComputePipeline,
    resources: GPUBindingResource[],
  ) =>
    device.createBindGroup({
      layout: pipeline.getBindGroupLayout(0),
      entries: resources.map((resource, binding) => ({ binding, resource })),
    });
  const draw = (
    encoder: GPUCommandEncoder,
    pipeline: GPURenderPipeline,
    bindings: GPUBindGroup,
    target: GPUTexture,
  ) => {
    const pass = encoder.beginRenderPass({
      colorAttachments: [{ view: target.createView(), loadOp: "clear", storeOp: "store" }],
    });
    pass.setPipeline(pipeline);
    pass.setBindGroup(0, bindings);
    pass.draw(3);
    pass.end();
  };

  try {
    const { TEXTURE_BINDING, RENDER_ATTACHMENT, COPY_DST, COPY_SRC } = GPUTextureUsage;
    const source = texture("rgba8unorm", TEXTURE_BINDING | RENDER_ATTACHMENT | COPY_DST);
    device.queue.copyExternalImageToTexture({ source: image }, { texture: source }, [
      width,
      height,
    ]);
    // New textures are blank: alpha 0 tells the denoiser there is no previous frame.
    const blank = texture("rgba16float", TEXTURE_BINDING);
    const denoised = texture("rgba16float", TEXTURE_BINDING | RENDER_ATTACHMENT);
    const smoothed = texture("rgba16float", TEXTURE_BINDING | RENDER_ATTACHMENT);
    const output = texture("rgba8unorm", RENDER_ATTACHMENT | COPY_SRC);
    const bins = buffer(128 * 4, GPUBufferUsage.STORAGE);
    const state = buffer(16, GPUBufferUsage.STORAGE);
    const limits = buffer(16, GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST);
    device.queue.writeBuffer(limits, 0, new Float32Array([NOISE_GAIN, noiseCap(height), 0, 0]));

    const encoder = device.createCommandEncoder();
    const pass = encoder.beginComputePass();
    pass.setPipeline(measure);
    pass.setBindGroup(
      0,
      device.createBindGroup({
        layout: measure.getBindGroupLayout(0),
        entries: [
          { binding: 0, resource: source.createView() },
          { binding: 1, resource: { buffer: bins } },
        ],
      }),
    );
    pass.dispatchWorkgroups(Math.ceil(width / 64), Math.ceil(height / 64));
    pass.setPipeline(update);
    pass.setBindGroup(
      0,
      device.createBindGroup({
        layout: update.getBindGroupLayout(0),
        entries: [
          { binding: 1, resource: { buffer: bins } },
          { binding: 2, resource: { buffer: state } },
          { binding: 3, resource: { buffer: limits } },
        ],
      }),
    );
    pass.dispatchWorkgroups(1);
    pass.end();
    draw(
      encoder,
      nlm,
      group(nlm, [source.createView(), blank.createView(), { buffer: state }]),
      denoised,
    );
    draw(encoder, smooth, group(smooth, [denoised.createView()]), smoothed);
    device.queue.submit([encoder.finish()]);

    const bytesPerRow = Math.ceil((width * 4) / 256) * 256;
    const finishFrom = async (picture: GPUTexture, pipeline: GPURenderPipeline) => {
      const readback = buffer(
        bytesPerRow * height,
        GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
      );
      const encoder = device.createCommandEncoder();
      draw(
        encoder,
        pipeline,
        group(pipeline, [picture.createView(), { buffer: state }, source.createView()]),
        output,
      );
      encoder.copyTextureToBuffer({ texture: output }, { buffer: readback, bytesPerRow }, [
        width,
        height,
      ]);
      device.queue.submit([encoder.finish()]);
      await readback.mapAsync(GPUMapMode.READ);
      const rows = new Uint8Array(readback.getMappedRange());
      const pixels = new Uint8ClampedArray(width * height * 4);
      for (let y = 0; y < height; y++) {
        pixels.set(rows.subarray(y * bytesPerRow, y * bytesPerRow + width * 4), y * width * 4);
      }
      readback.unmap();
      return encodeJpeg(new ImageData(pixels, width, height));
    };
    const enhanced = await finishFrom(denoised, finish);
    const smoothSkin = await finishFrom(smoothed, finishSmooth);
    return { enhanced, smooth: smoothSkin };
  } finally {
    for (const resource of made) resource.destroy();
  }
}

/** The photo's looks, or null where WebGPU (on real graphics hardware) isn't available. */
export async function applyLooks(photo: Blob): Promise<PhotoLooks | null> {
  if (typeof navigator === "undefined" || !navigator.gpu) return null;
  const release = new AbortController();
  try {
    const device = await acquireDevice(release.signal, () => {});
    if (!device) return null;
    const image = await createImageBitmap(photo);
    try {
      return await render(device, image);
    } finally {
      image.close();
    }
  } catch (error) {
    console.warn("[vibe] could not apply the photo's looks", error);
    return null;
  } finally {
    release.abort();
  }
}
