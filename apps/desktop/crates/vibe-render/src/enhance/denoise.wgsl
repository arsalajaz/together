// Non-local means. With a blank `previous` (alpha 0), those of a single picture.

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
