// One pass over a shared screen, as large as it came or from a network.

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
  let spatial = sum / weight;
  let old = textureLoad(previous, p, 0);
  // Alpha is zero on a fresh history texture. Reject motion and scene changes per pixel.
  let still = old.a * (1.0 - smoothstep(0.012, 0.07, distance(spatial, old.rgb)));
  let clean = mix(spatial, old.rgb, still * 0.34);

  // Limit luminance detail to the local range to avoid halos on subtitles and text.
  let contrast = hi - lo;
  let gain = 0.46 * smoothstep(0.025, 0.10, contrast) * (1.0 - smoothstep(0.4, 0.9, contrast));
  let y = luma(clean);
  let detail = clamp((y - luma(blur)) * gain, lo - y, hi - y);
  let display = clean + vec3f(detail);
  return Output(vec4f(display, 1), vec4f(clean, 1));
}
