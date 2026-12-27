// A picture between its pixels.

@group(0) @binding(0) var picture: texture_2d<f32>;

@vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
  let points = array(vec2f(-1, -1), vec2f(3, -1), vec2f(-1, 3));
  return vec4f(points[i], 0, 1);
}

fn at(p: vec2i) -> vec3f {
  let last = vec2i(textureDimensions(picture)) - 1;
  return textureLoad(picture, clamp(p, vec2i(0), last), 0).rgb;
}

fn linear(p: vec2f) -> vec3f {
  let base = vec2i(floor(p));
  let f = fract(p);
  return mix(mix(at(base), at(base + vec2i(1, 0)), f.x),
             mix(at(base + vec2i(0, 1)), at(base + 1), f.x), f.y);
}

// Catmull-Rom: how much a pixel counts that is this far away.
fn weight(distance: f32) -> f32 {
  let t = abs(distance);
  if (t >= 2.0) { return 0.0; }
  if (t <= 1.0) { return ((1.5 * t - 2.5) * t) * t + 1.0; }
  return ((-0.5 * t + 2.5) * t - 4.0) * t + 2.0;
}

fn cubic(p: vec2f) -> vec3f {
  let base = floor(p);
  let f = p - base;
  var sum = vec3f(0);
  var weights = 0.0;
  for (var y = -1; y <= 2; y++) {
    for (var x = -1; x <= 2; x++) {
      let w = weight(f.x - f32(x)) * weight(f.y - f32(y));
      sum += at(vec2i(base) + vec2i(x, y)) * w;
      weights += w;
    }
  }
  return sum / weights;
}

