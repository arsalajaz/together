// The looks of a photo: `smoothSkin` for one of them, then `finish` for both.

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
