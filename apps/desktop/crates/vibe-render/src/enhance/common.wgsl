// The start of every shader here: what was measured, and one triangle over the whole target.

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
