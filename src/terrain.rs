//! Ground as a cube-sphere quadtree. Rough stand-in: tiles build in one go and pop.

use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec3};
use rayon::prelude::*;

use crate::gpu::{DEPTH_FORMAT, Gpu, HDR_FORMAT};
use crate::planet::{PLANET_RADIUS, Planet};
use crate::renderer::Globals;
use crate::shadow::{self, Cascade, Shadow};
use crate::view::View;

const N: usize = 32;
const MAX_LEVEL: u8 = 21;
const KEEP: usize = 1500;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    face: u8,
    level: u8,
    x: u32,
    y: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    pos: Vec3,
    normal: Vec3,
    cover: [f32; 4],
}

struct Tile {
    origin: DVec3,
    vertices: wgpu::Buffer,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    used: u64,
}

/// What the ground costs, for metrics.json.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct TerrainStats {
    pub tiles_drawn: usize,
    pub tiles_missing: usize,
    pub switches: u32,
}

pub struct Terrain {
    pub stats: TerrainStats,
    planet: Arc<Planet>,
    pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    indices: wgpu::Buffer,
    index_count: u32,
    tiles: HashMap<Key, Tile>,
    visible: Vec<Key>,
    tick: u64,
}

fn face_dir(face: u8, u: f64, v: f64) -> DVec3 {
    match face {
        0 => DVec3::new(1.0, v, -u),
        1 => DVec3::new(-1.0, v, u),
        2 => DVec3::new(u, 1.0, -v),
        3 => DVec3::new(u, -1.0, v),
        4 => DVec3::new(u, v, 1.0),
        _ => DVec3::new(-u, v, -1.0),
    }
    .normalize()
}

impl Key {
    fn dir(&self, s: f64, t: f64) -> DVec3 {
        let size = 2.0 / (1u64 << self.level) as f64;
        face_dir(self.face, -1.0 + (self.x as f64 + s) * size, -1.0 + (self.y as f64 + t) * size)
    }
    fn width(&self) -> f64 {
        PLANET_RADIUS * 1.6 / (1u64 << self.level) as f64
    }
}

impl Terrain {
    pub fn new(gpu: &Gpu, globals: &Globals, shadow: &Shadow, planet: Arc<Planet>) -> Self {
        let layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tile"),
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
        let module = gpu.shader_parts("terrain", &[shadow::WGSL, include_str!("shaders/terrain.wgsl")]);
        let pipeline_layout = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terrain"),
            bind_group_layouts: &[Some(&globals.layout), Some(&shadow.layout), Some(&layout)],
            ..Default::default()
        });
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4],
        })];
        let pipeline = gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &buffers,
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
        let caster = gpu.shader_parts("terrain shadow", &[shadow::CASTER_WGSL, include_str!("shaders/terrain_shadow.wgsl")]);
        let caster_layout = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terrain shadow"),
            bind_group_layouts: &[Some(&globals.layout), Some(&shadow.caster_layout), Some(&layout)],
            ..Default::default()
        });
        let shadow_pipeline = gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain shadow"),
            layout: Some(&caster_layout),
            vertex: wgpu::VertexState {
                module: &caster,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            primitive: Default::default(),
            depth_stencil: Some(shadow::caster_depth()),
            multisample: Default::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        // One extra ring of vertices on each side hangs down to hide cracks.
        let row = (N + 3) as u32;
        let mut index = Vec::new();
        for y in 0..row - 1 {
            for x in 0..row - 1 {
                let i = y * row + x;
                index.extend([i, i + 1, i + row, i + row, i + 1, i + row + 1]);
            }
        }
        let indices = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tile indices"),
            size: (index.len() * 4) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        gpu.queue.write_buffer(&indices, 0, bytemuck::cast_slice(&index));
        Self {
            stats: TerrainStats::default(),
            planet,
            pipeline,
            shadow_pipeline,
            layout,
            indices,
            index_count: index.len() as u32,
            tiles: HashMap::new(),
            visible: Vec::new(),
            tick: 0,
        }
    }

    /// Returns true when every tile this view wants is loaded.
    pub fn update(&mut self, gpu: &Gpu, view: &View, size: (u32, u32)) -> bool {
        self.tick += 1;
        self.visible.clear();
        let pixels = size.1 as f64 / (view.fov_y as f64 * 0.5).tan() * 0.5;
        let mut stack: Vec<Key> = (0..6).map(|face| Key { face, level: 0, x: 0, y: 0 }).collect();
        while let Some(k) = stack.pop() {
            let dir = k.dir(0.5, 0.5);
            let ground = dir * (PLANET_RADIUS + self.planet.height(dir, k.width()));
            let dist = (ground.distance(view.eye) - k.width() * 0.75).max(1.0);
            // Behind the horizon.
            let eye_r = view.eye.length();
            let reach = (eye_r * eye_r - PLANET_RADIUS * PLANET_RADIUS).max(0.0).sqrt() + 350_000.0;
            if dist > reach + k.width() {
                continue;
            }
            if k.level < MAX_LEVEL && k.width() / N as f64 / dist * pixels > 5.0 {
                for i in 0..4 {
                    stack.push(Key { face: k.face, level: k.level + 1, x: k.x * 2 + (i & 1), y: k.y * 2 + (i >> 1) });
                }
            } else {
                self.visible.push(k);
            }
        }
        let missing: Vec<Key> = self.visible.iter().copied().filter(|k| !self.tiles.contains_key(k)).collect();
        let planet = &self.planet;
        let built: Vec<_> = missing.par_iter().map(|k| (*k, build(planet, *k))).collect();
        self.stats.tiles_drawn = self.visible.len();
        for (k, (origin, vertices)) in built {
            let tile = self.upload(gpu, origin, &vertices);
            self.tiles.insert(k, tile);
        }
        for k in &self.visible {
            let t = self.tiles.get_mut(k).unwrap();
            t.used = self.tick;
            let o = (t.origin - view.eye).as_vec3();
            gpu.queue.write_buffer(&t.uniform, 0, bytemuck::cast_slice(&[o.x, o.y, o.z, 0.0f32]));
        }
        if self.tiles.len() > KEEP {
            let tick = self.tick;
            self.tiles.retain(|_, t| t.used + 60 > tick);
        }
        true
    }

    fn upload(&self, gpu: &Gpu, origin: DVec3, vertices: &[Vertex]) -> Tile {
        let buffer = |label, size, usage| {
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let vb = buffer("tile", size_of_val(vertices) as u64, wgpu::BufferUsages::VERTEX);
        gpu.queue.write_buffer(&vb, 0, bytemuck::cast_slice(vertices));
        let uniform = buffer("tile offset", 16, wgpu::BufferUsages::UNIFORM);
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tile"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        Tile { origin, vertices: vb, uniform, bind_group, used: self.tick }
    }

    /// Where the drawn ground is along `dir`, metres above sea level.
    pub fn drawn_height(&self, _dir: DVec3) -> Option<f64> {
        None
    }

    pub fn draw(&self, globals: &Globals, shadow: &Shadow, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &shadow.bind_group, &[]);
        self.draw_tiles(pass, |_| true);
    }

    /// Groups 0 and 1 are already bound by `Shadow::begin`.
    pub fn draw_shadow(&self, pass: &mut wgpu::RenderPass<'_>, cascade: &Cascade) {
        pass.set_pipeline(&self.shadow_pipeline);
        self.draw_tiles(pass, |k| cascade.touches(self.tiles[k].origin, k.width() * 0.8));
    }

    fn draw_tiles(&self, pass: &mut wgpu::RenderPass<'_>, wanted: impl Fn(&Key) -> bool) {
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        for k in self.visible.iter().filter(|k| wanted(k)) {
            let t = &self.tiles[k];
            pass.set_bind_group(2, &t.bind_group, &[]);
            pass.set_vertex_buffer(0, t.vertices.slice(..));
            pass.draw_indexed(0..self.index_count, 0, 0..1);
        }
    }
}

fn build(planet: &Planet, key: Key) -> (DVec3, Vec<Vertex>) {
    let step = key.width() / N as f64;
    let center = key.dir(0.5, 0.5);
    let origin = center * (PLANET_RADIUS + planet.height(center, step * 2.0));
    let row = N + 3;
    let at = |i: usize, j: usize| {
        let f = |v: usize| (v as f64 - 1.0) / N as f64;
        let dir = key.dir(f(i), f(j));
        let s = planet.surface(dir, step * 2.0);
        (dir, s)
    };
    let samples: Vec<_> = (0..row * row).map(|n| at(n % row, n / row)).collect();
    let point = |n: usize| samples[n].0 * (PLANET_RADIUS + samples[n].1.height.max(0.0)) - origin;
    let mut out = Vec::with_capacity(row * row);
    for j in 0..row {
        for i in 0..row {
            let n = j * row + i;
            let (l, r) = (n - (i > 0) as usize, n + (i + 1 < row) as usize);
            let (d, u) = (if j > 0 { n - row } else { n }, if j + 1 < row { n + row } else { n });
            let mut normal = (point(r) - point(l)).cross(point(u) - point(d)).normalize();
            let (dir, s) = samples[n];
            if normal.dot(dir) < 0.0 {
                normal = -normal;
            }
            let edge = i == 0 || j == 0 || i == row - 1 || j == row - 1;
            // Skirts sit on the tile's own border and drop straight down.
            let m = j.clamp(1, row - 2) * row + i.clamp(1, row - 2);
            let pos = if edge { point(m) - samples[m].0 * step * 4.0 } else { point(n) };
            out.push(Vertex {
                pos: pos.as_vec3(),
                normal: normal.as_vec3(),
                cover: [s.rock, s.snow, s.sand, s.forest],
            });
        }
    }
    (origin, out)
}
