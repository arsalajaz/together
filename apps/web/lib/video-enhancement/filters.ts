/// <reference types="@webgpu/types" />

/**
 * One pass over the decoded or WebSR image. Save the clean, unsharpened result separately
 * for the next frame so sharpening never feeds back into itself.
 */
const shader = /* wgsl */ `
override webcam: f32 = 0.0;
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var previous: texture_2d<f32>;

@vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
  let points = array(vec2f(-1, -1), vec2f(3, -1), vec2f(-1, 3));
  return vec4f(points[i], 0, 1);
}

fn sampleAt(p: vec2i) -> vec3f {
  let last = vec2i(textureDimensions(picture)) - 1;
  return textureLoad(picture, clamp(p, vec2i(0), last), 0).rgb;
}

fn luma(c: vec3f) -> f32 {
  return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

struct Output {
  @location(0) display: vec4f,
  @location(1) history: vec4f,
}

@fragment fn fragment(@builtin(position) pixel: vec4f) -> Output {
  let p = vec2i(pixel.xy);
  let c = sampleAt(p);
  let neighbors = array(sampleAt(p + vec2i(-1, 0)), sampleAt(p + vec2i(1, 0)),
                        sampleAt(p + vec2i(0, -1)), sampleAt(p + vec2i(0, 1)));
  var lo = luma(c);
  var hi = lo;
  var sum = c * 4.0;
  var weight = 4.0;
  var blur = vec3f(0);
  // Smooth small variations and weak block boundaries without blurring across edges.
  for (var i = 0; i < 4; i++) {
    let n = neighbors[i];
    let w = 1.0 - smoothstep(0.018, 0.085, distance(c, n));
    sum += w * n;
    weight += w;
    blur += n * 0.25;
    lo = min(lo, luma(n));
    hi = max(hi, luma(n));
  }
  var spatial = sum / weight;
  if (webcam > 0.0) {
    // Suppress low-light colour speckles more than fine luminance detail.
    let delta = blur - spatial;
    let flat = 1.0 - smoothstep(0.02, 0.12, hi - lo);
    spatial += (delta - vec3f(luma(delta))) * (0.36 * flat);
  }
  let old = textureLoad(previous, p, 0);
  // Alpha is zero on a fresh history texture. Reject motion and scene changes per pixel.
  let still = old.a * (1.0 - smoothstep(0.012, 0.07, distance(spatial, old.rgb)));
  let clean = mix(spatial, old.rgb, still * mix(0.34, 0.48, webcam));

  // Limit luminance detail to the local range to avoid halos on subtitles and text.
  let contrast = hi - lo;
  // On webcams, give defined features more emphasis than faint skin texture.
  let gain = mix(0.46, 0.32, webcam) * smoothstep(mix(0.025, 0.05, webcam), 0.10, contrast)
             * (1.0 - smoothstep(0.4, 0.9, contrast));
  let y = luma(clean);
  let detail = clamp((y - luma(blur)) * gain, lo - y, hi - y);
  // Gently lift dim midtones while preserving blacks and highlights. Apply once,
  // after temporal filtering, so the exposure never accumulates over time.
  let lift = webcam * 0.36 * y * (1.0 - y) * (1.0 - y);
  let display = mix(clean, vec3f(1), lift) + vec3f(detail);
  return Output(vec4f(display, 1), vec4f(clean, 1));
}
`;

export async function createFilters(device: GPUDevice, format: GPUTextureFormat, webcam: boolean) {
  const shaderModule = device.createShaderModule({ code: shader });
  const pipeline = await device.createRenderPipelineAsync({
    layout: "auto",
    vertex: { module: shaderModule, entryPoint: "vertex" },
    fragment: {
      module: shaderModule,
      entryPoint: "fragment",
      constants: { webcam: Number(webcam) },
      targets: [{ format }, { format }],
    },
  });

  return (size: GPUExtent3D) => {
    const texture = () =>
      device.createTexture({
        size,
        format,
        usage:
          GPUTextureUsage.TEXTURE_BINDING |
          GPUTextureUsage.RENDER_ATTACHMENT |
          GPUTextureUsage.COPY_DST,
      });
    const picture = texture();
    const history = [texture(), texture()] as const;
    const views = [history[0].createView(), history[1].createView()] as const;
    const current = picture.createView();
    const groups = views.map((view) =>
      device.createBindGroup({
        layout: pipeline.getBindGroupLayout(0),
        entries: [
          { binding: 0, resource: current },
          { binding: 1, resource: view },
        ],
      }),
    );
    let index = 0;

    return {
      picture,
      draw(target: GPUTexture) {
        const encoder = device.createCommandEncoder();
        const pass = encoder.beginRenderPass({
          colorAttachments: [target.createView(), views[1 - index]!].map((view) => ({
            view,
            loadOp: "clear",
            storeOp: "store",
          })),
        });
        pass.setPipeline(pipeline);
        pass.setBindGroup(0, groups[index]!);
        pass.draw(3);
        pass.end();
        device.queue.submit([encoder.finish()]);
        index = 1 - index;
      },
      destroy() {
        picture.destroy();
        for (const t of history) t.destroy();
      },
    };
  };
}
