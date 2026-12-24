//! Placing and drawing plants.
//!
//! `place` decides where plants stand, `stream` keeps the cells around the eye loaded, and this
//! file draws them: a compute pass picks what is visible and at which level of detail, then one
//! indirect draw per mesh. Beyond the meshes stand impostors (`impostor`), and beyond those the
//! ground itself takes on the colour of the canopy.

mod impostor;
mod mood;
pub mod place;
mod stream;

use std::ops::Range;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Vec3, Vec4};
use wgpu::util::DeviceExt;

use crate::flora::{Flora, Kind, TextureArray, Vertex};
use crate::gpu::{DEPTH_FORMAT, Gpu, HDR_FORMAT, Later, both};
use crate::planet::{PLANET_RADIUS, Planet};
use crate::renderer::{Globals, Targets};
use crate::shadow::{self, Cascade, Glow, Shadow};
use crate::view::View;
use place::kind_range;
pub use place::{Placement, Trunk, plants};
pub use stream::PlantsMissing;
use stream::Stream;

const COMMON: &str = include_str!("shaders/forest_common.wgsl");
const DRAW: &str = include_str!("shaders/forest.wgsl");

/// Plants the camera and one shadow map can draw.
const VISIBLE: u32 = 300_000;
const CASTING: u32 = 150_000;
const LODS: usize = 3;
/// Canopy round the eye beyond which trees get simpler sooner, see `Stream::crowd`.
const CROWD: f32 = 12.0;
/// The plants are the same in every game.
const SEED: u32 = 1;
/// Rings of far trees around the eye, nearest first. Matches forest_common.wgsl.
const FAR_RINGS: usize = 8;

const VERTEX: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: size_of::<Vertex>() as u64,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4, 2 => Float32x2, 3 => Unorm8x4, 4 => Uint8x4],
};

/// Matches `Shape` in forest_common.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Shape {
    until: [f32; 3],
    range: f32,
    height: f32,
    radius: f32,
    middle: f32,
    reach: f32,
    bin: u32,
    impostor: i32,
    dithers: u32,
    pad: u32,
}

/// Matches `View` in forest_common.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ViewUniform {
    view_proj: Mat4,
    planes: [Vec4; 6],
    chunks: u32,
    detail: f32,
    smallest: f32,
    is_shadow: u32,
    toward: Vec4,
    trees: Vec4,
}

/// Arguments of an indexed indirect draw.
#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct DrawArgs {
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
}

/// Everything one camera or shadow cascade needs to pick and draw plants.
struct Viewpoint {
    uniform: wgpu::Buffer,
    chunks: wgpu::Buffer,
    counts: wgpu::Buffer,
    visible: wgpu::Buffer,
    draws: wgpu::Buffer,
    cull: wgpu::BindGroup,
    draw: wgpu::BindGroup,
    pages: Vec<[u32; 2]>,
}

struct Cull {
    count: wgpu::ComputePipeline,
    offsets: wgpu::ComputePipeline,
    list: wgpu::ComputePipeline,
}

/// What the driver takes a while over. From orbit there are no plants to see, so it comes after the first view.
struct Made {
    cull: Cull,
    pipelines: Pipelines,
    casters: Pipelines,
    textures: wgpu::BindGroup,
    texture_bytes: u64,
}

struct Pipelines {
    solid: wgpu::RenderPipeline,
    leaf: wgpu::RenderPipeline,
    far: wgpu::RenderPipeline,
}

/// What the last frame drew. Slow to read, for captures and tuning.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Stats {
    pub plants_loaded: usize,
    pub cells_loaded: usize,
    /// Share of the plant buffer in use.
    pub pages_used: f64,
    pub plants_drawn: u32,
    pub impostors_drawn: u32,
    pub triangles: u64,
    pub triangles_by_kind: Vec<(String, [u64; LODS])>,
    /// Triangles in each shadow map the last time it was drawn.
    pub shadow_triangles: Vec<u64>,
    pub megabytes: f64,
    /// See `Stream::crowd`, and what it makes of the distances at which trees get simpler.
    pub crowd: f32,
    pub tree_detail: f32,
}

/// Trunks, logs and boulders around a walker, looked up again only after a few steps.
#[derive(Default)]
pub struct Trees {
    pub near: Vec<Trunk>,
    /// What hides the sky from someone on the ground: middle and radius of the crowns around.
    pub crowns: Vec<(DVec3, f64)>,
    asked: DVec3,
}

impl Trees {
    pub fn follow(&mut self, forest: &Forest, eye: DVec3) {
        if self.asked.distance(eye) > 4.0 {
            let dir = eye.normalize();
            let low = eye.length() - PLANET_RADIUS - forest.planet.height(dir, 100.0) < 200.0;
            // Measured along the ground, so someone high in the air still meets the trees they pass.
            let below = dir * (PLANET_RADIUS + forest.planet.height(dir, 0.0));
            self.near = if low { forest.trunks_near(below, 12.0) } else { Vec::new() };
            // At the height of the eyes the fins of a great trunk stand out further than its core.
            self.near.iter_mut().filter(|t| t.height > 15.0).for_each(|t| t.radius *= 1.3);
            self.near.extend(forest.stream.solid(below, 12.0).filter(|_| low));
            let standing = eye.distance(below) < 6.0;
            self.crowns = if standing { forest.placement.crowns_near(&forest.planet, below, 80.0) } else { Vec::new() };
            self.asked = eye;
        }
    }
}

pub struct Forest {
    planet: Arc<Planet>,
    pub placement: Arc<Placement>,
    stream: Stream,
    flora: Flora,
    args: Vec<DrawArgs>,
    bins: u32,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    made: Later<Made>,
    main: Viewpoint,
    /// One per shadow map.
    shadows: Vec<Viewpoint>,
    bin_step: u32,
    /// Multiplies the distance at which plants swap to simpler meshes.
    pub detail: f32,
    /// The same for trees alone, less where they crowd round the eye. Set by `stream`.
    tree_detail: f32,
    crowd: f32,
}

/// Where everything grows, for those who need no picture of it.
pub fn placement(planet: &Planet) -> Placement {
    let flora = Flora::load(SEED).map_or_else(|| Flora::build(SEED), |(flora, _)| flora);
    Placement::new(planet, place::plants(&flora))
}

impl Forest {
    pub fn new(gpu: &Gpu, globals: &Globals, shadow: &Shadow, planet: Arc<Planet>) -> Self {
        let device = &gpu.device;
        // Plants grow while everything else is set up.
        let growing = std::thread::spawn(|| match Flora::load(SEED) {
            Some((flora, _)) => (flora, true),
            None => (Flora::build(SEED), false),
        });
        let draw_layout = draw_layout(device);
        let texture_layout = texture_layout(device);
        let cull_layout = cull_layout(device);
        let (flora, saved) = growing.join().expect("the plants could not grow");
        let placement = Arc::new(Placement::new(&planet, place::plants(&flora)));
        let mut stream = Stream::new(device, planet.clone(), placement.clone());

        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("plant vertices"),
            contents: bytemuck::cast_slice(&flora.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("plant indices"),
            contents: bytemuck::cast_slice(&flora.indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        // The rings of impostors come first, then three bins per shape. Two draws per bin: solid, then leaves.
        let mut shapes = Vec::new();
        let mut args = [DrawArgs { index_count: 6, ..Default::default() }, DrawArgs::default()].repeat(FAR_RINGS);
        let mut subjects = Vec::new();
        for species in &flora.species {
            for v in &species.variants {
                let tree = matches!(species.kind, Kind::Canopy | Kind::Midstorey | Kind::TreeFern);
                let lods: Vec<_> = v.lods.iter().take(LODS).collect();
                let middle = if matches!(species.kind, Kind::Vine | Kind::Beard) { -v.height * 0.5 } else { v.height * 0.5 };
                let reach = near_reach(&flora, lods[0].mesh, middle);
                shapes.push(Shape {
                    until: [0, 1, 2].map(|i| lods[i].until),
                    range: kind_range(species.kind) as f32,
                    height: v.height,
                    radius: v.radius,
                    middle,
                    reach,
                    bin: args.len() as u32 / 2,
                    impostor: if tree { subjects.len() as i32 } else { -1 },
                    dithers: (tree || matches!(species.kind, Kind::Giant | Kind::Beacon | Kind::Pipes)) as u32,
                    pad: 0,
                });
                for l in &lods {
                    let m = &flora.meshes[l.mesh];
                    for r in [&m.solid, &m.cutout] {
                        args.push(DrawArgs {
                            index_count: r.len() as u32,
                            first_index: r.start,
                            ..Default::default()
                        });
                    }
                }
                if tree {
                    let m = &flora.meshes[lods[0].mesh];
                    subjects.push(impostor::Subject {
                        indices: [m.solid.clone(), m.cutout.clone()],
                        middle,
                        reach,
                    });
                }
            }
        }
        let bins = args.len() as u32 / 2;
        stream.reaches = shapes.iter().map(|s| s.reach).collect();
        let shape_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("plant shapes"),
            contents: bytemuck::cast_slice(&shapes),
            usage: wgpu::BufferUsages::STORAGE,
        });

        let bin_step = device.limits().min_uniform_buffer_offset_alignment.max(16);
        let mut bin_data = vec![0u8; (bin_step * bins) as usize];
        for i in 0..bins {
            let at = (i * bin_step) as usize;
            bin_data[at..at + 4].copy_from_slice(&i.to_ne_bytes());
        }
        let bin_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("plant bins"),
            contents: &bin_data,
            usage: wgpu::BufferUsages::UNIFORM,
        });

        let view = |most| Viewpoint::new(device, &cull_layout, &draw_layout, &stream, &shape_buffer, &bin_buffer, bins, most);
        let main = view(VISIBLE);
        let shadows = (0..shadow::MAX_LEVELS).map(|_| view(CASTING)).collect();
        // Vertices are on the graphics card now, and pixels will be.
        let known = Flora { meshes: flora.meshes.clone(), species: flora.species.clone(), ..Default::default() };
        let shared = [&globals.layout, &shadow.layout, &shadow.caster_layout].map(Clone::clone);
        let meshes = (vertices.clone(), indices.clone());
        let made = gpu.later(move |gpu| {
            let (device, (vertices, indices)) = (&gpu.device, meshes);
            let [globals, lit, shaded] = &shared;
            let module = gpu.shader_parts("forest", &[shadow::WGSL, COMMON, DRAW]);
            let layouts = |group_1| [Some(globals), Some(group_1), Some(&draw_layout), Some(&texture_layout)];
            let ((pipelines, casters), (cull, baker)) = both(
                || both(|| Pipelines::new(device, &module, &layouts(lit), false), || Pipelines::new(device, &module, &layouts(shaded), true)),
                || both(|| Cull::new(gpu, &cull_layout), || impostor::Baker::new(gpu, &texture_layout)),
            );
            let maps = [
                upload(gpu, &flora.textures.albedo, impostor::ALBEDO),
                upload(gpu, &flora.textures.detail, impostor::DETAIL),
            ];
            let near = sampler(device, wgpu::AddressMode::Repeat, 8);
            let far = sampler(device, wgpu::AddressMode::ClampToEdge, 1);
            let textures = |atlas: [&wgpu::TextureView; 2]| {
                use wgpu::BindingResource::{Sampler, TextureView};
                let all = [
                    TextureView(&maps[0].0),
                    TextureView(&maps[1].0),
                    Sampler(&near),
                    TextureView(atlas[0]),
                    TextureView(atlas[1]),
                    Sampler(&far),
                ];
                let entries: Vec<_> =
                    all.into_iter().enumerate().map(|(i, resource)| wgpu::BindGroupEntry { binding: i as u32, resource }).collect();
                device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("plant textures"), layout: &texture_layout, entries: &entries })
            };
            let blank = impostor::blank(gpu);
            let baking = textures([&blank[0], &blank[1]]);
            let atlas = impostor::bake(gpu, &baker, &subjects, (&vertices, &indices), &baking);
            let textures = textures([&atlas.albedo, &atlas.detail]);
            let texture_bytes = maps[0].1 + maps[1].1 + atlas.bytes;
            if !saved {
                std::thread::spawn(move || flora.save(SEED));
            }
            Made { cull, pipelines, casters, textures, texture_bytes }
        });
        Self {
            planet,
            placement,
            stream,
            flora: known,
            args,
            bins,
            vertices,
            indices,
            made,
            main,
            shadows,
            bin_step,
            detail: 1.6,
            tree_detail: 1.0,
            crowd: 0.0,
        }
    }

    /// Recreate whatever depends on the screen size.
    pub fn resize(&mut self, _gpu: &Gpu, _targets: &Targets) {}

    /// Ask for the plants this view needs. True once nothing is left to load.
    pub fn stream(&mut self, gpu: &Gpu, view: &View) -> bool {
        let ready = self.stream.update(&gpu.queue, view);
        // Past the landing up to three times as many trees stand within reach as at the landing, most of their crowns
        // out of sight overhead. Keep what they cost together about the same.
        self.crowd = self.stream.crowd(view.eye);
        let away = self.placement.away(view.eye.normalize());
        self.tree_detail = 1.0 - away * (1.0 - (CROWD / self.crowd.max(CROWD)).sqrt().max(0.42));
        ready
    }

    /// Plants the last view wanted that were still growing.
    pub fn missing(&self) -> PlantsMissing {
        self.stream.missing()
    }

    /// Lights of luminous plants near the eye.
    pub fn glows(&self, eye: DVec3) -> Vec<Glow> {
        self.stream.glows(eye, 70.0)
    }

    /// Grow the one nearest cell of every layer right away, or take them out again.
    pub fn sample(&mut self, gpu: &Gpu, eye: DVec3) {
        self.stream.sample(&gpu.queue, eye);
    }

    pub fn clear(&mut self) {
        self.stream.clear();
    }

    /// Plants and cells in memory.
    pub fn loaded(&self) -> (usize, usize) {
        self.stream.loaded()
    }

    pub fn planet(&self) -> &Arc<Planet> {
        &self.planet
    }

    /// Trunks near `pos`, to bump into.
    pub fn trunks_near(&self, pos: DVec3, radius: f64) -> Vec<Trunk> {
        self.placement.trunks_near(&self.planet, pos, radius)
    }

    /// All that stands in the way of something large: trunks, small trees, logs and boulders.
    pub fn obstacles(&self, pos: DVec3, radius: f64) -> Vec<Trunk> {
        let mut out = self.trunks_near(pos, radius);
        out.extend(self.stream.solid(pos, radius));
        out
    }

    /// Pick what this frame draws. Runs before any pass that draws plants.
    pub fn cull(&mut self, gpu: &Gpu, globals: &Globals, targets: &Targets, encoder: &mut wgpu::CommandEncoder) {
        self.stream.place_cells(&gpu.queue, &globals.view);
        let Some(made) = self.made.get() else { return };
        let m = globals.frame.view_proj;
        let pixel = globals.view.fov_y / targets.size.1 as f32;
        let uniform = ViewUniform {
            view_proj: m,
            planes: planes(m),
            chunks: 0,
            // Mesh distances are meant for a 1080 line picture at a normal field of view.
            detail: self.detail * (0.9 / 1080.0 / pixel).clamp(0.5, 2.0),
            smallest: pixel * 0.7,
            is_shadow: 0,
            toward: Vec4::ZERO,
            trees: Vec4::splat(self.tree_detail),
        };
        self.main.prepare(gpu, &self.stream, globals.view.eye, uniform, &self.args, encoder);
        self.main.pick(&made.cull, encoder);
    }

    pub fn draw(&self, globals: &Globals, shadow: &Shadow, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &shadow.bind_group, &[]);
        self.draw_parts(&self.main, false, pass, 0..3);
    }

    /// Use what every plant is drawn from, without drawing one. See `Renderer::keep_at_hand`.
    pub fn touch(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(made) = self.made.get() else { return };
        self.touch_with(made, &self.main, &made.pipelines, pass);
    }

    /// The same for its shadows in every map.
    pub fn touch_shadows(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(made) = self.made.get() else { return };
        self.shadows.iter().for_each(|v| self.touch_with(made, v, &made.casters, pass));
    }

    fn touch_with(&self, made: &Made, view: &Viewpoint, pipelines: &Pipelines, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_bind_group(3, &made.textures, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_bind_group(2, &view.draw, &[FAR_RINGS as u32 * self.bin_step]);
        for pipeline in [&pipelines.solid, &pipelines.leaf] {
            pass.set_pipeline(pipeline);
            pass.draw_indexed(0..1, 0, 0..1);
        }
        pass.set_bind_group(2, &view.draw, &[0]);
        pass.set_pipeline(&pipelines.far);
        pass.draw(0..1, 0..1);
    }

    /// Pick the plants that cast into each map being redrawn. Runs before the shadow passes.
    pub fn cull_shadows(&mut self, gpu: &Gpu, globals: &Globals, cascades: &[Cascade], encoder: &mut wgpu::CommandEncoder) {
        let Some(made) = self.made.get() else { return };
        for c in cascades {
            let texel = c.texel as f32;
            let uniform = ViewUniform {
                view_proj: c.view_proj,
                planes: planes(c.view_proj),
                chunks: 0,
                // Shadows hide a lot: meshes much simpler than the ones that cast them look the same.
                detail: self.detail * (0.012 / texel).clamp(0.02, 0.22),
                smallest: 0.0,
                is_shadow: 1,
                // Grass and herbs only cast into the finest map, where their shadows can be seen.
                toward: c.sun.as_vec3().extend(texel * 9.0),
                trees: Vec4::splat(self.tree_detail),
            };
            let v = &mut self.shadows[c.index];
            // Nothing that grows is big enough to show in the widest maps.
            if self.stream.widest < uniform.toward.w {
                v.pages.clear();
                continue;
            }
            v.prepare(gpu, &self.stream, globals.view.eye, uniform, &self.args, encoder);
            v.pick(&made.cull, encoder);
        }
    }

    pub fn draw_shadow(&self, pass: &mut wgpu::RenderPass<'_>, cascade: &Cascade) {
        self.draw_parts(&self.shadows[cascade.index], true, pass, 0..3);
    }

    /// Some of what `draw` or `draw_shadow` does in one go, for timing: solid parts, leaves, far trees.
    pub fn draw_part(&self, globals: &Globals, shadow: &Shadow, pass: &mut wgpu::RenderPass<'_>, parts: Range<usize>) {
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &shadow.bind_group, &[]);
        self.draw_parts(&self.main, false, pass, parts);
    }

    pub fn draw_shadow_part(&self, pass: &mut wgpu::RenderPass<'_>, cascade: &Cascade, part: usize) {
        self.draw_parts(&self.shadows[cascade.index], true, pass, part..part + 1);
    }

    fn draw_parts(&self, v: &Viewpoint, casts: bool, pass: &mut wgpu::RenderPass<'_>, parts: Range<usize>) {
        let Some(made) = self.made.get().filter(|_| !v.pages.is_empty()) else { return };
        let p = if casts { &made.casters } else { &made.pipelines };
        pass.set_bind_group(3, &made.textures, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        // Solid parts first: trunks and rocks hide a lot of leaves.
        for (kind, pipeline) in [&p.solid, &p.leaf].into_iter().enumerate().filter(|(k, _)| parts.contains(k)) {
            pass.set_pipeline(pipeline);
            // The most detailed meshes are the nearest.
            for lod in 0..LODS {
                for bin in (FAR_RINGS + lod..self.bins as usize).step_by(LODS) {
                    let draw = bin * 2 + kind;
                    if self.args[draw].index_count > 0 {
                        pass.set_bind_group(2, &v.draw, &[bin as u32 * self.bin_step]);
                        pass.draw_indexed_indirect(&v.draws, (draw * size_of::<DrawArgs>()) as u64);
                    }
                }
            }
        }
        if parts.contains(&2) {
            pass.set_pipeline(&p.far);
            for ring in 0..FAR_RINGS {
                pass.set_bind_group(2, &v.draw, &[ring as u32 * self.bin_step]);
                pass.draw_indirect(&v.draws, (ring * 2 * size_of::<DrawArgs>()) as u64);
            }
        }
    }

    /// Print what grows around `dir`, per hectare and layer. For tuning.
    pub fn census(&self, dir: DVec3) {
        for (layer, l) in place::LAYERS.iter().enumerate() {
            let mut cells = Vec::new();
            let eye = dir * (dir.length_recip() * (crate::planet::PLANET_RADIUS + self.planet.height(dir, 0.0)));
            self.placement.cells_near(&self.planet, layer, eye, l.range.min(400.0), &mut Default::default(), &mut cells);
            let start = std::time::Instant::now();
            let mut by_kind: Vec<(Kind, usize)> = Vec::new();
            for (id, _) in &cells {
                for p in self.placement.grow(&self.planet, *id).plants {
                    let kind = self.placement.plants[(p.shape_sky_random & 0xfff) as usize].kind;
                    match by_kind.iter_mut().find(|k| k.0 == kind) {
                        Some(k) => k.1 += 1,
                        None => by_kind.push((kind, 1)),
                    }
                }
            }
            let hectares = cells.len() as f64 * place::square_size(l.cell).powi(2) / 1e4;
            let total: usize = by_kind.iter().map(|k| k.1).sum();
            let each = start.elapsed().as_secs_f64() * 1e6 / total.max(1) as f64;
            let rows: Vec<_> = by_kind.iter().map(|(k, n)| format!("{k:?} {:.1}", *n as f64 / hectares)).collect();
            println!("layer {layer}: {} per hectare, {each:.1} us each", rows.join(", "));
        }
        for p in &self.placement.plants {
            println!("  {:?}: {:.1} m tall, crown {:.1}, attach {}", p.kind, p.height, p.crown_radius, p.attach.len());
        }
    }

    /// How many plants landed in each bin of a view. Waits for the GPU.
    fn counts(&self, gpu: &Gpu, view: &Viewpoint) -> Vec<u32> {
        let size = self.bins as u64 * 4;
        let copy = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("forest stats"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&view.visible, size, &copy, 0, size);
        gpu.queue.submit([encoder.finish()]);
        copy.map_async(wgpu::MapMode::Read, .., |r| r.expect("could not read forest stats"));
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = copy.get_mapped_range(..).unwrap();
        bytemuck::cast_slice(&data).to_vec()
    }

    /// Triangles in one plant of a bin.
    fn bin_triangles(&self, bin: usize) -> u64 {
        if bin < FAR_RINGS { 2 } else { (self.args[bin * 2].index_count + self.args[bin * 2 + 1].index_count) as u64 / 3 }
    }

    /// Read back what the last frame drew. Waits for the GPU.
    pub fn stats(&self, gpu: &Gpu) -> Stats {
        let counts = self.counts(gpu, &self.main);
        let total = |counts: Vec<u32>| counts.iter().enumerate().map(|(i, n)| *n as u64 * self.bin_triangles(i)).sum();
        let shadow_triangles = self.shadows.iter().map(|v| total(self.counts(gpu, v))).collect();
        let (plants_loaded, cells_loaded) = self.stream.loaded();
        let mut out = Stats { plants_loaded, cells_loaded, pages_used: self.stream.pages_used(), impostors_drawn: counts[..FAR_RINGS].iter().sum(), shadow_triangles, ..Default::default() };
        out.triangles = out.impostors_drawn as u64 * 2;
        let mut bin = FAR_RINGS;
        for s in &self.flora.species {
            let mut by_lod = [0; LODS];
            for _ in &s.variants {
                for sum in &mut by_lod {
                    *sum += counts[bin] as u64 * self.bin_triangles(bin);
                    out.plants_drawn += counts[bin];
                    bin += 1;
                }
            }
            out.triangles += by_lod.iter().sum::<u64>();
            out.triangles_by_kind.push((s.name.to_string(), by_lod));
        }
        let buffers = [&self.stream.plants, &self.stream.cell_buffer, &self.vertices, &self.indices, ];
        let views = self.shadows.iter().chain([&self.main]).map(|v| v.visible.size() + v.chunks.size()).sum::<u64>();
        let bytes = self.made.get().map_or(0, |m| m.texture_bytes) + views + buffers.iter().map(|b| b.size()).sum::<u64>();
        out.megabytes = bytes as f64 / 1e6;
        (out.crowd, out.tree_detail) = (self.crowd, self.tree_detail);
        out
    }
}

/// How far a mesh reaches from the point `middle` metres above its origin.
fn near_reach(flora: &Flora, mesh: usize, middle: f32) -> f32 {
    let m = &flora.meshes[mesh];
    let center = Vec3::new(0.0, middle, 0.0);
    (m.solid.clone().chain(m.cutout.clone()))
        .map(|i| {
            let v = &flora.vertices[flora.indices[i as usize] as usize];
            Vec3::from(v.pos).distance(center)
        })
        .fold(0.1, f32::max)
}

/// The six sides of what `m` shows, pointing in. Works for either depth direction.
fn planes(m: Mat4) -> [Vec4; 6] {
    let (x, y, z, w) = (m.row(0), m.row(1), m.row(2), m.row(3));
    [w + x, w - x, w + y, w - y, z, w - z].map(|p| {
        let n = p.truncate().length();
        // An infinite far plane has no direction and hides nothing.
        if n > 1e-6 { p / n } else { Vec4::W }
    })
}

fn storage_entry(binding: u32, stages: wgpu::ShaderStages, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: stages,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn uniform_entry(binding: u32, stages: wgpu::ShaderStages, dynamic: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: stages,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: dynamic,
            min_binding_size: None,
        },
        count: None,
    }
}

fn draw_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let vertex = wgpu::ShaderStages::VERTEX;
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("plants"),
        entries: &[
            uniform_entry(0, vertex, false),
            storage_entry(1, vertex, true),
            storage_entry(2, vertex, true),
            storage_entry(3, vertex, true),
            storage_entry(4, vertex, true),
            uniform_entry(5, vertex, true),
        ],
    })
}

fn texture_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let map = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2Array,
            multisampled: false,
        },
        count: None,
    };
    let sampler = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("plant textures"),
        entries: &[map(0), map(1), sampler(2), map(3), map(4), sampler(5)],
    })
}

fn sampler(device: &wgpu::Device, address: wgpu::AddressMode, anisotropy: u16) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("plants"),
        address_mode_u: address,
        address_mode_v: address,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: anisotropy,
        ..Default::default()
    })
}

fn upload(gpu: &Gpu, array: &TextureArray, format: wgpu::TextureFormat) -> (wgpu::TextureView, u64) {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("plant textures"),
        size: wgpu::Extent3d { width: array.size, height: array.size, depth_or_array_layers: array.layers.len() as u32 },
        mip_level_count: array.layers[0].len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let mut bytes = 0;
    for (layer, mips) in array.layers.iter().enumerate() {
        for (mip, data) in mips.iter().enumerate() {
            let side = array.size >> mip;
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: mip as u32,
                    origin: wgpu::Origin3d { x: 0, y: 0, z: layer as u32 },
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: None },
                wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            );
            bytes += data.len() as u64;
        }
        if gpu.playing {
            // All layers in one go held the next frame for a third of a second.
            gpu.queue.submit([]);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    let view = texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    (view, bytes)
}

fn cull_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let c = wgpu::ShaderStages::COMPUTE;
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("forest cull"),
        entries: &[
            uniform_entry(0, c, false),
            storage_entry(1, c, true),
            storage_entry(2, c, true),
            storage_entry(3, c, true),
            storage_entry(4, c, true),
            storage_entry(5, c, false),
            storage_entry(6, c, false),
            storage_entry(7, c, false),
            uniform_entry(8, c, false),
        ],
    })
}

impl Cull {
    fn new(gpu: &Gpu, layout: &wgpu::BindGroupLayout) -> Self {
        let device = &gpu.device;
        let module = gpu.shader_parts("forest cull", &[COMMON, include_str!("shaders/forest_cull.wgsl")]);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("forest cull"),
            bind_group_layouts: &[None, Some(layout)],
            ..Default::default()
        });
        let step = |entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Self { count: step("count"), offsets: step("offsets"), list: step("list") }
    }
}

impl Pipelines {
    fn new(device: &wgpu::Device, module: &wgpu::ShaderModule, layouts: &[Option<&wgpu::BindGroupLayout>], casts: bool) -> Self {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("forest"),
            bind_group_layouts: layouts,
            ..Default::default()
        });
        let color = [Some(HDR_FORMAT.into())];
        let make = |label, vs, fs: Option<&str>, buffers: &[Option<wgpu::VertexBufferLayout<'_>>], cull_mode| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module, entry_point: Some(vs), compilation_options: Default::default(), buffers },
                primitive: wgpu::PrimitiveState { cull_mode, ..Default::default() },
                depth_stencil: Some(if casts {
                    shadow::caster_depth()
                } else {
                    wgpu::DepthStencilState {
                        format: DEPTH_FORMAT,
                        depth_write_enabled: Some(true),
                        depth_compare: Some(wgpu::CompareFunction::Greater),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }
                }),
                multisample: Default::default(),
                fragment: fs.map(|entry| wgpu::FragmentState {
                    module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: if casts { &[] } else { &color },
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // The driver takes a good while over each, so side by side.
        let far = || make("far trees", "vs_far", Some(if casts { "fs_far_depth" } else { "fs_far" }), &[], None);
        let leaf = || make("leaves", "vs", Some(if casts { "fs_leaf_depth" } else { "fs_leaf" }), &[Some(VERTEX)], None);
        std::thread::scope(|threads| {
            let (far, leaf) = (threads.spawn(far), threads.spawn(leaf));
            Self {
                // Both sides of a trunk cast the same shadow, so solid parts need no fragment shader there.
                solid: make("trunks", "vs", (!casts).then_some("fs_solid"), &[Some(VERTEX)], Some(wgpu::Face::Back)),
                leaf: leaf.join().expect("the leaves could not be set up"),
                far: far.join().expect("the far trees could not be set up"),
            }
        })
    }
}

impl Viewpoint {
    #[allow(clippy::too_many_arguments)]
    fn new(
        device: &wgpu::Device,
        cull: &wgpu::BindGroupLayout,
        draw_layout: &wgpu::BindGroupLayout,
        stream: &Stream,
        shapes: &wgpu::Buffer,
        bin_buffer: &wgpu::Buffer,
        bins: u32,
        most: u32,
    ) -> Self {
        use wgpu::BufferUsages as U;
        let buffer = |label, size: u64, usage| {
            device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: false })
        };
        let uniform = buffer("forest view", size_of::<ViewUniform>() as u64, U::UNIFORM | U::COPY_DST);
        let chunks = buffer("forest pages", Stream::MAX_PAGES as u64 * 8, U::STORAGE | U::COPY_DST);
        let counts = buffer("forest counts", bins as u64 * 4, U::STORAGE | U::COPY_DST);
        let visible = buffer("forest visible", (bins as u64 * 2 + most as u64) * 4, U::STORAGE | U::COPY_SRC);
        let draws = buffer("forest draws", bins as u64 * 2 * size_of::<DrawArgs>() as u64, U::STORAGE | U::INDIRECT | U::COPY_DST);
        let limits = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("forest bins"),
            contents: bytemuck::bytes_of(&[bins * 2, bins, bins * 2, most]),
            usage: U::UNIFORM,
        });
        let group = |label, layout, buffers: &[&wgpu::Buffer]| {
            let entries: Vec<_> = (buffers.iter().enumerate())
                .map(|(i, b)| wgpu::BindGroupEntry { binding: i as u32, resource: b.as_entire_binding() })
                .collect();
            device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some(label), layout, entries: &entries })
        };
        let cull = group(
            "forest cull",
            cull,
            &[&uniform, &stream.cell_buffer, &stream.plants, shapes, &chunks, &counts, &visible, &draws, &limits],
        );
        let shared = [&uniform, &stream.cell_buffer, &stream.plants, shapes, &visible];
        let mut entries: Vec<_> = (shared.iter().enumerate())
            .map(|(i, b)| wgpu::BindGroupEntry { binding: i as u32, resource: b.as_entire_binding() })
            .collect();
        entries.push(wgpu::BindGroupEntry {
            binding: 5,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: bin_buffer, offset: 0, size: wgpu::BufferSize::new(16) }),
        });
        let draw = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("plants"), layout: draw_layout, entries: &entries });
        Self { uniform, chunks, counts, visible, draws, cull, draw, pages: Vec::new() }
    }

    fn prepare(
        &mut self,
        gpu: &Gpu,
        stream: &Stream,
        eye: DVec3,
        mut uniform: ViewUniform,
        args: &[DrawArgs],
        encoder: &mut wgpu::CommandEncoder,
    ) {
        stream.visible_pages(eye, &uniform.planes, &mut self.pages);
        uniform.chunks = self.pages.len() as u32;
        gpu.queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
        gpu.queue.write_buffer(&self.chunks, 0, bytemuck::cast_slice(&self.pages));
        gpu.queue.write_buffer(&self.draws, 0, bytemuck::cast_slice(args));
        encoder.clear_buffer(&self.counts, 0, None);
    }

    fn pick(&self, cull: &Cull, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("forest cull"), timestamp_writes: None });
        pass.set_bind_group(1, &self.cull, &[]);
        pass.set_pipeline(&cull.count);
        pass.dispatch_workgroups(self.pages.len() as u32, 1, 1);
        pass.set_pipeline(&cull.offsets);
        pass.dispatch_workgroups(1, 1, 1);
        pass.set_pipeline(&cull.list);
        pass.dispatch_workgroups(self.pages.len() as u32, 1, 1);
    }
}
