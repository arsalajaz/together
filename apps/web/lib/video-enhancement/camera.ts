/// <reference types="@webgpu/types" />

/**
 * Webcam enhancement for incoming call video, all on the GPU and without read-backs:
 *
 * 1. Measure the decoded frame. Noise: the spread of the flattest quarter of 8x8 blocks
 *    (compression leaves real camera noise as soft blotches there). Brightness: the median of a
 *    centre-weighted histogram. Both are smoothed over time in a small storage buffer.
 * 2. Denoise with non-local means at the decoded size, using the previous result as extra
 *    candidates: grain the encoder froze or refreshed averages out, while edges and motion don't
 *    match and are kept. The strength follows the measured noise, capped by resolution because
 *    a downscaled, low-bitrate stream has little camera noise left and more detail per pixel.
 * 3. Brighten dim pictures with a gain in linear light that keeps black and white in place.
 *    Well-exposed pictures are left alone.
 *
 * The result goes to the canvas, or as an 8-bit ImageBitmap to WebSR for upscaling.
 */

/** Noise level for the non-local means, from the 25th percentile of block spread. */
export const NOISE_GAIN = 4.5;

/** Strength cap in 8-bit levels: full strength at 720p, light at 440 lines and below. */
export function noiseCap(height: number) {
  return Math.min(6, Math.max(2, (height - 300) / 70));
}

/** The measurements' layout, and a vertex shader covering the target with one triangle. */
export const common = /* wgsl */ `
struct Stats {
  noise: f32,
  stops: f32,
  ready: f32,
  median: f32,
}

@vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
  let points = array(vec2f(-1, -1), vec2f(3, -1), vec2f(-1, 3));
  return vec4f(points[i], 0, 1);
}
`;

/** Measures noise and brightness (`measure` per block, then `update`); photo looks reuse it. */
export const statsShader = /* wgsl */ `
${common}
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> bins: array<atomic<u32>, 128>;
@group(0) @binding(2) var<storage, read_write> stats: Stats;
@group(0) @binding(3) var<uniform> limits: vec4f;

// One invocation per 8x8 block.
@compute @workgroup_size(8, 8)
fn measure(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(source);
  let origin = vec2i(id.xy * 8u);
  if (any(vec2u(origin + 8) > size)) { return; }
  var v: array<f32, 64>;
  var sum = 0.0;
  var sx = 0.0;
  var sy = 0.0;
  var bright = 0.0;
  for (var i = 0; i < 64; i++) {
    let c = textureLoad(source, origin + vec2i(i % 8, i / 8), 0).rgb;
    v[i] = dot(c, vec3f(0.299, 0.587, 0.114)) * 255.0;
    bright += dot(c, vec3f(0.2126, 0.7152, 0.0722));
    sum += v[i];
    sx += v[i] * (f32(i % 8) - 3.5);
    sy += v[i] * (f32(i / 8) - 3.5);
  }
  // Spread around a fitted plane, so a smooth gradient doesn't count as noise.
  let mean = sum / 64.0;
  let gx = sx / 336.0;
  let gy = sy / 336.0;
  var err = 0.0;
  for (var i = 0; i < 64; i++) {
    let r = v[i] - (mean + gx * (f32(i % 8) - 3.5) + gy * (f32(i / 8) - 3.5));
    err += r * r;
  }
  atomicAdd(&bins[min(u32(sqrt(err / 61.0) * 8.0), 63u)], 1u);
  // Mean brightness in 64 bins, counting more near the middle, where a face usually is.
  let d = (vec2f(origin) + 4.0) / vec2f(size) - 0.5;
  let weight = 1u + u32(3.0 * exp(-dot(d, d) * 8.0) + 0.5);
  atomicAdd(&bins[64u + min(u32(bright / 64.0 * 64.0), 63u)], weight);
}

@compute @workgroup_size(1)
fn update() {
  var noiseTotal = 0u;
  var lightTotal = 0u;
  var counts: array<u32, 128>;
  for (var i = 0u; i < 128u; i++) {
    counts[i] = atomicExchange(&bins[i], 0u);
    if (i < 64u) { noiseTotal += counts[i]; } else { lightTotal += counts[i]; }
  }
  if (noiseTotal == 0u || lightTotal == 0u) { return; }

  // The 25th percentile of block spread, in 8-bit levels.
  let quarter = (noiseTotal + 3u) / 4u;
  var seen = 0u;
  var quiet = 8.0;
  for (var i = 0u; i < 64u; i++) {
    seen += counts[i];
    if (seen >= quarter) {
      quiet = (f32(i) + 0.5) / 8.0;
      break;
    }
  }

  let half = lightTotal / 2u;
  seen = 0u;
  var median = 0.5;
  for (var i = 0u; i < 64u; i++) {
    let c = counts[64u + i];
    if (seen + c >= half) {
      median = (f32(i) + (f32(half - seen) + 0.5) / f32(max(c, 1u))) / 64.0;
      break;
    }
    seen += c;
  }

  let noise = clamp(limits.x * quiet, 1.0, limits.y);
  // Stops below a target of 0.42, ignoring the first 0.75 so normal rooms stay as they are,
  // then make up 80% of the rest, at most 1.3 stops.
  let stops = clamp((2.2 * log2(0.42 / max(median, 0.02)) - 0.75) * 0.8, 0.0, 1.3);
  if (stats.ready == 0.0) {
    stats = Stats(noise, stops, 1.0, median);
  } else {
    // After a drop in resolution, go straight down to the new cap.
    let level = min(mix(stats.noise, noise, 0.1), limits.y);
    stats = Stats(level, mix(stats.stops, stops, 0.05), 1.0, median);
  }
}
`;

/** Non-local means; with a blank `previous` texture (alpha 0), a single picture's. */
export const denoiseShader = /* wgsl */ `
${common}
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var previous: texture_2d<f32>;
@group(0) @binding(2) var<storage, read> stats: Stats;

const RADIUS = 2;
const STRENGTH = 0.8;
const CHROMA = 2.0;

fn ycocg(c: vec3f) -> vec3f {
  return vec3f(0.25 * c.r + 0.5 * c.g + 0.25 * c.b, 0.5 * (c.r - c.b), 0.5 * c.g - 0.25 * (c.r + c.b));
}

fn rgb(c: vec3f) -> vec3f {
  let t = c.x - c.z;
  return vec3f(t + c.y, c.x + c.z, t - c.y);
}

fn clampTo(t: texture_2d<f32>, p: vec2i) -> vec2i {
  return clamp(p, vec2i(0), vec2i(textureDimensions(t)) - 1);
}

fn luma(t: texture_2d<f32>, p: vec2i) -> f32 {
  return dot(textureLoad(t, clampTo(t, p), 0).rgb, vec3f(0.25, 0.5, 0.25));
}

fn colour(t: texture_2d<f32>, p: vec2i) -> vec3f {
  return ycocg(textureLoad(t, clampTo(t, p), 0).rgb);
}

@fragment fn fragment(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
  let p = vec2i(pixel.xy);
  let sigma = stats.noise / 255.0;
  let h2 = max(STRENGTH * STRENGTH * sigma * sigma, 1e-8);
  // Two noisy patches of the same thing still differ by about twice the noise variance.
  let expected = 2.0 * sigma * sigma;
  var center: array<f32, 9>;
  for (var k = 0; k < 9; k++) { center[k] = luma(source, p + vec2i(k % 3 - 1, k / 3 - 1)); }
  var sum = vec3f(0);
  var weights = vec3f(0);
  for (var dy = -RADIUS; dy <= RADIUS; dy++) {
    for (var dx = -RADIUS; dx <= RADIUS; dx++) {
      let q = p + vec2i(dx, dy);
      var d2 = 0.0;
      for (var k = 0; k < 9; k++) {
        let e = luma(source, q + vec2i(k % 3 - 1, k / 3 - 1)) - center[k];
        d2 += e * e;
      }
      let d = max(d2 / 9.0 - expected, 0.0);
      let wl = exp(-d / h2);
      let wc = exp(-d / (h2 * CHROMA * CHROMA));
      let v = colour(source, q);
      sum += vec3f(wl * v.x, wc * v.yz);
      weights += vec3f(wl, wc, wc);
    }
  }
  // The previous result has little noise left, so a match there is worth more. Alpha is
  // zero in a new history texture.
  if (textureLoad(previous, p, 0).a > 0.0) {
    for (var dy = -1; dy <= 1; dy++) {
      for (var dx = -1; dx <= 1; dx++) {
        let q = p + vec2i(dx, dy);
        var d2 = 0.0;
        for (var k = 0; k < 9; k++) {
          let e = luma(previous, q + vec2i(k % 3 - 1, k / 3 - 1)) - center[k];
          d2 += e * e;
        }
        let d = max(d2 / 9.0 - 0.5 * expected, 0.0);
        let wl = exp(-d / h2);
        let wc = exp(-d / (h2 * CHROMA * CHROMA));
        let v = colour(previous, q);
        sum += vec3f(wl * v.x, wc * v.yz);
        weights += vec3f(wl, wc, wc);
      }
    }
  }
  return vec4f(rgb(sum / weights), 1.0);
}
`;

/** An ordered dither against banding, and the exposure gain. */
export const tone = /* wgsl */ `
fn bayer(p: vec2u) -> f32 {
  let m = array(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
  return (m[(p.y & 3u) * 4u + (p.x & 3u)] + 0.5) / 16.0 - 0.5;
}

// A gain in linear light that rolls off towards white: black stays black, white stays white,
// and hue is kept by scaling all channels together.
fn expose(c: vec3f, gain: f32) -> vec3f {
  let linear = pow(max(c, vec3f(0)), vec3f(2.2));
  let y = dot(linear, vec3f(0.2126, 0.7152, 0.0722));
  let lifted = y * gain / (1.0 + (gain - 1.0) * y);
  var o = linear * (lifted / max(y, 1e-6));
  let peak = max(o.r, max(o.g, o.b));
  if (peak > 1.0) { o = vec3f(lifted) + (o - vec3f(lifted)) * ((1.0 - lifted) / max(peak - lifted, 1e-6)); }
  return pow(max(o, vec3f(0)), vec3f(1.0 / 2.2));
}
`;

const outputShader = /* wgsl */ `
${common}
${tone}
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> stats: Stats;

// The denoised picture to 8 bits, brightened if dim, with an ordered dither against banding.
@fragment fn present(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
  let p = vec2i(pixel.xy);
  var c = textureLoad(picture, p, 0).rgb;
  let gain = exp2(stats.stops);
  if (gain > 1.01) { c = expose(c, gain); }
  return vec4f(c + bayer(vec2u(p)) / 255.0, 1.0);
}

// WebSR's output, already brightened and 8-bit.
@fragment fn copy(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
  return vec4f(textureLoad(picture, vec2i(pixel.xy), 0).rgb, 1.0);
}
`;

export async function createCamera(device: GPUDevice, format: GPUTextureFormat) {
  const stats = device.createShaderModule({ code: statsShader });
  const denoise = device.createShaderModule({ code: denoiseShader });
  const output = device.createShaderModule({ code: outputShader });
  const render = (module: GPUShaderModule, entryPoint: string, target: GPUTextureFormat) =>
    device.createRenderPipelineAsync({
      layout: "auto",
      vertex: { module, entryPoint: "vertex" },
      fragment: { module, entryPoint, targets: [{ format: target }] },
    });
  const [measure, update, nlm, present, copy] = await Promise.all([
    device.createComputePipelineAsync({
      layout: "auto",
      compute: { module: stats, entryPoint: "measure" },
    }),
    device.createComputePipelineAsync({
      layout: "auto",
      compute: { module: stats, entryPoint: "update" },
    }),
    render(denoise, "fragment", "rgba16float"),
    render(output, "present", format),
    render(output, "copy", format),
  ]);

  // The measurements outlive resolution changes, so a new size keeps the same exposure.
  const bins = device.createBuffer({ size: 128 * 4, usage: GPUBufferUsage.STORAGE });
  const state = device.createBuffer({ size: 16, usage: GPUBufferUsage.STORAGE });
  const limits = device.createBuffer({
    size: 16,
    usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST,
  });
  const updateGroup = device.createBindGroup({
    layout: update.getBindGroupLayout(0),
    entries: [
      { binding: 1, resource: { buffer: bins } },
      { binding: 2, resource: { buffer: state } },
      { binding: 3, resource: { buffer: limits } },
    ],
  });

  function draw(
    encoder: GPUCommandEncoder,
    pipeline: GPURenderPipeline,
    group: GPUBindGroup,
    target: GPUTexture,
  ) {
    const pass = encoder.beginRenderPass({
      colorAttachments: [{ view: target.createView(), loadOp: "clear", storeOp: "store" }],
    });
    pass.setPipeline(pipeline);
    pass.setBindGroup(0, group);
    pass.draw(3);
    pass.end();
  }

  return (width: number, height: number) => {
    device.queue.writeBuffer(limits, 0, new Float32Array([NOISE_GAIN, noiseCap(height), 0, 0]));
    const texture = (textureFormat: GPUTextureFormat, usage: number) =>
      device.createTexture({ size: [width, height], format: textureFormat, usage });
    const source = texture(
      "rgba8unorm",
      GPUTextureUsage.TEXTURE_BINDING |
        GPUTextureUsage.RENDER_ATTACHMENT |
        GPUTextureUsage.COPY_DST,
    );
    const history = [0, 1].map(() =>
      texture("rgba16float", GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.RENDER_ATTACHMENT),
    );
    const measureGroup = device.createBindGroup({
      layout: measure.getBindGroupLayout(0),
      entries: [
        { binding: 0, resource: source.createView() },
        { binding: 1, resource: { buffer: bins } },
      ],
    });
    const nlmGroups = [0, 1].map((i) =>
      device.createBindGroup({
        layout: nlm.getBindGroupLayout(0),
        entries: [
          { binding: 0, resource: source.createView() },
          { binding: 1, resource: history[i]!.createView() },
          { binding: 2, resource: { buffer: state } },
        ],
      }),
    );
    const presentGroups = history.map((t) => presentGroup(t));
    let index = 0;
    let handoff: { canvas: OffscreenCanvas; context: GPUCanvasContext } | null | undefined;
    let finishing: { picture: GPUTexture; raw: boolean; group: GPUBindGroup } | undefined;

    function presentGroup(picture: GPUTexture) {
      return device.createBindGroup({
        layout: present.getBindGroupLayout(0),
        entries: [
          { binding: 0, resource: picture.createView() },
          { binding: 1, resource: { buffer: state } },
        ],
      });
    }

    function presentTo(target: GPUTexture) {
      const encoder = device.createCommandEncoder();
      draw(encoder, present, presentGroups[index]!, target);
      device.queue.submit([encoder.finish()]);
    }

    function openHandoff() {
      try {
        const canvas = new OffscreenCanvas(width, height);
        const context = canvas.getContext("webgpu");
        if (!context) return null;
        context.configure({ device, format, alphaMode: "opaque" });
        return { canvas, context };
      } catch {
        return null;
      }
    }

    return {
      /** Copy each decoded frame here before calling denoise(). */
      source,
      denoise() {
        const encoder = device.createCommandEncoder();
        const compute = encoder.beginComputePass();
        compute.setPipeline(measure);
        compute.setBindGroup(0, measureGroup);
        compute.dispatchWorkgroups(Math.ceil(width / 64), Math.ceil(height / 64));
        compute.setPipeline(update);
        compute.setBindGroup(0, updateGroup);
        compute.dispatchWorkgroups(1);
        compute.end();
        // Read the last result as history and write the new one over the older texture.
        draw(encoder, nlm, nlmGroups[index]!, history[1 - index]!);
        device.queue.submit([encoder.finish()]);
        index = 1 - index;
      },
      /** The denoised, brightened picture on the canvas at the decoded size. */
      present: presentTo,
      /** The same picture as an 8-bit bitmap for WebSR, or null if this browser can't make one. */
      bitmap(): ImageBitmap | null {
        if (handoff === undefined) handoff = openHandoff();
        if (!handoff) return null;
        presentTo(handoff.context.getCurrentTexture());
        return handoff.canvas.transferToImageBitmap();
      },
      /** WebSR's output on the canvas. Brighten it here only if it upscaled the raw video. */
      finish(picture: GPUTexture, target: GPUTexture, raw: boolean) {
        if (finishing?.picture !== picture || finishing.raw !== raw) {
          const group = raw
            ? presentGroup(picture)
            : device.createBindGroup({
                layout: copy.getBindGroupLayout(0),
                entries: [{ binding: 0, resource: picture.createView() }],
              });
          finishing = { picture, raw, group };
        }
        const encoder = device.createCommandEncoder();
        draw(encoder, raw ? present : copy, finishing.group, target);
        device.queue.submit([encoder.finish()]);
      },
      destroy() {
        source.destroy();
        for (const t of history) t.destroy();
        handoff?.context.unconfigure();
      },
    };
  };
}

export type CameraBuffers = ReturnType<Awaited<ReturnType<typeof createCamera>>>;
