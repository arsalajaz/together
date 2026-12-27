//! Pictures twice as wide and high, by a small neural network.
//!
//! These are the networks of [WebSR](https://github.com/sb2702/websr) that the web app uses, with
//! the same weights (`models/`, under the MIT License). They come from Anime4K and were trained
//! again on camera pictures. A network looks at the picture and says how each of the four new
//! pixels differs from a plain enlargement. The passes here give the same result as the library's
//! with fewer of them: layers that read the same are one pass, and what lies between them is in
//! textures of half the size.

use super::quality::Level;
use super::{EIGHT_BITS, EXACT, buffer, inputs, pass, shader, texture};
use crate::convert::encode;
use serde::Deserialize;
use std::collections::HashMap;
use std::fmt::Write as _;
use wgpu::{BindingResource, BufferUsages, TextureUsages};

#[derive(Deserialize)]
struct Model {
    layers: HashMap<String, Layer>,
}

#[derive(Deserialize)]
struct Layer {
    #[serde(default)]
    weights: Vec<f32>,
    #[serde(default)]
    bias: Vec<f32>,
}

/// How the numbers of a layer are laid out.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Reads the picture, three by three pixels.
    First,
    /// Reads what an earlier layer made, three by three. Each input counts twice: what is above
    /// zero, and what is below.
    Middle,
    /// Reads what all earlier layers made, of one pixel only. The inputs are in groups that were
    /// mixed when the numbers were written down.
    Last { groups: usize },
}

impl Kind {
    /// Matrices per output.
    fn matrices(self, inputs: usize) -> usize {
        match self {
            Self::First => 9,
            Self::Middle => 18 * inputs,
            Self::Last { .. } => 2 * inputs,
        }
    }
}

/// One pass: some layers that read the same.
struct Step {
    pipeline: wgpu::ComputePipeline,
    weights: wgpu::Buffer,
    /// Which of the earlier results it reads. None: the picture.
    reads: Vec<usize>,
    /// How many results it adds.
    makes: usize,
}

/// A network, for pictures of any size.
pub(super) struct Network {
    steps: Vec<Step>,
    enlarge: wgpu::RenderPipeline,
    /// How many of the last results say what changes.
    details: usize,
}

impl Network {
    /// Takes a moment. `None` if there is no such network here.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, level: Level) -> Option<Self> {
        let (model, wide, last): (&[u8], usize, &[&str]) = match level {
            Level::Small => (
                include_bytes!("../../models/cnn-2x-s-rl.json"),
                1,
                &["conv2d_last_tf"],
            ),
            Level::Medium => (
                include_bytes!("../../models/cnn-2x-m-rl.json"),
                1,
                &["conv2d_7_tf", "conv2d_7_tf1", "conv2d_7_tf2"],
            ),
            Level::Large => (
                include_bytes!("../../models/cnn-2x-l-rl.json"),
                2,
                &["conv2d_last_tf", "conv2d_last_tf1", "conv2d_last_tf2"],
            ),
            Level::Original | Level::Filters => return None,
        };
        let model: Model = serde_json::from_slice(model).ok()?;
        let names = |number: usize| -> Vec<String> {
            let name = match number {
                0 => "conv2d_tf".to_owned(),
                number => format!("conv2d_{number}_tf"),
            };
            let more = (1..wide).map(|index| format!("{name}{index}"));
            std::iter::once(name.clone()).chain(more).collect()
        };
        let make = |kind, names: &[String], reads: Vec<usize>| {
            step(device, queue, &model, kind, names, reads)
        };
        let mut steps = vec![make(Kind::First, &names(0), Vec::new())?];
        let deep = if level == Level::Small { 3 } else { 7 };
        for number in 1..deep {
            let before = (number - 1) * wide;
            let reads = (before..before + wide).collect();
            steps.push(make(Kind::Middle, &names(number), reads)?);
        }
        let last: Vec<_> = last.iter().map(|name| (*name).to_owned()).collect();
        steps.push(if level == Level::Small {
            make(Kind::Middle, &last, vec![deep - 1])?
        } else {
            // First the first results of all layers, then the second ones.
            let of = |group: usize| (0..deep).map(move |number| number * wide + group);
            let reads = (0..wide).flat_map(of).collect();
            make(Kind::Last { groups: wide }, &last, reads)?
        });
        let enlarge = shader(device, enlarging(last.len()));
        Some(Self {
            steps,
            enlarge: pass(device, &enlarge, "fragment", [EIGHT_BITS], &[]),
            details: last.len(),
        })
    }
}

fn step(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    model: &Model,
    kind: Kind,
    names: &[String],
    reads: Vec<usize>,
) -> Option<Step> {
    let matrices = kind.matrices(reads.len());
    let mut numbers = Vec::new();
    for name in names {
        let weights = &model.layers.get(name)?.weights;
        if weights.len() != matrices * 16 {
            return None;
        }
        numbers.extend_from_slice(weights);
    }
    for name in names {
        let bias = &model.layers.get(name)?.bias;
        if bias.len() != 4 {
            return None;
        }
        numbers.extend_from_slice(bias);
    }
    let numbers: &[u8] = bytemuck::cast_slice(&numbers);
    let weights = buffer(
        device,
        numbers.len() as u64,
        BufferUsages::UNIFORM | BufferUsages::COPY_DST,
    );
    queue.write_buffer(&weights, 0, numbers);
    let module = shader(device, convolution(kind, reads.len(), names.len()));
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("network"),
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    Some(Step {
        pipeline,
        weights,
        reads,
        makes: names.len(),
    })
}

/// The program of one pass.
fn convolution(kind: Kind, inputs: usize, outputs: usize) -> String {
    let matrices = kind.matrices(inputs);
    let textures = inputs.max(1);
    let mut code = format!(
        "struct Weights {{ matrices: array<mat4x4f, {}>, bias: array<vec4f, {outputs}> }}\n\
         @group(0) @binding(0) var<uniform> weights: Weights;\n",
        matrices * outputs
    );
    let mut line = |text: String| {
        let _ = writeln!(code, "{text}");
    };
    for index in 0..textures {
        let binding = index + 1;
        line(format!(
            "@group(0) @binding({binding}) var input{index}: texture_2d<f32>;"
        ));
    }
    for index in 0..outputs {
        let binding = index + 1 + textures;
        line(format!(
            "@group(0) @binding({binding}) \
             var output{index}: texture_storage_2d<rgba16float, write>;"
        ));
    }
    line(
        "@compute @workgroup_size(8, 8)\n\
         fn main(@builtin(global_invocation_id) id: vec3u) {\n\
         let size = vec2i(textureDimensions(input0));\n\
         let here = vec2i(id.xy);\n\
         if (any(here >= size)) { return; }"
            .into(),
    );
    for output in 0..outputs {
        line(format!("var sum{output} = weights.bias[{output}];"));
    }
    let around = "for (var i = 0; i < 9; i++) {\nlet at = here + vec2i(i / 3 - 1, i % 3 - 1);";
    match kind {
        Kind::First => {
            line(around.into());
            line("let v = textureLoad(input0, clamp(at, vec2i(0), size - 1), 0);".into());
            for output in 0..outputs {
                let first = output * matrices;
                line(format!("sum{output} += weights.matrices[{first} + i] * v;"));
            }
            line("}".into());
        }
        Kind::Middle => {
            line(around.into());
            // Beyond the edge is nothing.
            line("if (any(at < vec2i(0)) || any(at >= size)) { continue; }".into());
            for input in 0..inputs {
                line(format!("let v{input} = textureLoad(input{input}, at, 0);"));
                for output in 0..outputs {
                    let above = output * matrices + 9 * input;
                    let below = above + 9 * inputs;
                    line(format!(
                        "sum{output} += weights.matrices[{above} + i] * max(v{input}, vec4f(0)) \
                         + weights.matrices[{below} + i] * max(-v{input}, vec4f(0));"
                    ));
                }
            }
            line("}".into());
        }
        Kind::Last { groups } => {
            let deep = inputs / groups;
            for input in 0..inputs {
                let (group, number) = (input / deep, input % deep);
                line(format!(
                    "let v{input} = textureLoad(input{input}, here, 0);"
                ));
                for output in 0..outputs {
                    let above = output * matrices + 2 * groups * number + group;
                    let below = above + groups;
                    line(format!(
                        "sum{output} += weights.matrices[{above}] * max(v{input}, vec4f(0)) \
                         + weights.matrices[{below}] * max(-v{input}, vec4f(0));"
                    ));
                }
            }
        }
    }
    for output in 0..outputs {
        line(format!("textureStore(output{output}, here, sum{output});"));
    }
    line("}".into());
    code
}

/// The last pass: an enlarged picture, and what the network adds to it. The small network has one
/// number for all three colours.
fn enlarging(details: usize) -> String {
    let mut code = include_str!("enlarge.wgsl").to_owned();
    for index in 0..details {
        let binding = index + 1;
        let _ = writeln!(
            code,
            "@group(0) @binding({binding}) var detail{index}: texture_2d<f32>;"
        );
    }
    let (plain, detail) = if details == 1 {
        ("linear", "vec3f(textureLoad(detail0, here, 0)[which])")
    } else {
        (
            "cubic",
            "vec3f(textureLoad(detail0, here, 0)[which], textureLoad(detail1, here, 0)[which], \
             textureLoad(detail2, here, 0)[which])",
        )
    };
    let _ = write!(
        code,
        "@fragment fn fragment(@builtin(position) pixel: vec4f) -> @location(0) vec4f {{\n\
         let p = vec2i(pixel.xy);\n\
         let here = p / 2;\n\
         let which = (p.x & 1) + 2 * (p.y & 1);\n\
         return vec4f({plain}(pixel.xy * 0.5 - 0.5) + {detail}, 1);\n}}\n"
    );
    code
}

/// What a network needs for one video whose pictures have one size.
pub(super) struct Upscaler {
    size: (u32, u32),
    steps: Vec<wgpu::BindGroup>,
    enlarge: wgpu::BindGroup,
    pub result: wgpu::Texture,
}

impl Upscaler {
    pub fn new(device: &wgpu::Device, network: &Network, picture: &wgpu::Texture) -> Self {
        let size = (picture.width(), picture.height());
        let view = |texture: &wgpu::Texture| texture.create_view(&Default::default());
        let picture = view(picture);
        let mut results: Vec<wgpu::TextureView> = Vec::new();
        let mut steps = Vec::new();
        let usage = TextureUsages::TEXTURE_BINDING;
        for step in &network.steps {
            let made: Vec<_> = (0..step.makes)
                .map(|_| texture(device, size, EXACT, usage | TextureUsages::STORAGE_BINDING))
                .map(|texture| view(&texture))
                .collect();
            let reads: Vec<_> = if step.reads.is_empty() {
                vec![&picture]
            } else {
                step.reads.iter().map(|index| &results[*index]).collect()
            };
            let mut resources = vec![(0, step.weights.as_entire_binding())];
            let views = reads.into_iter().chain(&made).zip(1..);
            resources
                .extend(views.map(|(view, number)| (number, BindingResource::TextureView(view))));
            let layout = step.pipeline.get_bind_group_layout(0);
            steps.push(inputs(device, layout, &resources));
            results.extend(made);
        }
        let details = &results[results.len() - network.details..];
        let views = std::iter::once(&picture).chain(details).zip(0..);
        let resources: Vec<_> = views
            .map(|(view, number)| (number, BindingResource::TextureView(view)))
            .collect();
        Self {
            size,
            steps,
            enlarge: inputs(device, network.enlarge.get_bind_group_layout(0), &resources),
            result: texture(
                device,
                (size.0 * 2, size.1 * 2),
                EIGHT_BITS,
                usage | TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            ),
        }
    }

    pub fn run(&self, encoder: &mut wgpu::CommandEncoder, network: &Network) {
        let mut thinking = encoder.begin_compute_pass(&Default::default());
        let (width, height) = self.size;
        for (step, inputs) in network.steps.iter().zip(&self.steps) {
            thinking.set_pipeline(&step.pipeline);
            thinking.set_bind_group(0, inputs, &[]);
            thinking.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
        }
        drop(thinking);
        encode(encoder, &self.result, &network.enlarge, &self.enlarge);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::extent;
    use crate::gpu::Device;

    const SIZE: (u32, u32) = (48, 32);

    /// Soft shapes, hard edges, colours and a little texture.
    fn picture() -> Vec<u8> {
        let mut rgba = Vec::new();
        for y in 0..SIZE.1 as i32 {
            for x in 0..SIZE.0 as i32 {
                let is_inside = (x - 20).pow(2) + (y - 18).pow(2) < 120;
                let is_stripe = (x + 2 * y) % 11 < 3;
                let grain = ((x * 7 + y * 13) % 5) * 4;
                let red = if is_inside { 220 - grain } else { 40 + x * 2 };
                let green = if is_stripe { 200 - y } else { 70 + y * 3 };
                let blue = if is_inside {
                    90 + x
                } else {
                    160 - 2 * y + grain
                };
                rgba.extend([red, green, blue, 255].map(|value| value as u8));
            }
        }
        rgba
    }

    fn enlarged(gpu: &Device, level: Level) -> Vec<u8> {
        let (device, queue) = (&gpu.device, &gpu.queue);
        let network = Network::new(device, queue, level).expect("the network");
        let usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
        let source = texture(device, SIZE, EIGHT_BITS, usage);
        let rows = |stride| wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(stride),
            rows_per_image: None,
        };
        let (from, small) = (source.as_image_copy(), extent(SIZE.0, SIZE.1));
        queue.write_texture(from, &picture(), rows(SIZE.0 * 4), small);
        let upscaler = Upscaler::new(device, &network, &source);
        let (width, height) = (SIZE.0 * 2, SIZE.1 * 2);
        let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let copy = buffer(
            device,
            u64::from(stride * height),
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        );
        let mut encoder = device.create_command_encoder(&Default::default());
        upscaler.run(&mut encoder, &network);
        let to = wgpu::TexelCopyBufferInfo {
            buffer: &copy,
            layout: rows(stride),
        };
        let result = upscaler.result.as_image_copy();
        encoder.copy_texture_to_buffer(result, to, extent(width, height));
        queue.submit([encoder.finish()]);
        copy.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let waited = device.poll(wgpu::PollType::wait_indefinitely());
        waited.expect("the graphics card");
        assert_eq!(gpu.lost.why(), None, "{level:?} on {}", gpu.info.name);
        let mapped = copy.slice(..).get_mapped_range().expect("the pixels");
        let lines = mapped.chunks(stride as usize);
        let pixels = lines.flat_map(|line| line[..width as usize * 4].chunks(4));
        pixels.flat_map(|pixel| pixel[..3].to_vec()).collect()
    }

    /// `tests/websr` has what the library itself makes of the same picture in Chrome.
    #[test]
    fn the_networks_do_the_same_as_those_of_the_web_app() {
        let gpu = Device::open().expect("a graphics card");
        let expected: [(Level, &[u8]); 3] = [
            (
                Level::Small,
                include_bytes!("../../tests/websr/enlarged-s.rgb"),
            ),
            (
                Level::Medium,
                include_bytes!("../../tests/websr/enlarged-m.rgb"),
            ),
            (
                Level::Large,
                include_bytes!("../../tests/websr/enlarged-l.rgb"),
            ),
        ];
        let plain = Level::Filters;
        assert!(Network::new(&gpu.device, &gpu.queue, plain).is_none());
        for (level, expected) in expected {
            let made = enlarged(&gpu, level);
            assert_eq!(made.len(), expected.len());
            let off: Vec<_> = made
                .iter()
                .zip(expected)
                .map(|(made, wanted)| made.abs_diff(*wanted))
                .collect();
            let inside = off.chunks(SIZE.0 as usize * 6).skip(8).take(48);
            let inside = inside.flat_map(|line| &line[24..line.len() - 24]);
            let most_inside = inside.copied().max().unwrap_or_default();
            // At the edges, the small one of the library reads pixels of the next line.
            assert!(most_inside <= 2, "{level:?}: off by {most_inside}");
        }
    }
}
