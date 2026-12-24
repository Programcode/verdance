//! Things that move: flocks of great winged animals, and what drifts in the air under trees.
//!
//! Everything is a function of the clock, so the same moment always looks the same.

use std::f64::consts::TAU;

use bytemuck::{Pod, Zeroable};
use glam::{DVec2, DVec3, Vec3, dvec2};

use crate::gpu::{DEPTH_FORMAT, Gpu, HDR_FORMAT, Later};
use crate::planet::{PLANET_RADIUS, Planet};
use crate::renderer::{Globals, Targets};
use crate::shadow::{self, Shadow};

const MOTES: u32 = 14_000;
const LEAVES: u32 = 45;
const FIREFLIES: u32 = 170;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BirdVertex {
    /// Wings: distance from the shoulder. In half wingspans, x right, y up, z back.
    pos: [f32; 3],
    /// 0 body, 1 fore wing, 2 hind wing, 3 tail.
    part: f32,
    normal: [f32; 3],
    /// How much light shines through.
    thin: f32,
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Bird {
    /// Relative to the eye.
    pos: [f32; 3],
    half_span: f32,
    forward: [f32; 3],
    beat: f32,
    up: [f32; 3],
    effort: f32,
}

/// Matches `Drift` in shaders/life.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Drift {
    /// Share of motes, falling leaves and fireflies in the air, then ground height below the eye.
    amount: [f32; 4],
    /// Direction the air moves, metres per second.
    wind: [f32; 4],
}

/// A closed path in the air and the animals strung along it.
struct Flock {
    origin: DVec3,
    /// Along the ground from the landing to the summit, right of that, and up.
    axes: [DVec3; 3],
    radius: DVec2,
    /// How far the loop is pinched towards a figure of eight.
    twist: f64,
    period: f64,
    start: f64,
    /// Heights above the planet radius, evenly spaced around the loop.
    heights: Vec<f64>,
    members: Vec<Member>,
}

struct Member {
    /// Seconds behind the leader.
    behind: f64,
    side: f64,
    above: f64,
    half_span: f64,
    seed: f64,
}

struct Plan {
    /// Centre in metres from the landing: towards the summit, and to the right.
    at: DVec2,
    radius: DVec2,
    twist: f64,
    period: f64,
    /// Seconds into the loop when the trip starts.
    start: f64,
    /// Lowest flight above the ground under it, and above the landing.
    clear: f64,
    height: f64,
    count: usize,
    spread: f64,
    span: (f64, f64),
}

impl Flock {
    fn new(planet: &Planet, frame: &[DVec3; 3], plan: &Plan, seed: f64) -> Self {
        let [onward, right, up] = *frame;
        let center = (up * PLANET_RADIUS + onward * plan.at.x + right * plan.at.y).normalize();
        let mut flock = Self {
            origin: center * PLANET_RADIUS,
            axes: [onward, right, center],
            radius: plan.radius,
            twist: plan.twist,
            period: plan.period,
            start: plan.start,
            heights: vec![0.0; 72],
            members: Vec::new(),
        };
        // Stay clear of the highest ground near each stretch, and climb to it early.
        let n = flock.heights.len();
        let base = planet.height(up, 0.0) + plan.height;
        let reach = plan.spread * 1.5;
        let need: Vec<f64> = (0..n)
            .map(|i| {
                let p = flock.flat(i as f64 / n as f64);
                let around = [DVec3::ZERO, onward * reach, onward * -reach, right * reach, right * -reach];
                let ground = |d: &DVec3| planet.height((p + *d).normalize(), 30.0);
                around.iter().map(ground).fold(0.0, f64::max) + plan.clear
            })
            .map(|h| h.max(base))
            .collect();
        let ring = |v: &[f64], i: usize, d: i64| v[(i as i64 + d).rem_euclid(n as i64) as usize];
        flock.heights = (0..n).map(|i| (-7..=7).map(|d| ring(&need, i, d)).fold(0.0, f64::max)).collect();
        for _ in 0..4 {
            let old = flock.heights.clone();
            flock.heights = (0..n).map(|i| (-3..=3).map(|d| ring(&old, i, d)).sum::<f64>() / 7.0).collect();
        }
        flock.members = (0..plan.count)
            .map(|i| {
                let r = |k: f64| (((i as f64 + 1.0) * 12.9898 + k * 78.233 + seed * 3.7).sin() * 43_758.545).rem_euclid(1.0);
                let rank = (i as f64 + r(1.0)) / plan.count as f64;
                Member {
                    behind: rank * plan.spread / 9.0,
                    side: (r(2.0) * 2.0 - 1.0) * plan.spread * (0.2 + 0.4 * rank),
                    above: (r(3.0) * 2.0 - 1.0) * plan.spread * 0.35,
                    half_span: 0.5 * (plan.span.0 + (plan.span.1 - plan.span.0) * r(4.0)),
                    seed: r(5.0),
                }
            })
            .collect();
        flock
    }

    /// Point below the path, at the planet radius.
    fn flat(&self, turn: f64) -> DVec3 {
        let (s, c) = (turn * TAU).sin_cos();
        let y = s * (1.0 - self.twist) + (2.0 * turn * TAU).sin() * self.twist;
        self.origin + self.axes[0] * self.radius.x * c + self.axes[1] * self.radius.y * y
    }

    fn path(&self, time: f64) -> DVec3 {
        let turn = ((time + self.start) / self.period).rem_euclid(1.0);
        let n = self.heights.len();
        let x = turn * n as f64;
        let (i, f) = (x as usize % n, x.fract());
        // A cubic B-spline: climbs begin and end without a jerk.
        let g = 1.0 - f;
        let weights = [g * g * g, 3.0 * f * f * f - 6.0 * f * f + 4.0, 3.0 * g * g * g - 6.0 * g * g + 4.0, f * f * f];
        let height: f64 = (0..4).map(|k| self.heights[(i + n + k - 1) % n] * weights[k]).sum::<f64>() / 6.0;
        self.flat(turn).normalize() * (PLANET_RADIUS + height)
    }

    fn place(&self, m: &Member, time: f64) -> DVec3 {
        let t = time - m.behind;
        let p = self.path(t);
        let up = p.normalize();
        let ahead = self.path(t + 1.0) - self.path(t - 1.0);
        let right = ahead.cross(up).normalize();
        let sway = |rate: f64, k: f64| (time * rate + (m.seed + k) * TAU).sin();
        let side = m.side * (1.0 + 0.25 * sway(0.11, 0.0)) + 3.0 * sway(0.37, 0.3);
        p + right * side + up * (m.above * (1.0 + 0.3 * sway(0.13, 0.6)) + 2.0 * sway(0.29, 0.1))
    }

    fn bird(&self, m: &Member, time: f64, eye: DVec3) -> Bird {
        const D: f64 = 0.25;
        let [a, p, b] = [-D, 0.0, D].map(|d| self.place(m, time + d));
        let up = p.normalize();
        let forward = (b - a).normalize();
        // Lean into turns, as anything that flies must.
        let pull = (b + a - 2.0 * p) / (D * D);
        let lift = (up * 9.81 + pull * 1.3).normalize();
        let right = forward.cross(lift).normalize();
        // Bursts of beats between glides, a slower beat for longer wings.
        let rate = 0.62 * (5.0 / m.half_span).sqrt();
        let wave = (time * 0.21 + m.seed * 31.0).sin() + 0.6 * (time * 0.093 + m.seed * 17.0).sin();
        let climb = forward.dot(up);
        let effort = ((wave * 0.8 + 0.45 + climb * 5.0) * 1.2).clamp(0.0, 1.0);
        Bird {
            pos: (p - eye).as_vec3().to_array(),
            half_span: m.half_span as f32,
            forward: forward.as_vec3().to_array(),
            beat: ((time * rate + m.seed * 7.0).fract() * TAU) as f32,
            up: right.cross(forward).as_vec3().to_array(),
            effort: (effort * effort * (3.0 - 2.0 * effort)) as f32,
        }
    }
}

pub struct Life {
    flocks: Vec<Flock>,
    /// Birds and drift.
    pipelines: Later<[wgpu::RenderPipeline; 2]>,
    vertices: wgpu::Buffer,
    vertex_count: u32,
    instances: wgpu::Buffer,
    instance_count: u32,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    amount: [f32; 4],
}

impl Life {
    pub fn new(gpu: &Gpu, globals: &Globals, shadow: &Shadow, planet: &Planet) -> Self {
        let flocks = flocks(planet);
        let mesh = bird_mesh();
        let buffer = |label, size: usize, usage| {
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let vertices = buffer("bird", size_of_val(&mesh[..]), wgpu::BufferUsages::VERTEX);
        gpu.queue.write_buffer(&vertices, 0, bytemuck::cast_slice(&mesh));
        let most: usize = flocks.iter().map(|f| f.members.len()).sum();
        let instances = buffer("flocks", most * size_of::<Bird>(), wgpu::BufferUsages::VERTEX);
        let uniform = buffer("drift", size_of::<Drift>(), wgpu::BufferUsages::UNIFORM);
        let layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("life"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("life"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let groups = [&globals.layout, &shadow.layout, &layout].map(Clone::clone);
        let pipelines = gpu.later("bird and drift shaders", move |gpu| {
            let module = gpu.shader_parts("life", &[shadow::WGSL, include_str!("shaders/life.wgsl")]);
            let pipeline_layout = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("life"),
                bind_group_layouts: &groups.each_ref().map(Some),
                ..Default::default()
            });
            let bird_buffers = [
                Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<BirdVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4],
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Bird>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![3 => Float32x4, 4 => Float32x4, 5 => Float32x4],
                }),
            ];
            let pipeline = |label, vs, fs, buffers: &[Option<wgpu::VertexBufferLayout>], write, blend| {
                gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some(vs),
                        compilation_options: Default::default(),
                        buffers,
                    },
                    primitive: Default::default(),
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: DEPTH_FORMAT,
                        depth_write_enabled: Some(write),
                        depth_compare: Some(wgpu::CompareFunction::Greater),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some(fs),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: HDR_FORMAT,
                            blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            };
            let birds = pipeline("birds", "bird_vs", "bird_fs", &bird_buffers, true, None);
            [birds, pipeline("drift", "drift_vs", "drift_fs", &[], false, Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING))]
        });
        Self {
            pipelines,
            flocks,
            vertices,
            vertex_count: mesh.len() as u32,
            instances,
            instance_count: 0,
            uniform,
            bind_group,
            amount: [0.0; 4],
        }
    }

    pub fn update(&mut self, gpu: &Gpu, globals: &Globals, planet: &Planet) {
        let view = &globals.view;
        // Anything smaller than a third of a pixel is not worth a draw.
        let pixel = view.fov_y as f64 / globals.frame.size[1] as f64;
        let birds: Vec<Bird> = (self.flocks.iter())
            .filter(|f| {
                let far = f.origin.distance(view.eye) - f.radius.max_element();
                far * pixel < 25.0
            })
            .flat_map(|f| f.members.iter().map(|m| f.bird(m, view.time, view.eye)))
            .collect();
        self.instance_count = birds.len() as u32;
        gpu.queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&birds));

        let up = view.eye.normalize();
        let s = planet.surface(up, 8.0);
        let level = s.height.max(s.water).max(0.0);
        let above = view.eye.length() - PLANET_RADIUS - level;
        let near = (1.0 - (above - 25.0) / 30.0).clamp(0.0, 1.0) as f32;
        let low_sun = view.sun_dir.dot(up.as_vec3());
        let dusk = ((0.32 - low_sun) / 0.32).clamp(0.0, 1.0);
        self.amount = [
            near * (0.35 + 0.65 * s.forest),
            near * s.forest.max(0.2),
            near * dusk * (0.3 + 0.7 * s.moisture),
            -above as f32,
        ];
        // The same breeze everywhere, level with the ground.
        let breeze = Vec3::new(0.62, 0.31, -0.55);
        let u = up.as_vec3();
        let wind = (breeze - u * breeze.dot(u)).normalize() * 0.22;
        let drift = Drift { amount: self.amount, wind: wind.extend(0.0).to_array() };
        gpu.queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&drift));
    }

    /// Birds, with the other solid things.
    pub fn draw(&self, globals: &Globals, shadow: &Shadow, pass: &mut wgpu::RenderPass) {
        if self.instance_count == 0 {
            return;
        }
        let Some([birds, _]) = self.pipelines.get() else { return };
        pass.set_pipeline(birds);
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &shadow.bind_group, &[]);
        pass.set_bind_group(2, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_vertex_buffer(1, self.instances.slice(..));
        pass.draw(0..self.vertex_count, 0..self.instance_count);
    }

    /// Use what birds and drift are drawn from, without drawing any. See `Renderer::keep_at_hand`.
    pub fn touch(&self, pass: &mut wgpu::RenderPass) {
        let Some([birds, drift]) = self.pipelines.get() else { return };
        pass.set_bind_group(2, &self.bind_group, &[]);
        pass.set_pipeline(drift);
        pass.draw(0..1, 0..1);
        pass.set_pipeline(birds);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_vertex_buffer(1, self.instances.slice(..));
        pass.draw(0..1, 0..1);
    }

    /// Motes, leaves and fireflies close to the eye, over the finished air.
    pub fn draw_drift(&self, globals: &Globals, targets: &Targets, shadow: &Shadow, encoder: &mut wgpu::CommandEncoder) {
        let share = |i: usize, most: u32| (self.amount[i] * most as f32).ceil() as u32;
        // Kinds have fixed places in the instance numbers, see life.wgsl.
        let ranges = [(0, share(0, MOTES)), (100_000, share(1, LEAVES)), (200_000, share(2, FIREFLIES))];
        if ranges.iter().all(|r| r.1 == 0) {
            return;
        }
        let Some([_, drift]) = self.pipelines.get() else { return };
        let keep = wgpu::StoreOp::Store;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("drift"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &targets.hdr,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: keep },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &targets.depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: keep }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(drift);
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &shadow.bind_group, &[]);
        pass.set_bind_group(2, &self.bind_group, &[]);
        for (first, count) in ranges {
            pass.draw(0..6, first..first + count);
        }
    }
}

/// Who flies where. Measured from the landing, so it follows the site.
fn flocks(planet: &Planet) -> Vec<Flock> {
    let site = planet.site();
    let up = site.landing;
    let onward = (site.landmark - up * site.landmark.dot(up)).normalize();
    let right = onward.cross(up);
    let frame = [onward, right, up];
    let far = site.landmark.dot(up).clamp(-1.0, 1.0).acos() * PLANET_RADIUS;
    let near = |start: f64| Plan {
        at: dvec2(105.0, 10.0),
        radius: dvec2(95.0, 180.0),
        twist: 0.0,
        period: 60.0,
        start,
        clear: 46.0,
        height: 78.0,
        count: 6,
        spread: 26.0,
        span: (7.5, 10.0),
    };
    let plans = [
        // The great ones, circling in front of the wall below the summit.
        Plan {
            at: dvec2(far * 0.21, -40.0),
            radius: dvec2(230.0, 330.0),
            twist: 0.0,
            period: 105.0,
            start: 8.0,
            clear: 160.0,
            height: 470.0,
            count: 9,
            spread: 105.0,
            span: (22.0, 32.0),
        },
        // Round the summit itself.
        Plan {
            at: dvec2(far - 60.0, 0.0),
            radius: dvec2(480.0, 620.0),
            twist: 0.0,
            period: 205.0,
            start: 20.0,
            clear: 90.0,
            height: 0.0,
            count: 26,
            spread: 130.0,
            span: (28.0, 40.0),
        },
        // Crossing the valley between the clearing and the wall.
        Plan {
            at: dvec2(far * 0.45, 0.0),
            radius: dvec2(300.0, 700.0),
            twist: 0.12,
            period: 170.0,
            start: 30.0,
            clear: 110.0,
            height: 1050.0,
            count: 22,
            spread: 60.0,
            span: (18.0, 26.0),
        },
        // Low over the river and the clearing, two families on opposite sides.
        near(14.0),
        near(44.0),
    ];
    plans.iter().enumerate().map(|(i, p)| Flock::new(planet, &frame, p, i as f64)).collect()
}

const HIDE: [f32; 3] = [0.060, 0.050, 0.050];
const BELLY: [f32; 3] = [0.42, 0.33, 0.24];
const MEMBRANE: [f32; 3] = [0.26, 0.135, 0.065];
const EMBER: [f32; 3] = [0.34, 0.035, 0.018];

fn blend(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 4] {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, 1.0]
}

/// Four wings, a crested head and two ribbon tails. Half the wingspan is 1.
fn bird_mesh() -> Vec<BirdVertex> {
    let mut out = Vec::new();
    let mut sheet = |cols: usize, rows: usize, at: &dyn Fn(f32, f32) -> BirdVertex| {
        for r in 0..rows {
            for c in 0..cols {
                let v = |i: usize, j: usize| at(i as f32 / cols as f32, j as f32 / rows as f32);
                let q = [v(c, r), v(c + 1, r), v(c, r + 1), v(c + 1, r + 1)];
                out.extend_from_slice(&[q[0], q[1], q[2], q[2], q[1], q[3]]);
            }
        }
    };
    for side in [-1.0f32, 1.0] {
        // Fore wing: a long swept arm with skin stretched between finger bones.
        sheet(12, 4, &|s, t| {
            let lead = -0.17 - 0.10 * (s * std::f32::consts::PI).sin() + 0.40 * s.powf(1.9);
            let fingers = (s * 4.0 * std::f32::consts::PI).sin().abs();
            let chord = 0.34 * (1.0 - s).powf(0.62) * (0.80 + 0.20 * (1.0 - fingers)) + 0.025 * (1.0 - s * s);
            let camber = 0.030 * (t * std::f32::consts::PI).sin() * (1.0 - s);
            let bone = (1.0 - t * 4.0).max(0.0);
            let mut color = blend(MEMBRANE, HIDE, bone.max(0.65 * (1.0 - fingers).powi(6)));
            if s > 0.72 && t > 0.1 {
                color = blend([color[0], color[1], color[2]], EMBER, (s - 0.72) * 9.0);
            }
            BirdVertex {
                pos: [side * (0.055 + 0.945 * s), camber, lead + chord * t],
                part: 1.0,
                normal: [0.0, 1.0, 0.35 * (t - 0.4)],
                thin: 0.75 * (1.0 - bone),
                color,
            }
        });
        // Hind wing: a short paddle that beats against the fore wing.
        sheet(5, 2, &|s, t| {
            let lead = 0.24 + 0.20 * s * s;
            let chord = 0.17 * (1.0 - s * s).max(0.0).sqrt() + 0.01;
            BirdVertex {
                pos: [side * (0.04 + 0.36 * s), -0.012, lead + chord * t],
                part: 2.0,
                normal: [0.0, 1.0, 0.0],
                thin: 0.7,
                color: blend(MEMBRANE, EMBER, (s - 0.5) * 2.0),
            }
        });
        // Tail ribbon, ending in a small flag.
        sheet(1, 9, &|s, t| {
            let wide = 0.012 + 0.036 * (1.0 - ((t - 0.86) / 0.14).powi(2)).max(0.0);
            BirdVertex {
                pos: [side * (0.018 + 0.05 * t) + (s - 0.5) * 2.0 * wide, 0.0, 0.50 + 0.80 * t],
                part: 3.0,
                normal: [0.0, 1.0, 0.0],
                thin: 0.4,
                color: blend(HIDE, EMBER, (t - 0.6) * 4.0),
            }
        });
    }
    // Body, neck and beak turned around the spine.
    const RINGS: [(f32, f32, f32); 9] = [
        (-0.50, 0.002, -0.012),
        (-0.40, 0.013, 0.000),
        (-0.34, 0.033, 0.012),
        (-0.27, 0.024, 0.008),
        (-0.16, 0.046, 0.000),
        (0.00, 0.066, 0.000),
        (0.18, 0.056, 0.000),
        (0.36, 0.032, 0.002),
        (0.54, 0.006, 0.004),
    ];
    let ring = |x: f32| {
        let i = (x as usize).min(RINGS.len() - 2);
        let (a, b, f) = (RINGS[i], RINGS[i + 1], x - i as f32);
        let m = |p: f32, q: f32| p + (q - p) * f;
        (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
    };
    sheet(8, 8, &|s, t| {
        let (z, r, y) = ring(t * 8.0);
        let (sn, cs) = (s * std::f32::consts::TAU).sin_cos();
        BirdVertex {
            pos: [sn * r, cs * r * 0.9 + y, z],
            part: 0.0,
            normal: [sn, cs, 0.0],
            thin: 0.0,
            color: blend(BELLY, HIDE, cs * 1.6 + 0.7),
        }
    });
    // Crest like a sail behind the head.
    sheet(5, 1, &|s, t| {
        let rise = 0.095 * (s * std::f32::consts::PI).sin().powf(0.7) * s.sqrt();
        BirdVertex {
            pos: [0.0, 0.02 + rise * t, -0.37 + 0.24 * s + 0.05 * t],
            part: 0.0,
            normal: [1.0, 0.2, 0.0],
            thin: 0.6 * t,
            color: blend(HIDE, EMBER, t * 1.5),
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Birds must never fly through rock, jump, or turn their wings upside down.
    #[test]
    fn flocks_fly_clear_and_smooth() {
        let planet = crate::flight::test_planet();
        for (n, flock) in flocks(planet).iter().enumerate() {
            for m in flock.members.iter().step_by(5) {
                let mut last: Option<Vec3> = None;
                for i in 0..(flock.period * 2.0) as usize {
                    let time = i as f64 * 0.5;
                    let p = flock.place(m, time);
                    let clear = p.length() - PLANET_RADIUS - planet.height(p.normalize(), 0.0);
                    assert!(clear > 8.0, "flock {n}: {clear} m above ground at {time}");
                    let speed = (flock.place(m, time + 0.05) - p).length() / 0.05;
                    assert!((5.0..45.0).contains(&speed), "flock {n}: {speed} m/s at {time}");
                    let b = flock.bird(m, time, p);
                    assert!(Vec3::from(b.up).dot(p.normalize().as_vec3()) > 0.3, "flock {n} rolls over at {time}");
                    let f = Vec3::from(b.forward);
                    if let Some(old) = last {
                        assert!(old.dot(f) > 0.8, "flock {n} snaps round at {time}");
                    }
                    last = Some(f);
                }
            }
        }
    }
}
