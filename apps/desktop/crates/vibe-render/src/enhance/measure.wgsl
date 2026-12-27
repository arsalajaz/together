// How noisy and how bright a camera's picture is.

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
