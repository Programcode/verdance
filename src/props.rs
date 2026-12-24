//! Objects of the program that uses this crate: stones, markers, creatures.
//!
//! Register a mesh once with `renderer.props.add`, then fill `renderer.props.list` before every frame. They are lit,
//! shadowed and hazed like the lander, on any body. `examples/props.rs` shows how.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use glam::{DQuat, DVec3, Mat3, Vec3};

use crate::gpu::{DEPTH_FORMAT, Gpu, HDR_FORMAT, Later};
use crate::renderer::Globals;
use crate::shadow::{self, Cascade, Glow, Shadow};
use crate::terrain::side_planes;

/// Smaller than this many pixels across is not drawn.
const SMALLEST: f64 = 1.0;

/// Metres, in the mesh's own space.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub pos: Vec3,
    /// Unit length. Both sides of a triangle are drawn, whichever way it winds.
    pub normal: Vec3,
    /// Linear, 0 to 1.
    pub color: [f32; 3],
    pub rough: f32,
    pub metal: f32,
    /// Light given off, times the colour. The lander's lamps have 26, its window 2.2.
    pub glow: f32,
}

/// A mesh handed to `Props::add`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeshId(usize);

/// One object in one frame.
#[derive(Clone, Copy, Debug)]
pub struct Prop {
    pub mesh: MeshId,
    /// Where the mesh's own origin is, in planet space.
    pub position: DVec3,
    pub rotation: DQuat,
    pub scale: f32,
    /// Times the colour of the mesh.
    pub tint: Vec3,
    /// Times the light the mesh gives off.
    pub glow: f32,
    /// Light thrown on what is around: colour times strength, and reach in metres, as in `Glow`. It comes from the middle
    /// of the mesh. The strongest 16 at the eye are used, glowing plants included.
    pub light: Option<(Vec3, f32)>,
}

impl Prop {
    pub fn new(mesh: MeshId, position: DVec3) -> Self {
        Self { mesh, position, rotation: DQuat::IDENTITY, scale: 1.0, tint: Vec3::ONE, glow: 1.0, light: None }
    }
}

struct Mesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    /// A ball around it.
    middle: Vec3,
    radius: f32,
}

/// Matches the instance inputs in props.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    /// Rows of rotation and scale, with the eye-relative position in w.
    rows: [[f32; 4]; 3],
    /// Tint, and the glow in w.
    tint: [f32; 4],
}

/// All instances of one mesh in one view.
struct Batch {
    mesh: usize,
    instances: Range<u32>,
}

pub struct Props {
    /// What to draw. Set it fresh before every frame, it stays as it is otherwise.
    pub list: Vec<Prop>,
    meshes: Vec<Mesh>,
    /// Lit and as shadows.
    pipelines: Later<[wgpu::RenderPipeline; 2]>,
    instances: wgpu::Buffer,
    seen: Vec<Batch>,
    /// By `Cascade::index`.
    shadows: Vec<Vec<Batch>>,
}

impl Props {
    pub fn new(gpu: &Gpu, globals: &Globals, shadow: &Shadow) -> Self {
        let groups = [&globals.layout, &shadow.layout, &shadow.caster_layout].map(Clone::clone);
        let pipelines = gpu.later("props shaders", move |gpu| {
            let device = &gpu.device;
            let [globals, lit, dark] = &groups;
            let solid = gpu.shader_parts("props", &[shadow::WGSL, shadow::SOLID_WGSL, include_str!("shaders/props.wgsl")]);
            let flat = gpu.shader_parts("props shadow", &[shadow::CASTER_WGSL, include_str!("shaders/props_shadow.wgsl")]);
            let instance = wgpu::VertexBufferLayout {
                array_stride: size_of::<Instance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4],
            };
            let vertex = wgpu::VertexBufferLayout {
                array_stride: size_of::<Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x2],
            };
            let pipeline = |label, group, module, depth_stencil, fragment| {
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some(label),
                    bind_group_layouts: &[Some(globals), Some(group)],
                    ..Default::default()
                });
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module,
                        entry_point: Some("vs"),
                        compilation_options: Default::default(),
                        buffers: &[Some(vertex.clone()), Some(instance.clone())],
                    },
                    primitive: Default::default(),
                    depth_stencil: Some(depth_stencil),
                    multisample: Default::default(),
                    fragment,
                    multiview_mask: None,
                    cache: None,
                })
            };
            let nearest = wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            };
            let light = wgpu::FragmentState {
                module: &solid,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(HDR_FORMAT.into())],
            };
            [pipeline("props", lit, &solid, nearest, Some(light)), pipeline("props shadow", dark, &flat, shadow::caster_depth(), None)]
        });
        Self {
            list: Vec::new(),
            meshes: Vec::new(),
            pipelines,
            instances: instance_buffer(gpu, 64),
            seen: Vec::new(),
            shadows: Vec::new(),
        }
    }

    /// Keep a mesh on the graphics card. Three indices make a triangle. Any number of vertices will do: each mesh has
    /// buffers of its own and 32-bit indices, so no draw needs a base vertex, of which some Macs keep only 16 bits.
    ///
    /// Panics if there is no triangle or an index points past the vertices.
    pub fn add(&mut self, gpu: &Gpu, vertices: &[Vertex], indices: &[u32]) -> MeshId {
        assert!(!indices.is_empty() && indices.len().is_multiple_of(3), "a prop needs whole triangles, not {} indices", indices.len());
        let last = *indices.iter().max().unwrap() as usize;
        assert!(last < vertices.len(), "index {last} points past the prop's {} vertices", vertices.len());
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
        let (middle, radius) = around(vertices);
        self.meshes.push(Mesh {
            vertices: buffer("prop", bytemuck::cast_slice(vertices), wgpu::BufferUsages::VERTEX),
            indices: buffer("prop indices", bytemuck::cast_slice(indices), wgpu::BufferUsages::INDEX),
            count: indices.len() as u32,
            middle,
            radius,
        });
        MeshId(self.meshes.len() - 1)
    }

    /// Give a mesh a new shape: as many vertices as it was added with, joined by the same triangles. For things that bend.
    pub fn reshape(&mut self, gpu: &Gpu, mesh: MeshId, vertices: &[Vertex]) {
        let m = &mut self.meshes[mesh.0];
        assert_eq!(m.vertices.size(), size_of_val(vertices) as u64, "a prop keeps its number of vertices");
        gpu.queue.write_buffer(&m.vertices, 0, bytemuck::cast_slice(vertices));
        (m.middle, m.radius) = around(vertices);
    }

    /// The ball around a prop, in planet space.
    fn ball(&self, p: &Prop) -> (DVec3, f64) {
        let mesh = &self.meshes[p.mesh.0];
        (p.position + p.rotation * (mesh.middle * p.scale).as_dvec3(), (mesh.radius * p.scale.abs()) as f64)
    }

    /// Tell the shadows where everything is and what it lights.
    pub fn place(&self, shadow: &mut Shadow) {
        shadow.props.clear();
        shadow.props.extend(self.list.iter().map(|p| self.ball(p)));
        let lights = self.list.iter().zip(&shadow.props).filter_map(|(p, ball)| p.light.map(|l| (ball.0, l)));
        shadow.glows.extend(lights.map(|(pos, (color, reach))| Glow { pos, color, reach }));
    }

    /// Pick what shows in the picture and in each shadow map about to be drawn.
    pub fn update(&mut self, gpu: &Gpu, globals: &Globals, cascades: &[Cascade]) {
        self.seen.clear();
        self.shadows.clear();
        if self.list.is_empty() {
            return;
        }
        let eye = globals.view.eye;
        // One mesh after another, and the nearest of each first, because they hide what is behind them.
        let mut order: Vec<(usize, DVec3, f64, &Prop)> = self.list.iter().map(|p| {
            let (middle, radius) = self.ball(p);
            (p.mesh.0, middle, radius, p)
        }).collect();
        order.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.distance_squared(eye).total_cmp(&b.1.distance_squared(eye))));

        let mut instances = Vec::new();
        let mut pick = |wanted: &dyn Fn(DVec3, f64) -> bool| {
            let mut batches: Vec<Batch> = Vec::new();
            for (mesh, middle, radius, p) in &order {
                if !wanted(*middle, *radius) {
                    continue;
                }
                let at = instances.len() as u32;
                instances.push(instance(p, eye));
                match batches.last_mut() {
                    Some(b) if b.mesh == *mesh => b.instances.end += 1,
                    _ => batches.push(Batch { mesh: *mesh, instances: at..at + 1 }),
                }
            }
            batches
        };
        let planes = side_planes(&globals.frame.view_proj);
        // Pixels across for something one metre wide, one metre away.
        let pixels = globals.frame.size[1] as f64 * 0.5 / (globals.view.fov_y as f64 * 0.5).tan();
        self.seen = pick(&|middle, radius| {
            let from_eye = middle - eye;
            let near = from_eye.as_vec3().extend(1.0);
            radius * 2.0 * pixels > SMALLEST * from_eye.length() && planes.iter().all(|p| p.dot(near) > -radius as f32)
        });
        for c in cascades.iter().filter(|c| !c.canopy) {
            let batches = pick(&|middle, radius| radius > c.texel && c.touches(middle, radius));
            if self.shadows.len() <= c.index {
                self.shadows.resize_with(c.index + 1, Vec::new);
            }
            self.shadows[c.index] = batches;
        }
        if self.instances.size() < size_of_val(&instances[..]) as u64 {
            self.instances = instance_buffer(gpu, instances.len().next_power_of_two());
        }
        gpu.queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&instances));
    }

    /// Use every mesh without drawing one, listed or not. See `Renderer::keep_at_hand`.
    pub fn touch(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some([pipeline, _]) = self.pipelines.get() else { return };
        pass.set_pipeline(pipeline);
        pass.set_vertex_buffer(1, self.instances.slice(..));
        for mesh in &self.meshes {
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..1, 0, 0..1);
        }
    }

    pub fn touch_shadow(&self, pass: &mut wgpu::RenderPass<'_>) {
        let (Some([_, caster]), Some(mesh)) = (self.pipelines.get(), self.meshes.first()) else { return };
        pass.set_pipeline(caster);
        pass.set_vertex_buffer(0, mesh.vertices.slice(..));
        pass.set_vertex_buffer(1, self.instances.slice(..));
        pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..1, 0, 0..1);
    }

    pub fn draw(&self, shadow: &Shadow, globals: &Globals, pass: &mut wgpu::RenderPass<'_>) {
        if self.seen.is_empty() {
            return;
        }
        let Some([pipeline, _]) = self.pipelines.get() else { return };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &shadow.bind_group, &[]);
        self.triangles(pass, &self.seen);
    }

    pub fn draw_shadow(&self, pass: &mut wgpu::RenderPass<'_>, cascade: &Cascade) {
        let Some(batches) = self.shadows.get(cascade.index).filter(|b| !b.is_empty()) else { return };
        let Some([_, caster]) = self.pipelines.get() else { return };
        pass.set_pipeline(caster);
        self.triangles(pass, batches);
    }

    fn triangles(&self, pass: &mut wgpu::RenderPass<'_>, batches: &[Batch]) {
        for b in batches {
            let mesh = &self.meshes[b.mesh];
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_vertex_buffer(1, self.instances.slice(b.instances.start as u64 * size_of::<Instance>() as u64..));
            pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.count, 0, 0..b.instances.len() as u32);
        }
    }
}

/// Middle and reach of a ball that holds all of them.
fn around(vertices: &[Vertex]) -> (Vec3, f32) {
    let (low, high) = vertices.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), v| (a.min(v.pos), b.max(v.pos)));
    let middle = (low + high) * 0.5;
    (middle, vertices.iter().map(|v| v.pos.distance_squared(middle)).fold(0.0, f32::max).sqrt())
}

fn instance(p: &Prop, eye: DVec3) -> Instance {
    let r = Mat3::from_quat(p.rotation.as_quat()) * p.scale;
    let o = (p.position - eye).as_vec3();
    Instance {
        rows: [0, 1, 2].map(|i| [r.x_axis[i], r.y_axis[i], r.z_axis[i], o[i]]),
        tint: p.tint.extend(p.glow).into(),
    }
}

fn instance_buffer(gpu: &Gpu, count: usize) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("prop instances"),
        size: (count * size_of::<Instance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
