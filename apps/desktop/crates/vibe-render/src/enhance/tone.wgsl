// An ordered dither against banding, and the exposure gain.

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
