//! From HDR light to the picture on screen: temporal antialiasing, bloom,
//! automatic exposure and a filmic curve.

use bytemuck::{Pod, Zeroable};

use crate::gpu::{Gpu, HDR_FORMAT, texture_entry};
use crate::renderer::{Globals, Targets, color_pass};

type Size = (u32, u32);

const BLOOM_LEVELS: usize = 6;
/// The bloom level the exposure meter reads, about a thirtieth of the screen's size.
const METER_LEVEL: usize = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Resolve {
    size: [f32; 2],
    still: f32,
    reset: f32,
}

pub struct Post {
    /// 0 while live. Counting up from 1 averages that many frames of a frozen scene.
    pub still: u32,
    /// Forget the past: after a cut, or when exposure should not drift.
    pub cut: bool,
    /// Brighter or darker, in stops.
    pub exposure_bias: f32,
    /// 1 beside something that only the sun and the planet light: hold the exposure for sunlight.
    pub sunlit: f32,
    resolve_uniform: wgpu::Buffer,
    meter_uniform: wgpu::Buffer,
    exposure: wgpu::Buffer,
    sampler: wgpu::Sampler,
    resolve_layout: wgpu::BindGroupLayout,
    bloom_layout: wgpu::BindGroupLayout,
    meter_layout: wgpu::BindGroupLayout,
    tone_layout: wgpu::BindGroupLayout,
    resolve: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    meter: wgpu::ComputePipeline,
    tone: wgpu::RenderPipeline,
    enlarge: wgpu::RenderPipeline,
    output: wgpu::TextureFormat,
    screen: Screen,
    frame: usize,
    last_time: f64,
}

/// Images and bindings that depend on the screen size. Pairs alternate every frame.
struct Screen {
    size: Size,
    /// The finished picture and what `enlarge` reads, when the window has more pixels than it.
    picture: Option<(wgpu::TextureView, wgpu::BindGroup)>,
    history: [wgpu::TextureView; 2],
    bloom: Vec<wgpu::TextureView>,
    /// Reads history n, writes the other.
    resolve: [wgpu::BindGroup; 2],
    /// Reads the image just resolved.
    first_down: [wgpu::BindGroup; 2],
    /// Reads bloom level n.
    sample: Vec<wgpu::BindGroup>,
    meter: wgpu::BindGroup,
    tone: [wgpu::BindGroup; 2],
}

fn buffer_entry(binding: u32, stages: wgpu::ShaderStages, ty: wgpu::BufferBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: stages,
        ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

impl Post {
    /// `sizes` are those of the picture, which may be larger than the drawn image, and of the window,
    /// which may be larger still. `output` is an sRGB format, so the shader writes linear colour.
    pub fn new(
        gpu: &Gpu,
        globals: &Globals,
        targets: &Targets,
        sizes: (Size, Size),
        output: wgpu::TextureFormat,
    ) -> Self {
        let buffer = |label, size, usage| {
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let layout = |label, entries: &[_]| {
            gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries })
        };
        let float = wgpu::TextureSampleType::Float { filterable: true };
        let (fragment, compute) = (wgpu::ShaderStages::FRAGMENT, wgpu::ShaderStages::COMPUTE);
        let uniform = wgpu::BufferBindingType::Uniform;
        let storage = |read_only| wgpu::BufferBindingType::Storage { read_only };
        let resolve_layout = layout(
            "resolve",
            &[
                buffer_entry(0, fragment, uniform),
                texture_entry(1, float),
                texture_entry(2, wgpu::TextureSampleType::Depth),
                texture_entry(3, float),
                sampler_entry(4),
                buffer_entry(5, fragment, storage(true)),
            ],
        );
        let bloom_layout = layout("bloom", &[texture_entry(0, float), sampler_entry(1)]);
        let meter_layout = layout(
            "exposure",
            &[
                buffer_entry(0, compute, uniform),
                texture_entry(1, float),
                buffer_entry(2, compute, storage(false)),
            ],
        );
        let tone_layout = layout(
            "tone",
            &[
                texture_entry(0, float),
                texture_entry(1, float),
                sampler_entry(2),
                buffer_entry(3, fragment, storage(true)),
            ],
        );
        let full = |label: &str, source, layout, format, blend| {
            let module = gpu.shader(label, source);
            gpu.fullscreen_pipeline(label, &module, &[&globals.layout, layout], format, blend)
        };
        let resolve = full("resolve", include_str!("shaders/resolve.wgsl"), &resolve_layout, HDR_FORMAT, None);
        let down = full("bloom down", include_str!("shaders/bloom_down.wgsl"), &bloom_layout, HDR_FORMAT, None);
        let up = full(
            "bloom up",
            include_str!("shaders/bloom_up.wgsl"),
            &bloom_layout,
            HDR_FORMAT,
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let tone = full("tone", include_str!("shaders/tone.wgsl"), &tone_layout, output, None);
        let enlarge = full("enlarge", include_str!("shaders/enlarge.wgsl"), &bloom_layout, output, None);
        let module = gpu.shader("exposure", include_str!("shaders/exposure.wgsl"));
        let meter = gpu.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("exposure"),
            layout: Some(&gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("exposure"),
                bind_group_layouts: &[Some(&globals.layout), Some(&meter_layout)],
                ..Default::default()
            })),
            module: &module,
            entry_point: Some("cs"),
            compilation_options: Default::default(),
            cache: None,
        });
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear clamp"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let exposure = buffer("exposure", 16, wgpu::BufferUsages::STORAGE);
        gpu.queue.write_buffer(&exposure, 0, bytemuck::cast_slice(&[0.2f32, -2.3, 0.0, 0.0]));
        let resolve_uniform = buffer("resolve", 16, wgpu::BufferUsages::UNIFORM);
        let meter_uniform = buffer("meter", 16, wgpu::BufferUsages::UNIFORM);
        let screen = Screen::new(
            gpu,
            targets,
            sizes,
            output,
            [&resolve_uniform, &meter_uniform, &exposure],
            &sampler,
            [&resolve_layout, &bloom_layout, &meter_layout, &tone_layout],
            None,
        );
        Self {
            still: 0,
            cut: true,
            exposure_bias: 0.0,
            sunlit: 0.0,
            resolve_uniform,
            meter_uniform,
            exposure,
            sampler,
            resolve_layout,
            bloom_layout,
            meter_layout,
            tone_layout,
            resolve,
            down,
            up,
            meter,
            tone,
            enlarge,
            output,
            screen,
            frame: 0,
            last_time: 0.0,
        }
    }

    pub fn resize(&mut self, gpu: &Gpu, targets: &Targets, sizes: (Size, Size)) {
        // When only the drawn image changes size, what has been gathered so far still fits.
        let kept = (sizes.0 == self.screen.size).then(|| self.screen.history.clone());
        self.cut |= kept.is_none();
        self.screen = Screen::new(
            gpu,
            targets,
            sizes,
            self.output,
            [&self.resolve_uniform, &self.meter_uniform, &self.exposure],
            &self.sampler,
            [&self.resolve_layout, &self.bloom_layout, &self.meter_layout, &self.tone_layout],
            kept,
        );
    }

    pub fn draw(
        &mut self,
        gpu: &Gpu,
        globals: &Globals,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        mut done: impl FnMut(&mut wgpu::CommandEncoder, &str),
    ) {
        let s = &self.screen;
        let step = (globals.view.time - self.last_time).clamp(0.0, 1.0) as f32;
        self.last_time = globals.view.time;
        let cut = self.cut || self.still == 1;
        let resolve = Resolve {
            size: [s.size.0 as f32, s.size.1 as f32],
            still: self.still as f32,
            reset: cut as u32 as f32,
        };
        gpu.queue.write_buffer(&self.resolve_uniform, 0, bytemuck::bytes_of(&resolve));
        let snap = (cut || self.still > 0) as u32 as f32;
        // A dark sky should look dark.
        let bias = self.exposure_bias - 1.4 * globals.frame.storm.here[0];
        let meter = [step, snap, bias, self.sunlit];
        gpu.queue.write_buffer(&self.meter_uniform, 0, bytemuck::cast_slice(&meter));
        self.cut = false;

        let (past, now) = (self.frame % 2, (self.frame + 1) % 2);
        self.frame += 1;
        let fill = |encoder: &mut wgpu::CommandEncoder, label, target: &wgpu::TextureView, load, pipeline: &wgpu::RenderPipeline, group: &wgpu::BindGroup| {
            let mut pass = color_pass(encoder, label, target, load);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &globals.bind_group, &[]);
            pass.set_bind_group(1, group, &[]);
            pass.draw(0..3, 0..1);
        };
        let clear = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        fill(encoder, "resolve", &s.history[now], clear, &self.resolve, &s.resolve[past]);
        done(encoder, "resolve");
        fill(encoder, "bloom down", &s.bloom[0], clear, &self.down, &s.first_down[now]);
        for i in 1..BLOOM_LEVELS {
            fill(encoder, "bloom down", &s.bloom[i], clear, &self.down, &s.sample[i - 1]);
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("exposure"), ..Default::default() });
            pass.set_pipeline(&self.meter);
            pass.set_bind_group(0, &globals.bind_group, &[]);
            pass.set_bind_group(1, &s.meter, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        for i in (1..BLOOM_LEVELS).rev() {
            fill(encoder, "bloom up", &s.bloom[i - 1], wgpu::LoadOp::Load, &self.up, &s.sample[i]);
        }
        done(encoder, "bloom");
        let picture = s.picture.as_ref();
        fill(encoder, "tone", picture.map_or(output, |p| &p.0), clear, &self.tone, &s.tone[now]);
        done(encoder, "tone");
        if let Some((_, group)) = picture {
            fill(encoder, "enlarge", output, clear, &self.enlarge, group);
            done(encoder, "enlarge");
        }
    }
}

impl Screen {
    fn new(
        gpu: &Gpu,
        targets: &Targets,
        (size, window): (Size, Size),
        output: wgpu::TextureFormat,
        [resolve_uniform, meter_uniform, exposure]: [&wgpu::Buffer; 3],
        sampler: &wgpu::Sampler,
        [resolve, bloom_layout, meter, tone]: [&wgpu::BindGroupLayout; 4],
        history: Option<[wgpu::TextureView; 2]>,
    ) -> Self {
        let history = history.unwrap_or_else(|| [0, 1].map(|_| gpu.target("history", size, HDR_FORMAT)));
        let bloom: Vec<_> = (1..=BLOOM_LEVELS as u32)
            .map(|i| gpu.target("bloom", ((size.0 >> i).max(1), (size.1 >> i).max(1)), HDR_FORMAT))
            .collect();
        let bind = |layout: &wgpu::BindGroupLayout, resources: &[wgpu::BindingResource<'_>]| {
            let entries: Vec<_> = resources
                .iter()
                .enumerate()
                .map(|(i, r)| wgpu::BindGroupEntry { binding: i as u32, resource: r.clone() })
                .collect();
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("post"), layout, entries: &entries })
        };
        let tex = |view| wgpu::BindingResource::TextureView(view);
        let smp = || wgpu::BindingResource::Sampler(sampler);
        let picture = (size != window).then(|| gpu.target("picture", size, output));
        Self {
            size,
            picture: picture.map(|p| (p.clone(), bind(bloom_layout, &[wgpu::BindingResource::TextureView(&p), smp()]))),
            resolve: [0, 1].map(|i| {
                bind(
                    resolve,
                    &[
                        resolve_uniform.as_entire_binding(),
                        tex(&targets.hdr),
                        tex(&targets.depth),
                        tex(&history[i]),
                        smp(),
                        exposure.as_entire_binding(),
                    ],
                )
            }),
            first_down: [0, 1].map(|i| bind(bloom_layout, &[tex(&history[i]), smp()])),
            sample: bloom.iter().map(|b| bind(bloom_layout, &[tex(b), smp()])).collect(),
            meter: bind(
                meter,
                &[meter_uniform.as_entire_binding(), tex(&bloom[METER_LEVEL]), exposure.as_entire_binding()],
            ),
            tone: [0, 1].map(|i| bind(tone, &[tex(&history[i]), tex(&bloom[0]), smp(), exposure.as_entire_binding()])),
            history,
            bloom,
        }
    }
}
