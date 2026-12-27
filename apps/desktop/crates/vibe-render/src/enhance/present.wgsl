// A camera's picture without its noise, ready to look at.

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
