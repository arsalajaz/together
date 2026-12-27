// Converts a YUV picture to what the interface can show, in one pass per output plane:
// cropping, turning, scaling and colour conversion.

struct Params {
    // YUV (after subtracting the offsets) to RGB, column by column; w is unused.
    to_rgb_y: vec4f,
    to_rgb_u: vec4f,
    to_rgb_v: vec4f,
    offsets: vec4f,
    // Output uv to source uv: (column 0, column 1) and the translation. Holds crop and rotation.
    uv_matrix: vec4f,
    uv_offset: vec2f,
    // Distance between filter taps in source uv, along the output's x and y axes.
    tap_x: vec2f,
    tap_y: vec2f,
    taps: u32,
    // 0: U and V are separate textures. 1: they are interleaved (NV12). 2: the first one has red,
    // green and blue already.
    planes: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var plane_y: texture_2d<f32>;
@group(0) @binding(2) var plane_u: texture_2d<f32>;
@group(0) @binding(3) var plane_v: texture_2d<f32>;
@group(0) @binding(4) var linear: sampler;

struct Varying {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Varying {
    // One triangle that covers the target.
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    var out: Varying;
    out.position = vec4f(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    let m = params.uv_matrix;
    out.uv = vec2f(m.x * corner.x + m.z * corner.y, m.y * corner.x + m.w * corner.y)
        + params.uv_offset;
    return out;
}

fn sample_yuv(uv: vec2f) -> vec3f {
    if params.planes == 2u {
        return textureSampleLevel(plane_y, linear, uv, 0.0).rgb;
    }
    let y = textureSampleLevel(plane_y, linear, uv, 0.0).r;
    let u = textureSampleLevel(plane_u, linear, uv, 0.0);
    if params.planes == 1u {
        return vec3f(y, u.rg);
    }
    return vec3f(y, u.r, textureSampleLevel(plane_v, linear, uv, 0.0).r);
}

// Averages a grid of taps when the picture is shrunk; a single tap would drop whole lines of a
// shared screen's text.
fn colour(uv: vec2f) -> vec3f {
    var sum = vec3f(0.0);
    let n = params.taps;
    let centre = (f32(n) - 1.0) * 0.5;
    for (var j = 0u; j < n; j++) {
        for (var i = 0u; i < n; i++) {
            let at = uv + (f32(i) - centre) * params.tap_x + (f32(j) - centre) * params.tap_y;
            sum += sample_yuv(at);
        }
    }
    let yuv = sum / f32(n * n) - params.offsets.xyz;
    let rgb = params.to_rgb_y.xyz * yuv.x + params.to_rgb_u.xyz * yuv.y + params.to_rgb_v.xyz * yuv.z;
    return clamp(rgb, vec3f(0.0), vec3f(1.0));
}

@fragment
fn fragment_rgb(in: Varying) -> @location(0) vec4f {
    return vec4f(colour(in.uv), 1.0);
}

// GPUI reads its surfaces as full-range BT.601, whatever the source was.
@fragment
fn fragment_luma(in: Varying) -> @location(0) vec4f {
    return vec4f(dot(colour(in.uv), vec3f(0.299, 0.587, 0.114)), 0.0, 0.0, 1.0);
}

@fragment
fn fragment_chroma(in: Varying) -> @location(0) vec4f {
    let rgb = colour(in.uv);
    let cb = dot(rgb, vec3f(-0.168736, -0.331264, 0.5)) + 0.5;
    let cr = dot(rgb, vec3f(0.5, -0.418688, -0.081312)) + 0.5;
    return vec4f(cb, cr, 0.0, 1.0);
}
