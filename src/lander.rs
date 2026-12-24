//! The small craft the player flies: something to step out of and walk back to.
//! Built from a few turned and tubular shapes, so there is no model file.

use bytemuck::{Pod, Zeroable};
use glam::{DQuat, DVec3, Mat3, Vec2, Vec3, vec2, vec3};

use crate::gpu::{DEPTH_FORMAT, Gpu, HDR_FORMAT, Later};
use crate::renderer::Globals;
use crate::shadow::{self, Cascade, Shadow};
use crate::view::View;

/// Inside this distance the eye is in the cockpit and the hull is not drawn.
const COCKPIT: f64 = 2.9;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    pos: Vec3,
    normal: Vec3,
    /// Red, green, blue, roughness.
    paint: [f32; 4],
    /// Metal, wear, and light given off.
    finish: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    /// Rows of the rotation, with the eye-relative position in w.
    rows: [[f32; 4]; 3],
}

#[derive(Clone, Copy)]
struct Paint {
    color: [f32; 3],
    rough: f32,
    metal: f32,
    wear: f32,
    glow: f32,
}

const SHELL: Paint = Paint { color: [0.66, 0.62, 0.53], rough: 0.42, metal: 0.0, wear: 1.0, glow: 0.0 };
const BAND: Paint = Paint { color: [0.60, 0.16, 0.05], rough: 0.45, metal: 0.0, wear: 1.0, glow: 0.0 };
const GLASS: Paint = Paint { color: [0.012, 0.018, 0.022], rough: 0.06, metal: 0.0, wear: 0.0, glow: 0.0 };
const STEEL: Paint = Paint { color: [0.32, 0.30, 0.28], rough: 0.38, metal: 1.0, wear: 0.5, glow: 0.0 };
const DARK: Paint = Paint { color: [0.05, 0.05, 0.052], rough: 0.6, metal: 0.0, wear: 0.3, glow: 0.0 };

/// Light from inside the cabin, and the lamps under the hull.
const CABIN: Paint = Paint { color: [1.0, 0.52, 0.18], rough: 0.3, metal: 0.0, wear: 0.0, glow: 2.2 };
const LAMP: Paint = Paint { color: [1.0, 0.74, 0.42], rough: 0.3, metal: 0.0, wear: 0.0, glow: 26.0 };
const BEACON: Paint = Paint { color: [1.0, 0.10, 0.03], rough: 0.3, metal: 0.0, wear: 0.0, glow: 12.0 };

#[derive(Default)]
struct Mesh {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

impl Mesh {
    /// A grid of points given by `at(u, v)`, with normals from its own slope.
    fn sheet(&mut self, nu: usize, nv: usize, paint: Paint, at: impl Fn(f32, f32) -> Vec3) {
        let first = self.vertices.len() as u32;
        for j in 0..=nv {
            for i in 0..=nu {
                let (u, v) = (i as f32 / nu as f32, j as f32 / nv as f32);
                let e = 0.002;
                let du = at(u + e, v) - at(u - e, v);
                let dv = at(u, (v + e).min(1.0)) - at(u, (v - e).max(0.0));
                self.vertices.push(Vertex {
                    pos: at(u, v),
                    normal: du.cross(dv).normalize_or(Vec3::Y),
                    paint: [paint.color[0], paint.color[1], paint.color[2], paint.rough],
                    finish: [paint.metal, paint.wear, paint.glow],
                });
            }
        }
        let row = nu as u32 + 1;
        for j in 0..nv as u32 {
            for i in 0..nu as u32 {
                let a = first + j * row + i;
                self.indices.extend([a, a + 1, a + row, a + row, a + 1, a + row + 1]);
            }
        }
    }

    /// A smooth profile of (radius, height) turned about the vertical axis.
    fn turned(&mut self, middle: Vec3, squash: Vec2, profile: &[(f32, f32)], paint: Paint) {
        self.sheet(48, profile.len() * 5, paint, |u, v| {
            let (r, y) = along(profile, v);
            let a = -u * std::f32::consts::TAU;
            middle + vec3(a.cos() * r * squash.x, y, a.sin() * r * squash.y)
        });
    }

    fn tube(&mut self, a: Vec3, b: Vec3, ra: f32, rb: f32, paint: Paint) {
        let axis = (b - a).normalize();
        let side = axis.any_orthonormal_vector();
        let other = axis.cross(side);
        self.sheet(12, 1, paint, |u, v| {
            let t = u * std::f32::consts::TAU;
            a.lerp(b, v) + (side * t.cos() + other * t.sin()) * (ra + (rb - ra) * v)
        });
    }
}

/// Catmull-Rom through profile points.
fn along(p: &[(f32, f32)], v: f32) -> (f32, f32) {
    let x = v * (p.len() - 1) as f32;
    let i = (x as usize).min(p.len() - 2);
    let t = x - i as f32;
    let at = |k: isize| {
        let (r, y) = p[(i as isize + k).clamp(0, p.len() as isize - 1) as usize];
        vec2(r, y)
    };
    let (a, b, c, d) = (at(-1), at(0), at(1), at(2));
    let q = 0.5 * (b * 2.0 + (c - a) * t + (a * 2.0 - b * 5.0 + c * 4.0 - d) * t * t + (b * 3.0 - a - c * 3.0 + d) * t * t * t);
    (q.x.max(0.0), q.y)
}

/// Forward is -Z, up is +Y, and the pads rest at height 0.
fn build() -> Mesh {
    let mut m = Mesh::default();
    let egg = vec2(1.0, 1.18);
    let hull = [(0.0, 1.02), (0.70, 1.06), (1.22, 1.28), (1.46, 1.72), (1.44, 2.20), (1.16, 2.72), (0.64, 3.06), (0.0, 3.16)];
    m.turned(Vec3::ZERO, egg, &hull, SHELL);
    // Painted band and a bumper ring round the widest part.
    m.turned(Vec3::ZERO, egg, &[(1.455, 1.60), (1.495, 1.66), (1.505, 1.80), (1.495, 1.94), (1.45, 2.0)], BAND);
    m.turned(Vec3::ZERO, egg, &[(1.20, 1.18), (1.34, 1.20), (1.36, 1.29), (1.28, 1.33)], DARK);
    // The window wraps the front and lets the pilot see down.
    m.sheet(28, 14, GLASS, |u, v| {
        let a = -std::f32::consts::FRAC_PI_2 + (0.5 - u) * 2.0;
        let sill = 0.50 + 0.05 * (u * 2.0 - 1.0).powi(2);
        let (r, y) = along(&hull, sill + v * (0.80 - sill));
        vec3(a.cos() * (r + 0.03) * egg.x, y, a.sin() * (r + 0.03) * egg.y)
    });
    // Instruments light the lower edge of the window.
    m.sheet(24, 3, CABIN, |u, v| {
        let a = -std::f32::consts::FRAC_PI_2 + (0.5 - u) * 1.7;
        let (r, y) = along(&hull, 0.525 + 0.05 * (u * 2.0 - 1.0).powi(2) + v * 0.022);
        vec3(a.cos() * (r + 0.036) * egg.x, y, a.sin() * (r + 0.036) * egg.y)
    });
    // Two landing lamps low on the front.
    for x in [-0.42f32, 0.42] {
        let at = vec3(x, 1.16, -1.36);
        m.turned(at, Vec2::ONE, &[(0.0, -0.085), (0.10, -0.07), (0.115, 0.0), (0.08, 0.07), (0.0, 0.08)], DARK);
        m.turned(at + vec3(0.0, -0.035, -0.06), Vec2::ONE, &[(0.0, -0.05), (0.065, -0.03), (0.065, 0.02), (0.0, 0.05)], LAMP);
    }
    // Hatch on each side, framed.
    for side in [-1.0f32, 1.0] {
        m.sheet(10, 10, DARK, |u, v| {
            let a = side * (0.5 - u) * 0.62 + if side > 0.0 { 0.12 } else { std::f32::consts::PI - 0.12 };
            let (r, y) = along(&hull, 0.36 + v * 0.36);
            vec3(a.cos() * (r + 0.028) * egg.x, y, a.sin() * (r + 0.028) * egg.y)
        });
        // Lift fans in round housings.
        let hub = vec3(side * 1.95, 1.72, 0.55);
        m.tube(vec3(side * 1.2, 1.72, 0.45), hub, 0.13, 0.10, STEEL);
        m.turned(hub, Vec2::ONE, &[(0.40, -0.26), (0.50, -0.20), (0.55, 0.0), (0.52, 0.20), (0.44, 0.24), (0.40, 0.16), (0.38, -0.1), (0.40, -0.26)], SHELL);
        m.turned(hub, Vec2::ONE, &[(0.39, 0.05), (0.2, 0.07), (0.0, 0.12)], DARK);
    }
    // Four sprung legs with wide pads for soft ground.
    for (x, z) in [(1.0f32, 1.0f32), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
        let hip = vec3(x * 0.92, 1.30, z * 1.05);
        let foot = vec3(x * 1.42, 0.10, z * 1.52);
        let knee = hip.lerp(foot, 0.52);
        m.tube(hip, knee, 0.085, 0.085, SHELL);
        m.tube(knee, foot, 0.05, 0.05, STEEL);
        m.tube(vec3(x * 0.55, 1.10, z * 0.6), knee, 0.04, 0.04, DARK);
        m.turned(foot - Vec3::Y * 0.10, Vec2::ONE, &[(0.0, 0.0), (0.24, 0.0), (0.27, 0.03), (0.22, 0.08), (0.08, 0.13), (0.0, 0.14)], DARK);
    }
    // Mast and a coiled cable, so it reads as lived with.
    m.tube(vec3(0.35, 3.0, 0.5), vec3(0.42, 3.95, 0.62), 0.022, 0.012, STEEL);
    m.turned(vec3(0.42, 3.95, 0.62), Vec2::ONE, &[(0.0, -0.05), (0.05, 0.0), (0.0, 0.05)], BEACON);
    m
}

pub struct Lander {
    /// Lit and as a shadow.
    pipelines: Later<[wgpu::RenderPipeline; 2]>,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    /// Where the pads stand and which way it faces. None draws nothing.
    pub pose: Option<(DVec3, DQuat)>,
    /// Metres from the eye this frame.
    away: f64,
}

impl Lander {
    pub fn new(gpu: &Gpu, globals: &Globals, shadow: &Shadow) -> Self {
        let mesh = build();
        let buffer = |label, bytes: &[u8], usage| {
            let b = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: bytes.len() as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            gpu.queue.write_buffer(&b, 0, bytes);
            b
        };
        let vertices = buffer("lander", bytemuck::cast_slice(&mesh.vertices), wgpu::BufferUsages::VERTEX);
        let indices = buffer("lander indices", bytemuck::cast_slice(&mesh.indices), wgpu::BufferUsages::INDEX);
        let uniform = buffer("lander pose", bytemuck::bytes_of(&Uniform::zeroed()), wgpu::BufferUsages::UNIFORM);
        let layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("lander"),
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
            label: Some("lander"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let [lit, flat] = [&shadow.layout, &shadow.caster_layout].map(|group| [globals.layout.clone(), group.clone(), layout.clone()]);
        let pipelines = gpu.later("lander shaders", move |gpu| {
            let module = gpu.shader_parts("lander", &[shadow::WGSL, shadow::SOLID_WGSL, include_str!("shaders/lander.wgsl")]);
            let pipeline_layout = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("lander"),
                bind_group_layouts: &lit.each_ref().map(Some),
                ..Default::default()
            });
            let stride = |attributes| {
                Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes,
                })
            };
            let caster_module =
                gpu.shader_parts("lander shadow", &[shadow::CASTER_WGSL, include_str!("shaders/lander_shadow.wgsl")]);
            let caster_layout = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("lander shadow"),
                bind_group_layouts: &flat.each_ref().map(Some),
                ..Default::default()
            });
            let caster = gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("lander shadow"),
                layout: Some(&caster_layout),
                vertex: wgpu::VertexState {
                    module: &caster_module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[stride(&wgpu::vertex_attr_array![0 => Float32x3])],
                },
                primitive: Default::default(),
                depth_stencil: Some(shadow::caster_depth()),
                multisample: Default::default(),
                fragment: None,
                multiview_mask: None,
                cache: None,
            });
            let pipeline = gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("lander"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[stride(
                        &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x3],
                    )],
                },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(HDR_FORMAT.into())],
                }),
                multiview_mask: None,
                cache: None,
            });
            [pipeline, caster]
        });
        Self { pipelines, vertices, indices, count: mesh.indices.len() as u32, uniform, bind_group, pose: None, away: f64::MAX }
    }

    pub fn update(&mut self, gpu: &Gpu, view: &View) {
        self.away = f64::MAX;
        let Some((position, rotation)) = self.pose else { return };
        let offset = position - view.eye;
        self.away = offset.length();
        let r = Mat3::from_quat(rotation.as_quat());
        let o = offset.as_vec3();
        let row = |i: usize, w: f32| [r.x_axis[i], r.y_axis[i], r.z_axis[i], w];
        let uniform = Uniform { rows: [row(0, o.x), row(1, o.y), row(2, o.z)] };
        gpu.queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
    }

    pub fn draw(&self, shadow: &Shadow, globals: &Globals, pass: &mut wgpu::RenderPass<'_>) {
        // Too close is the cockpit, too far is under a pixel.
        if !(COCKPIT..8_000.0).contains(&self.away) {
            return;
        }
        let Some([pipeline, _]) = self.pipelines.get() else { return };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &shadow.bind_group, &[]);
        self.triangles(pass, self.count);
    }

    /// Use what the lander is drawn from, without drawing it. See `Renderer::keep_at_hand`.
    pub fn touch(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some([pipeline, _]) = self.pipelines.get() else { return };
        pass.set_pipeline(pipeline);
        self.triangles(pass, 1);
    }

    pub fn touch_shadow(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some([_, caster]) = self.pipelines.get() else { return };
        pass.set_pipeline(caster);
        self.triangles(pass, 1);
    }

    pub fn draw_shadow(&self, pass: &mut wgpu::RenderPass<'_>, cascade: &Cascade) {
        let (Some((position, _)), Some([_, caster])) = (self.pose, self.pipelines.get()) else { return };
        if cascade.texel < 1.0 && self.away < 8_000.0 && cascade.touches(position, 4.0) {
            pass.set_pipeline(caster);
            self.triangles(pass, self.count);
        }
    }

    fn triangles(&self, pass: &mut wgpu::RenderPass<'_>, count: u32) {
        pass.set_bind_group(2, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..count, 0, 0..1);
    }
}
