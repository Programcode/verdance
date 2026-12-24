//! Boulders lying on ground without air: thrown out by craters, a few as large as the lander, most as large as a fist.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Quat, Vec3};

use super::tree::{self, TileId, finest_level};
use super::{TILE_SHADER, shadow};
use crate::body::Ground;
use crate::forest::place::Trunk;
use crate::gpu::{DEPTH_FORMAT, Gpu, HDR_FORMAT, Later, both};

/// Metres around the eye that have rocks.
const REACH: f64 = 260.0;
const MOST: usize = 4096;
/// Cells filled in one frame, which takes well under a millisecond.
const FILLS_PER_FRAME: usize = 30;
/// A rock is drawn once it is this wide beside its distance, and full size at half as much again.
const SMALLEST: f32 = 0.0035;
/// Wider than this beside its distance, it gets the finer mesh.
const FINE: f32 = 0.04;
const SHAPES: usize = 5;
/// Metres across from which a rock stops a walker. Smaller ones are stepped over.
const SOLID: f32 = 0.5;

#[derive(Clone, Copy)]
struct Rock {
    at: DVec3,
    turn: Quat,
    /// Metres across.
    size: f32,
    shape: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    at_size: [f32; 4],
    turn: [f32; 4],
}

pub struct Rocks {
    /// Lit as on the moon, lit as on the burning world, and as shadows.
    pipelines: Later<[wgpu::RenderPipeline; 3]>,
    /// Which of the first two to draw with.
    lit: usize,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    /// Each shape's triangles, coarse then fine.
    meshes: Vec<[Range<u32>; 2]>,
    instances: wgpu::Buffer,
    cells: HashMap<TileId, Vec<Rock>>,
    /// Cells near the eye still to be filled.
    empty: Vec<TileId>,
    /// Where the eye was when the cells were last gathered.
    gathered: DVec3,
    /// Centre of the body they lie on.
    center: DVec3,
    draws: Vec<(Range<u32>, Range<u32>)>,
}

impl Rocks {
    /// `groups` are the layouts the ground is drawn with, `caster` those of its shadows.
    pub fn new(gpu: &Gpu, groups: &[wgpu::BindGroupLayout; 3], caster: &[Option<&wgpu::BindGroupLayout>; 2]) -> Self {
        let (groups, caster) = (groups.clone(), caster.map(|g| g.unwrap().clone()));
        let pipelines = gpu.later("rock shaders", move |gpu| {
            let (groups, caster) = (groups.each_ref().map(Some), caster.each_ref().map(Some));
            let lit = |light: &str| {
                let shared = [shadow::WGSL, TILE_SHADER, include_str!("../shaders/ground.wgsl"), light];
                gpu.shader_parts("rocks", &[&shared[..], &[include_str!("../shaders/rocks.wgsl"), include_str!("../shaders/rocks_lit.wgsl")]].concat())
            };
            let cast = gpu.shader_parts("rock shadows", &[shadow::CASTER_WGSL, include_str!("../shaders/rocks.wgsl"), include_str!("../shaders/rocks_shadow.wgsl")]);
            let pipeline = |label, module: &wgpu::ShaderModule, groups: &[Option<&wgpu::BindGroupLayout>], entry: Option<&str>, depth| {
                let layout = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some(label),
                    bind_group_layouts: groups,
                    ..Default::default()
                });
                gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module,
                        entry_point: Some("rock_vs"),
                        compilation_options: Default::default(),
                        buffers: &[
                            Some(wgpu::VertexBufferLayout {
                                array_stride: 24,
                                step_mode: wgpu::VertexStepMode::Vertex,
                                attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3],
                            }),
                            Some(wgpu::VertexBufferLayout {
                                array_stride: size_of::<Instance>() as u64,
                                step_mode: wgpu::VertexStepMode::Instance,
                                attributes: &wgpu::vertex_attr_array![2 => Float32x4, 3 => Float32x4],
                            }),
                        ],
                    },
                    primitive: Default::default(),
                    depth_stencil: Some(depth),
                    multisample: Default::default(),
                    fragment: entry.map(|entry| wgpu::FragmentState {
                        module,
                        entry_point: Some(entry),
                        compilation_options: Default::default(),
                        targets: const { &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })] },
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            };
            let greater = || wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            };
            let lights = [include_str!("../shaders/moon_light.wgsl"), include_str!("../shaders/ember_light.wgsl")];
            let make = |light| pipeline("rocks", &lit(light), &groups, Some("rock_fs"), greater());
            let (dust, fire) = both(|| make(lights[0]), || make(lights[1]));
            [dust, fire, pipeline("rock shadows", &cast, &caster, None, shadow::caster_depth())]
        });
        let (mut vertices, mut indices, mut meshes) = (Vec::<[Vec3; 2]>::new(), Vec::<u16>::new(), Vec::new());
        for shape in 0..SHAPES {
            meshes.push([1, 3].map(|detail| {
                let (points, triangles) = stone(shape as u32, detail);
                let (base, first) = (vertices.len() as u16, indices.len() as u32);
                vertices.extend(points);
                indices.extend(triangles.iter().map(|i| i + base));
                first..indices.len() as u32
            }));
        }
        let buffer = |label, data: &[u8], usage| {
            use wgpu::util::DeviceExt;
            gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents: data, usage })
        };
        Self {
            pipelines,
            lit: 0,
            vertices: buffer("rocks", bytemuck::cast_slice(&vertices), wgpu::BufferUsages::VERTEX),
            indices: buffer("rock indices", bytemuck::cast_slice(&indices), wgpu::BufferUsages::INDEX),
            meshes,
            instances: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rock places"),
                size: (MOST * size_of::<Instance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            cells: HashMap::new(),
            empty: Vec::new(),
            gathered: DVec3::INFINITY,
            center: DVec3::ZERO,
            draws: Vec::new(),
        }
    }

    /// Lay out the rocks around the eye on `body`, the `nth` in the list. True once all are there.
    pub fn update(&mut self, gpu: &Gpu, nth: usize, body: &dyn Ground, eye: DVec3) -> bool {
        self.lit = nth.saturating_sub(1);
        self.draws.clear();
        // Too high to make out even the largest.
        if body.has_air() || body.altitude(eye) - body.height(body.up(eye), 100.0) > 900.0 {
            self.cells.clear();
            self.empty.clear();
            self.gathered = DVec3::INFINITY;
            return true;
        }
        if !(self.gathered.distance(eye) < 8.0) {
            self.gathered = eye;
            self.center = body.center();
            // Keep the cells near the eye, and list the new ones.
            let near = cells_near(body, eye, REACH);
            self.cells.retain(|id, _| near.contains(id));
            self.empty = near.into_iter().filter(|id| !self.cells.contains_key(id)).collect();
        }
        for id in self.empty.split_off(self.empty.len().saturating_sub(FILLS_PER_FRAME)) {
            self.cells.insert(id, fill(body, id));
        }
        let mut sorted: Vec<Vec<Instance>> = vec![Vec::new(); SHAPES * 2];
        for rock in self.cells.values().flatten() {
            let at = (rock.at - eye).as_vec3();
            let seen = rock.size / at.length().max(0.1);
            // Growing out of the dust as you come near, so none ever pops up.
            let grown = (seen - SMALLEST) / (SMALLEST * 0.5);
            if grown > 0.0 {
                let size = rock.size * grown.min(1.0);
                sorted[rock.shape * 2 + (seen > FINE) as usize].push(Instance { at_size: at.extend(size).to_array(), turn: rock.turn.to_array() });
            }
        }
        let mut all: Vec<Instance> = Vec::new();
        for (n, group) in sorted.iter().enumerate() {
            let first = all.len();
            all.extend(group.iter().take(MOST - first));
            if all.len() > first {
                self.draws.push((self.meshes[n / 2][n % 2].clone(), first as u32..all.len() as u32));
            }
        }
        gpu.queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&all));
        self.empty.is_empty()
    }

    /// Middle and width of every rock wider than `size` metres within `reach`, to bump into.
    pub fn near(&self, position: DVec3, reach: f64, size: f32) -> impl Iterator<Item = (DVec3, f32)> {
        let all = self.cells.values().flatten().map(|r| (r.at, r.size));
        all.filter(move |(at, wide)| *wide > size && at.distance(position) < reach)
    }

    /// The same rocks as obstacles for a walker, measured from the centre of their body.
    pub fn solid_near(&self, position: DVec3, reach: f64) -> impl Iterator<Item = Trunk> {
        self.near(position, reach, SOLID).map(|(at, wide)| obstacle(at - self.center, wide))
    }

    /// Use what rocks are drawn from, without drawing one.
    pub fn touch(&self, pass: &mut wgpu::RenderPass<'_>) {
        self.touch_with(0..2, pass);
    }

    pub fn touch_shadow(&self, pass: &mut wgpu::RenderPass<'_>) {
        self.touch_with(2..3, pass);
    }

    fn touch_with(&self, which: Range<usize>, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint16);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_vertex_buffer(1, self.instances.slice(..));
        for pipeline in self.pipelines.get().into_iter().flat_map(|p| &p[which.clone()]) {
            pass.set_pipeline(pipeline);
            pass.draw_indexed(0..1, 0, 0..1);
        }
    }

    /// Bind groups are already set, as for the ground.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        self.draw_with(self.lit, pass);
    }

    pub fn draw_shadow(&self, pass: &mut wgpu::RenderPass<'_>) {
        self.draw_with(2, pass);
    }

    fn draw_with(&self, pipeline: usize, pass: &mut wgpu::RenderPass<'_>) {
        let Some(pipelines) = self.pipelines.get().filter(|_| !self.draws.is_empty()) else { return };
        pass.set_pipeline(&pipelines[pipeline]);
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint16);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        for (triangles, places) in &self.draws {
            // A draw that starts at instance 0 works on every driver.
            pass.set_vertex_buffer(1, self.instances.slice(places.start as u64 * size_of::<Instance>() as u64..));
            pass.draw_indexed(triangles.clone(), 0, 0..places.end - places.start);
        }
    }
}

fn cells_near(body: &dyn Ground, eye: DVec3, reach: f64) -> HashSet<TileId> {
    let level = finest_level(body.radius()) - 1;
    let up = body.up(eye);
    let (east, north) = (up.any_orthonormal_vector(), up.cross(up.any_orthonormal_vector()));
    let step = tree::tile_size(body.radius(), level) * 0.6;
    let n = (reach / step) as i32;
    (-n..=n)
        .flat_map(|i| (-n..=n).map(move |j| (i, j)))
        .filter(|(i, j)| i * i + j * j <= n * n)
        .map(|(i, j)| {
            let out = (east * i as f64 + north * j as f64) * step / body.radius();
            let (face, a, b) = tree::locate((up + out).normalize());
            let cells = (1u32 << level) as f64;
            let cell = |v: f64| (((v * 0.5 + 0.5) * cells) as u32).min((1 << level) - 1);
            TileId { body: 0, face, level, x: cell(a), y: cell(b) }
        })
        .collect()
}

/// Rocks near a place that stop a walker, found without drawing any.
pub fn solid(body: &dyn Ground, position: DVec3, reach: f64) -> Vec<Trunk> {
    let rocks = cells_near(body, position, reach).into_iter().flat_map(|id| fill(body, id));
    rocks.filter(|r| r.size > SOLID && r.at.distance(position) < reach).map(|r| obstacle(r.at - body.center(), r.size)).collect()
}

/// Rocks are broader than tall, and sit in the dust to their middle.
fn obstacle(base: DVec3, size: f32) -> Trunk {
    Trunk { base, radius: size * 0.42, height: size * 0.35 }
}

/// The rocks of one cell. The same every time.
fn fill(body: &dyn Ground, id: TileId) -> Vec<Rock> {
    let random = |k: i32, n: u32| super::ground::chance(id.x as i32 ^ (id.face as i32) << 28, id.y as i32, k as u32 * 64 + n);
    // Some stretches are strewn with them, others bare.
    let crowd = |size: u32| super::ground::chance((id.x / size) as i32, (id.y / size) as i32, size + id.face as u32);
    let crowd = (crowd(5) * 0.7 + crowd(2) * 0.5).powi(2);
    let landing = body.landing();
    (0..16)
        .filter(|k| random(*k, 0) < 0.10 + 0.90 * crowd)
        .filter_map(|k| {
            let dir = id.dir(random(k, 1) as f64, random(k, 2) as f64);
            // Many small ones for every large one.
            let size = (0.15 * random(k, 3).max(1e-4).powf(-0.6)).min(4.0);
            // Room to set down.
            if dir.distance(landing) * body.radius() < 9.0 + size as f64 * 8.0 {
                return None;
            }
            let ground = body.surface(dir, 0.0);
            // None afloat on fire.
            if ground.water > ground.height {
                return None;
            }
            let at = body.center() + dir * (body.radius() + ground.height + size as f64 * 0.04);
            let turn = Quat::from_euler(glam::EulerRot::XYZ, random(k, 4) * 6.283, random(k, 5) * 6.283, random(k, 6) * 6.283);
            Some(Rock { at, turn, size, shape: (random(k, 7) * SHAPES as f32) as usize % SHAPES })
        })
        .collect()
}

/// A broken stone about 1 across: a ball with flat faces struck off. Points with their directions, and triangles.
fn stone(seed: u32, detail: u32) -> (Vec<[Vec3; 2]>, Vec<u16>) {
    let (mut points, mut triangles) = octahedron();
    for _ in 0..detail {
        let mut middle = HashMap::new();
        triangles = triangles
            .chunks(3)
            .flat_map(|t| {
                let [ab, bc, ca] = [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])].map(|(a, b)| {
                    *middle.entry((a.min(b), a.max(b))).or_insert_with(|| {
                        points.push((points[a as usize] + points[b as usize]).normalize());
                        points.len() as u16 - 1
                    })
                });
                [t[0], ab, ca, ab, t[1], bc, ca, bc, t[2], ab, bc, ca]
            })
            .collect();
    }
    let r = |k: i32, n: u32| super::ground::chance(k, seed as i32, 900 + n);
    let cuts: Vec<(Vec3, f32)> = (0..11)
        .map(|k| {
            let z = r(k, 0) * 2.0 - 1.0;
            let (s, c) = (r(k, 1) * 6.283).sin_cos();
            ((Vec3::new(c, s, 0.0) * (1.0 - z * z).sqrt()).with_z(z), 0.52 + 0.38 * r(k, 2))
        })
        .collect();
    let squash = Vec3::new(1.0, 0.75 + 0.2 * r(50, 3), 0.62 + 0.25 * r(51, 3));
    let shaped: Vec<Vec3> = points
        .iter()
        .map(|p| {
            let far = cuts.iter().map(|(n, d)| d / p.dot(*n).max(1e-3)).fold(1.0, f32::min);
            *p * far * squash * 0.5
        })
        .collect();
    let mut normals = vec![Vec3::ZERO; shaped.len()];
    for t in triangles.chunks(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| shaped[i as usize]);
        for i in t {
            normals[*i as usize] += (b - a).cross(c - a);
        }
    }
    (shaped.iter().zip(normals).map(|(p, n)| [*p, n.normalize()]).collect(), triangles)
}

fn octahedron() -> (Vec<Vec3>, Vec<u16>) {
    let points = vec![Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];
    (points, vec![0, 2, 4, 2, 1, 4, 1, 3, 4, 3, 0, 4, 2, 0, 5, 1, 2, 5, 3, 1, 5, 0, 3, 5])
}
