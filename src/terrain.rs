//! Ground of every body, each a cube-sphere quadtree that is refined by distance.
//!
//! Every level of detail has a range. A tile is drawn at a level only inside that level's range,
//! and each vertex slides onto the parent tile's surface before it reaches the range's edge, so
//! levels meet without cracks and change without a visible swap. When a tile is not built yet, its
//! level's range stops short of it, then grows on smoothly once the tile arrives. A tile that turns up
//! missing well inside the range is covered by its parent until then.

mod build;
mod ground;
pub mod rocks;
mod tree;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Vec3, Vec4, Vec4Swizzles};
use rayon::prelude::*;

use crate::body::Ground;
use crate::gpu::{DEPTH_FORMAT, Gpu, HDR_FORMAT, Later, both};
use crate::planet::Planet;
use crate::renderer::Globals;
use crate::shadow::{self, Cascade, Shadow};
use crate::view::View;
use build::{Builders, COVER, PATCHES_PER_QUARTER, QUADS, RELIEF, SIDE, TileData, VERTS, Vertex, Want, WaterVertex, grid_index};
pub use ground::save_previews;
use tree::{Focus, GROWTH, MAX_LEVEL, MORPH_START, TileId, below_horizon, finest_level, morph, tile_size};

/// Tiles held at once. With their textures this is about 250 MB.
const SLOTS: usize = COLUMNS * 46;
const COLUMNS: usize = 33;
/// Tiles that may also carry a water surface. Low over the open sea nearly all of them do.
const WATER_SLOTS: usize = 1100;
/// Largest mesh quad on screen, in pixels, when a level hands over to the next.
const QUAD_PIXELS: f64 = 8.0;
/// How far past its range a level is loaded ahead of time.
const AHEAD: f64 = 1.1;
/// Tiles are ordered for where the camera will be this many seconds from now.
const FORESIGHT: f64 = 1.2;
/// A body the sky paints is drawn from this many of its radii away. Matches moon_ground.wgsl.
const SHOWN: f64 = 9.0;
/// Most tiles handed to the graphics card in one frame, about 150 KB each.
const UPLOADS_PER_FRAME: usize = 6;

/// Per drawn tile. Matches `Tile` in shaders/terrain.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    offset: Vec3,
    size: f32,
    /// Face coordinates of the corner in metres, wrapped.
    corner: [f32; 2],
    range: f32,
    /// Texels of the cover textures, metres.
    cover_step: f32,
    /// Atlas slot | carved << 16, parent's slot | quadrant << 16 | face << 20 | level << 24, tile x and y.
    ids: [u32; 4],
    /// The landmark relative to the eye, and how much closer it counts.
    focus: [f32; 4],
    /// Water level at the tile's corners, metres above height 0.
    levels: [f32; 4],
}

struct Tile {
    slot: usize,
    water_slot: Option<usize>,
    data: Arc<TileData>,
    wanted: u64,
    /// Distance from the eye to the nearest part of each quarter, this frame.
    near: [f64; 4],
}

struct Drawn {
    id: TileId,
    /// Which quarters this tile fills. The rest belong to its children.
    quarters: u8,
    instance: u32,
    /// Eye-relative bounds of each quarter.
    bounds: [Vec4; 4],
    /// The same for the water above it.
    water: [Vec4; 4],
}

/// What the ground costs, for metrics.json.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct TerrainStats {
    pub tiles_loaded: usize,
    pub tiles_missing: usize,
    /// Of those, the ones this view lacks right now. The rest are being loaded ahead of time.
    pub tiles_late: usize,
    /// Quarters of drawn tiles that this view calls for in finer detail than they are drawn, whatever the reason.
    pub quarters_coarse: usize,
    /// Loaded or not, everything this view would like to have.
    pub tiles_wanted: usize,
    pub tiles_drawn: usize,
    pub draws: u32,
    pub triangles: u32,
    pub finest_level: u8,
    pub tiles_built: u64,
    pub build_ms_mean: f32,
    pub build_ms_worst: f32,
    pub upload_bytes: usize,
    pub upload_bytes_worst: usize,
    pub upload_ms_worst: f32,
    pub update_ms: f32,
    /// Quarters that changed level since the last frame, and the furthest any vertex jumped doing it.
    pub switches: u32,
    pub switch_pixels: f32,
    /// Level of the tile that jumped furthest.
    pub switch_level: u8,
    pub switch_pixels_worst: f32,
}

impl TerrainStats {
    /// Share of the drawn ground that this view calls for in finer detail, 0 to 1.
    pub fn coarse_share(&self) -> f64 {
        self.quarters_coarse as f64 / (self.tiles_drawn * 4).max(1) as f64
    }
}

/// One body's ground, and how finely each level of it is drawn this frame.
struct Globe {
    body: Arc<dyn Ground>,
    center: DVec3,
    radius: f64,
    finest: u8,
    /// From further away the sky draws it.
    shown: bool,
    /// Range of each level, metres. Zero when the level is not used.
    ranges: [f64; MAX_LEVEL as usize + 1],
    focus: Focus,
}

impl Globe {
    fn new(body: Arc<dyn Ground>) -> Self {
        let radius = body.radius();
        Self {
            center: body.center(),
            radius,
            finest: finest_level(radius),
            shown: true,
            ranges: [0.0; MAX_LEVEL as usize + 1],
            focus: Focus::default(),
            body,
        }
    }

    fn focus(&self, eye: DVec3) -> Focus {
        Focus::new(self.center + self.body.landmark() * self.radius, eye, self.body.altitude(eye))
    }

    /// How many times further than usual each level reaches, seen from `eye`.
    fn further(&self, eye: DVec3) -> f64 {
        let t = ((self.body.altitude(eye) / self.radius - 0.08) / 0.4).clamp(0.0, 1.0);
        1.0 + (self.body.detail_from_afar() - 1.0) * t * t * (3.0 - 2.0 * t)
    }

    /// True when ground around `at` is behind the curve of this body.
    fn hides(&self, eye: DVec3, at: DVec3, radius: f64, top: f64) -> bool {
        below_horizon(eye - self.center, at - self.center, radius, top, self.radius - self.body.lowest())
    }
}

pub struct Terrain {
    pipeline: wgpu::RenderPipeline,
    /// One for each body after the planet, in the order of `Bodies::list`.
    others: Later<[wgpu::RenderPipeline; 2]>,
    pub rocks: rocks::Rocks,
    shadow_pipeline: wgpu::RenderPipeline,
    ground: wgpu::BindGroup,
    /// Close-up materials, which also supply what floats on water.
    pub(crate) materials: wgpu::TextureView,
    relief: wgpu::Texture,
    cover: wgpu::Texture,
    extra: wgpu::Texture,
    vertices: wgpu::Buffer,
    water_vertices: wgpu::Buffer,
    instances: wgpu::Buffer,
    indices: wgpu::Buffer,
    quarter_indices: u32,

    builders: Builders,
    tiles: HashMap<TileId, Tile>,
    free: Vec<usize>,
    free_water: Vec<usize>,
    globes: Vec<Globe>,
    drawn: Vec<Drawn>,
    eye: DVec3,
    /// Metres per second.
    velocity: DVec3,
    /// Just started or cut to another place, so there is no earlier picture to blend from.
    arriving: bool,
    tick: u64,
    last_update: Option<(Instant, f64)>,
    pub stats: TerrainStats,
}

pub const TILE_ATTRIBUTES: [wgpu::VertexAttribute; 5] =
    wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x4, 6 => Uint32x4, 7 => Float32x4, 8 => Float32x4];
pub(crate) const TILE_STRIDE: u64 = size_of::<Instance>() as u64;

impl Terrain {
    pub fn new(gpu: &Gpu, globals: &Globals, shadow: &Shadow, planet: Arc<Planet>) -> Self {
        let device = &gpu.device;
        let rows = SLOTS / COLUMNS;
        let atlas = |label, cell: usize, format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: (cell * COLUMNS) as u32,
                    height: (cell * rows) as u32,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let relief = atlas("tile slopes", RELIEF, wgpu::TextureFormat::Rg16Float);
        let cover = atlas("tile cover", COVER, wgpu::TextureFormat::Rgba8Unorm);
        let extra = atlas("tile extra", COVER, wgpu::TextureFormat::Rgba8Unorm);
        let clamp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("tile"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let repeat = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ground"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let texture = |binding, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension,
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
        use wgpu::TextureViewDimension::{D2, D2Array};
        let ground_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ground"),
            entries: &[
                texture(0, D2),
                texture(1, D2),
                texture(2, D2),
                sampler(3),
                texture(4, D2Array),
                texture(5, D2Array),
                sampler(6),
            ],
        });
        let greater = wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Greater),
            stencil: Default::default(),
            bias: Default::default(),
        };
        let groups = [&globals.layout, &shadow.layout, &ground_layout].map(Clone::clone);
        let caster_groups = [Some(&globals.layout), Some(&shadow.caster_layout)];
        let lit = move |gpu: &Gpu, groups: &[wgpu::BindGroupLayout; 3], label, own: &[&str]| {
            let module = gpu.shader_parts(label, &[&[shadow::WGSL, TILE_SHADER, include_str!("shaders/ground.wgsl")], own].concat());
            pipeline(gpu, label, &module, &groups.each_ref().map(Some), Some("fs"), greater.clone())
        };
        let casting = || {
            let module = gpu.shader_parts("terrain shadow", &[shadow::CASTER_WGSL, TILE_SHADER, include_str!("shaders/terrain_shadow.wgsl")]);
            pipeline(gpu, "terrain shadow", &module, &caster_groups, None, shadow::caster_depth())
        };
        let earth = || lit(gpu, &groups, "terrain", &[include_str!("shaders/from_afar.wgsl"), SURF_SHADER, include_str!("shaders/terrain.wgsl")]);
        let ((earth, shadow_pipeline), textures) = both(|| both(earth, casting), || ground::create(gpu));
        let rocks = rocks::Rocks::new(gpu, &groups, &caster_groups);
        let others = gpu.later("moon and ember shaders", move |gpu| {
            let dust = || lit(gpu, &groups, "moon ground", &[include_str!("shaders/moon_light.wgsl"), include_str!("shaders/moon_ground.wgsl")]);
            let fire = || lit(gpu, &groups, "ember ground", &[include_str!("shaders/ember_light.wgsl"), include_str!("shaders/ember_ground.wgsl")]);
            both(dust, fire).into()
        });
        let views = [&relief, &cover, &extra].map(|t| t.create_view(&Default::default()));
        let ground = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ground"),
            layout: &ground_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&views[0]) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&views[1]) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&views[2]) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&clamp) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&textures.color) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&textures.shape) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&repeat) },
            ],
        });
        let buffer = |label, size: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        // One list for each slot, then one for water, which is never folded.
        let index = quarter_indices(&[]);
        let indices = buffer("tile indices", (SLOTS + 1) * index.len() * 2, wgpu::BufferUsages::INDEX);
        gpu.queue.write_buffer(&indices, (SLOTS * index.len() * 2) as u64, bytemuck::cast_slice(&index));

        let mut terrain = Self {
            pipeline: earth,
            others,
            rocks,
            shadow_pipeline,
            ground,
            materials: textures.color,
            relief,
            cover,
            extra,
            vertices: buffer("tile vertices", SLOTS * VERTS * size_of::<Vertex>(), wgpu::BufferUsages::VERTEX),
            water_vertices: buffer(
                "water vertices",
                WATER_SLOTS * SIDE * SIDE * size_of::<WaterVertex>(),
                wgpu::BufferUsages::VERTEX,
            ),
            instances: buffer("tiles", SLOTS * size_of::<Instance>(), wgpu::BufferUsages::VERTEX),
            indices,
            quarter_indices: index.len() as u32 / 4,
            builders: Builders::new(),
            tiles: HashMap::new(),
            free: (0..SLOTS).rev().collect(),
            free_water: (0..WATER_SLOTS).rev().collect(),
            globes: Vec::new(),
            drawn: Vec::new(),
            eye: DVec3::ZERO,
            velocity: DVec3::ZERO,
            arriving: true,
            tick: 0,
            last_update: None,
            stats: TerrainStats::default(),
        };
        terrain.add(gpu, planet);
        terrain
    }

    /// Draw this body too. The planet is the first, and later ones count on in the order of `Bodies::list`.
    pub fn add(&mut self, gpu: &Gpu, body: Arc<dyn Ground>) {
        let n = self.globes.len() as u8;
        let roots: Vec<_> = (0..6u8).into_par_iter().map(|f| build::build(&*body, TileId::root(n, f), None)).collect();
        for root in roots {
            self.insert(gpu, root);
        }
        self.globes.push(Globe::new(body));
    }

    /// Metres between a position and the ground or sea of the nearest body, and which way is up there.
    pub fn clearance(&self, position: DVec3) -> (f64, DVec3) {
        let above = |g: &Globe| {
            let ground = g.body.height(g.body.up(position), 0.0);
            let ground = if g.body.has_air() { ground.max(0.0) } else { ground };
            (g.body.altitude(position) - ground, g.body.up(position))
        };
        self.globes.iter().map(above).min_by(|a, b| a.0.total_cmp(&b.0)).expect("there is always a planet")
    }

    /// Follow the camera: ask for missing tiles, take in finished ones and choose what to draw.
    /// Returns true when everything this view wants is loaded and fully blended in.
    pub fn update(&mut self, gpu: &Gpu, view: &View, size: (u32, u32)) -> bool {
        let start = Instant::now();
        self.tick += 1;
        let moved = view.eye - self.eye;
        self.eye = view.eye;
        for g in &mut self.globes {
            g.focus = g.focus(view.eye);
            g.shown = !g.body.painted() || view.eye.distance(g.center) < SHOWN * g.radius;
        }
        // Blend on the trip clock, or on real time while the clock is held.
        let step = self.last_update.map_or(0.0, |(at, clock)| {
            let trip = view.time - clock;
            if trip > 0.0 { trip } else { at.elapsed().as_secs_f64() }
        });
        self.last_update = Some((start, view.time));
        // A cut to another place is not movement.
        let height = self.globes.iter().map(|g| g.body.altitude(view.eye)).fold(f64::MAX, f64::min).max(100.0);
        let cut = moved.length() > height;
        self.arriving |= cut;
        self.velocity = if step > 1e-4 && !cut { moved / step } else { DVec3::ZERO };
        let step = step.min(0.1);

        self.stats.upload_bytes = 0;
        for _ in 0..UPLOADS_PER_FRAME {
            let Some(tile) = self.builders.finished() else { break };
            self.insert(gpu, tile);
        }
        self.stats.upload_bytes_worst = self.stats.upload_bytes_worst.max(self.stats.upload_bytes);
        if self.stats.upload_bytes > 0 {
            self.stats.upload_ms_worst = self.stats.upload_ms_worst.max(start.elapsed().as_secs_f32() * 1e3);
        }

        let pixels = size.1 as f64 * 0.5 / (view.fov_y as f64 * 0.5).tan();
        // Below 4 tile lengths neighbouring levels would not have room to blend. Above 4.6 the tiles
        // of a view from the ground would not all fit.
        let reach = (pixels / (QUADS as f64 * QUAD_PIXELS)).clamp(4.0, 4.6);
        let settled = self.choose_ranges(reach, step);
        self.arriving &= self.stats.tiles_late > 0;
        let before = std::mem::take(&mut self.drawn);
        self.choose_tiles();
        self.measure_coarse(reach);
        self.measure_switches(&before, pixels as f32);

        let instances: Vec<Instance> = self.drawn.iter().map(|d| self.instance(d.id)).collect();
        gpu.queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&instances));
        let above = |n: &usize| self.globes[*n].body.altitude(self.eye);
        let nearest = (0..self.globes.len()).min_by(|a, b| above(a).total_cmp(&above(b))).expect("there is always a planet");
        let strewn = self.rocks.update(gpu, nearest, &*self.globes[nearest].body, self.eye);
        self.stats.tiles_loaded = self.tiles.len();
        self.stats.tiles_drawn = self.drawn.len();
        self.stats.finest_level = self.drawn.iter().map(|d| d.id.level).max().unwrap_or(0);
        self.stats.update_ms = start.elapsed().as_secs_f32() * 1e3;
        settled && strewn
    }

    /// Set every level's range, stopping short of tiles that are not loaded, and request those.
    fn choose_ranges(&mut self, reach: f64, step: f64) -> bool {
        let mut wants = Vec::new();
        let mut settled = true;
        let mut in_use = 0;
        // Loading ahead is the first thing to go when space runs short.
        let ahead = if self.stats.tiles_wanted > SLOTS * 9 / 10 { 1.0 } else { AHEAD };
        let soon = self.eye + self.velocity * FORESIGHT;
        let mut late = 0;
        let mut globes = std::mem::take(&mut self.globes);
        for (n, g) in globes.iter_mut().enumerate() {
            g.ranges = if g.shown { g.ranges } else { [0.0; MAX_LEVEL as usize + 1] };
            g.ranges[0] = f64::MAX;
            if !g.shown {
                continue;
            }
            let mut inside: Vec<TileId> = (0..6).map(|face| TileId::root(n as u8, face)).collect();
            let focus_soon = g.focus(soon);
            let reach = reach * g.further(self.eye);
            for level in 1..=g.finest {
                let full = reach * tile_size(g.radius, level);
                // Borders need the finer side fully turned into its parent and the coarser side not yet
                // begun. So a tile may only appear if all of it is closer than where its parent's level begins.
                let begins = g.ranges[level as usize - 1] * MORPH_START * 0.99;
                let old = g.ranges[level as usize];
                let mut limit = full.min(begins);
                let mut next = Vec::new();
                let mut nearest_child = f64::MAX;
                for id in &inside {
                    let tile = self.tiles.get_mut(id).expect("parents stay loaded");
                    tile.wanted = self.tick;
                    let data = tile.data.clone();
                    let mut nearest = [f64::MAX; 4];
                    for q in 0..4 {
                        let bounds = data.quarters[q];
                        let relative = (bounds.center - self.eye).as_vec3();
                        let mut distance = g.focus.judge_sphere(relative, bounds.radius as f32).0 as f64;
                        if distance < full * ahead {
                            let offset = (data.origin - self.eye).as_vec3();
                            let patches = &data.patches[q * PATCHES_PER_QUARTER..][..PATCHES_PER_QUARTER];
                            let (near, far) = patches.iter().fold((f32::MAX, 0.0f32), |(near, far), p| {
                                let (a, b) = g.focus.judge_sphere(p.xyz() + offset, p.w);
                                (near.min(a), far.max(b))
                            });
                            distance = near as f64;
                            // Close in on that limit gradually. A sudden one would make the ground jump.
                            let room = (begins - far as f64).max(0.0) / (0.1 * begins);
                            limit = limit.min(distance + room * full);
                        }
                        nearest[q] = distance;
                        nearest_child = nearest_child.min(distance);
                        // Not needed yet, but it will be by the time it is built.
                        let coming = ahead > 1.0
                            && (focus_soon.judge_sphere((bounds.center - soon).as_vec3(), bounds.radius as f32).0 as f64) < full;
                        // Climbing brings ground over the horizon, so look from there too.
                        let hidden = g.hides(self.eye, bounds.center, bounds.radius, bounds.top);
                        let rising = hidden && ahead > 1.0 && !g.hides(soon, bounds.center, bounds.radius, bounds.top);
                        if (distance > full * ahead && !coming) || (hidden && !rising) {
                            continue;
                        }
                        let child = id.child(q);
                        if self.tiles.contains_key(&child) {
                            next.push(child);
                        } else {
                            // At the edge of what is drawn, wait for it. Well inside, its parent covers for it alone:
                            // drawing in a whole level, and all finer ones with it, would lose the ground everywhere.
                            if !hidden && (self.arriving || distance > old / GROWTH) {
                                limit = limit.min(distance);
                            }
                            let needed = distance < full && !hidden;
                            settled &= !needed;
                            late += needed as usize;
                            let urgency = full / (distance + 0.05 * full) + if needed { 1e3 } else { 0.0 };
                            wants.push(Want { body: g.body.clone(), id: child, urgency, parent: Some(data.clone()) });
                        }
                    }
                    self.tiles.get_mut(id).expect("still loaded").near = nearest;
                }
                // Growing up to the nearest tile shows nothing, so that part can happen at once.
                let hidden = nearest_child.min(full).max(0.3);
                let grown = if self.arriving { full } else { old.max(hidden) * (3.0 * step).exp().min(GROWTH) };
                let range = limit.min(grown).max(0.0);
                settled &= range >= limit;
                g.ranges[level as usize] = range;
                in_use += next.len();
                inside = next;
            }
            // The finest tiles have no children to visit them.
            for id in inside {
                self.tiles.get_mut(&id).expect("just listed").wanted = self.tick;
            }
        }
        self.globes = globes;
        self.stats.tiles_missing = wants.len();
        self.stats.tiles_late = late;
        self.stats.tiles_wanted = in_use + wants.len();
        self.builders.request(wants);
        settled
    }

    /// True when quarter `q` of a tile is handed to the finer tile covering it.
    fn split(&self, tile: &Tile, q: usize) -> bool {
        let level = tile.data.id.level + 1;
        let g = &self.globes[tile.data.id.body as usize];
        level <= g.finest && tile.near[q] < g.ranges[level as usize]
    }

    fn choose_tiles(&mut self) {
        let mut drawn = Vec::new();
        let shown = (0..self.globes.len()).filter(|n| self.globes[*n].shown);
        let mut stack: Vec<TileId> = shown.flat_map(|n| (0..6).map(move |face| TileId::root(n as u8, face))).collect();
        while let Some(id) = stack.pop() {
            let tile = &self.tiles[&id];
            let data = &tile.data;
            let mut quarters = 0;
            for (q, bounds) in data.quarters.iter().enumerate() {
                if self.globes[id.body as usize].hides(self.eye, bounds.center, bounds.radius, bounds.top) {
                    continue;
                }
                if self.split(tile, q) && self.tiles.contains_key(&id.child(q)) {
                    stack.push(id.child(q));
                } else {
                    quarters |= 1 << q;
                }
            }
            if quarters != 0 {
                let bounds = data.quarters.map(|b| (b.center - self.eye).as_vec3().extend(b.radius as f32));
                let offset = (data.origin - self.eye).as_vec3().extend(0.0);
                let water = data.water_bounds.map(|b| b + offset);
                drawn.push(Drawn { id, quarters, instance: 0, bounds, water });
            }
        }
        // Nearest first, so hidden ground is rejected before it is shaded.
        let near = |d: &Drawn| d.bounds.iter().map(|b| b.xyz().length() - b.w).fold(f32::MAX, f32::min);
        drawn.sort_by(|a, b| near(a).total_cmp(&near(b)));
        for (i, d) in drawn.iter_mut().enumerate() {
            d.instance = i as u32;
        }
        self.drawn = drawn;
    }

    /// Compare what is drawn with what full ranges would draw. Counted from where the finer tile
    /// would have begun to show, so ground that is just being handed over is not a fault.
    fn measure_coarse(&mut self, reach: f64) {
        let coarse = |d: &Drawn| {
            let tile = &self.tiles[&d.id];
            let (finer, g) = (d.id.level + 1, &self.globes[d.id.body as usize]);
            (0..4).filter(|q| d.quarters >> q & 1 == 1 && finer <= g.finest && tile.near[*q] < reach * g.further(self.eye) * tile_size(g.radius, finer) * 0.7).count()
        };
        self.stats.quarters_coarse = self.drawn.iter().map(coarse).sum();
    }

    fn instance(&self, id: TileId) -> Instance {
        let tile = &self.tiles[&id];
        let g = &self.globes[id.body as usize];
        let parent = id.parent().map_or(tile.slot, |p| self.tiles[&p].slot);
        Instance {
            offset: (tile.data.origin - self.eye).as_vec3(),
            size: id.size(g.radius) as f32,
            corner: id.wrapped_corner(g.radius),
            range: g.ranges[id.level as usize].min(1e12) as f32,
            cover_step: (id.size(g.radius) / (COVER - 1) as f64) as f32,
            ids: [
                tile.slot as u32 | tile.data.carved << 16,
                parent as u32 | (id.quadrant() as u32) << 16 | (id.face as u32) << 20 | (id.level as u32) << 24,
                id.x,
                id.y,
            ],
            focus: g.focus.at.extend(g.focus.closer).to_array(),
            levels: tile.data.levels,
        }
    }

    fn insert(&mut self, gpu: &Gpu, mut tile: TileData) {
        self.stats.tiles_built += 1;
        self.stats.build_ms_mean += (tile.build_ms - self.stats.build_ms_mean) / self.stats.tiles_built as f32;
        self.stats.build_ms_worst = self.stats.build_ms_worst.max(tile.build_ms);
        if self.tiles.contains_key(&tile.id) {
            return;
        }
        if self.free.is_empty() && !self.evict(|_| true) {
            return;
        }
        let mut water_slot = None;
        if let Some(water) = &tile.water {
            if self.free_water.is_empty() {
                self.evict(|t| t.water_slot.is_some());
            }
            water_slot = self.free_water.pop();
            if let Some(slot) = water_slot {
                let data = bytemuck::cast_slice(water);
                gpu.queue.write_buffer(&self.water_vertices, (slot * data.len()) as u64, data);
                self.stats.upload_bytes += data.len();
            }
        }
        let slot = self.free.pop().expect("a slot was just freed");
        let data = bytemuck::cast_slice(&tile.verts);
        gpu.queue.write_buffer(&self.vertices, (slot * data.len()) as u64, data);
        self.stats.upload_bytes += data.len();
        let index = quarter_indices(&tile.folds);
        let data = bytemuck::cast_slice(&index);
        gpu.queue.write_buffer(&self.indices, (slot * data.len()) as u64, data);
        self.stats.upload_bytes += data.len();
        let (column, row) = (slot % COLUMNS, slot / COLUMNS);
        for (texture, cell, data) in [
            (&self.relief, RELIEF, bytemuck::cast_slice::<_, u8>(&tile.relief)),
            (&self.cover, COVER, bytemuck::cast_slice(&tile.cover)),
            (&self.extra, COVER, bytemuck::cast_slice(&tile.extra)),
        ] {
            let side = cell as u32;
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: (column * cell) as u32, y: (row * cell) as u32, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: None },
                wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            );
            self.stats.upload_bytes += data.len();
        }
        // The graphics card has these now. Only the shapes are still needed here.
        (tile.relief, tile.cover, tile.extra) = (Vec::new(), Vec::new(), Vec::new());
        self.tiles.insert(tile.id, Tile { slot, water_slot, data: Arc::new(tile), wanted: self.tick, near: [f64::MAX; 4] });
    }

    /// Drop the tile nobody has wanted for longest. False when every tile is in use.
    fn evict(&mut self, allowed: impl Fn(&Tile) -> bool) -> bool {
        let oldest = self
            .tiles
            .iter()
            .filter(|(id, t)| id.level > 0 && t.wanted + 2 < self.tick && allowed(t))
            .min_by_key(|(id, t)| (t.wanted, std::cmp::Reverse(id.level)))
            .map(|(id, _)| *id);
        let Some(tile) = oldest.and_then(|id| self.tiles.remove(&id)) else { return false };
        self.free.push(tile.slot);
        self.free_water.extend(tile.water_slot);
        true
    }

    /// Height of the planet's drawn ground along `dir`, metres above sea level.
    pub fn drawn_height(&self, dir: DVec3) -> Option<f64> {
        self.drawn_height_on(0, dir)
    }

    /// The same on any body, by its place in `Bodies::list`. None while it is too far away to be drawn.
    pub fn drawn_height_on(&self, body: usize, dir: DVec3) -> Option<f64> {
        let g = self.globes.get(body).filter(|g| g.shown)?;
        self.drawn_point(body, dir).map(|p| g.body.altitude(p))
    }

    /// The drawn ground belonging to `dir`. Straight below it, except where rock leans out.
    fn drawn_point(&self, body: usize, dir: DVec3) -> Option<DVec3> {
        let (face, a, b) = tree::locate(dir);
        let mut id = TileId::root(body as u8, face);
        loop {
            let tile = self.tiles.get(&id)?;
            let data = &tile.data;
            let cells = (1u64 << id.level) as f64;
            let u = ((a * 0.5 + 0.5) * cells - id.x as f64).clamp(0.0, 1.0);
            let v = ((b * 0.5 + 0.5) * cells - id.y as f64).clamp(0.0, 1.0);
            let q = (u >= 0.5) as usize | ((v >= 0.5) as usize) << 1;
            if self.split(tile, q) && self.tiles.contains_key(&id.child(q)) {
                id = id.child(q);
                continue;
            }
            let (x, y) = (u * QUADS as f64, v * QUADS as f64);
            let (i, j) = ((x as usize).min(QUADS - 1), (y as usize).min(QUADS - 1));
            let (x, y) = (x - i as f64, y - j as f64);
            let [a, b, c, d] = [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)]
                .map(|(i, j)| self.drawn_vertex(data, grid_index(i, j)));
            let point = match (data.folds[j * QUADS + i], x > y, x + y < 1.0) {
                (false, true, _) => a + (b - a) * (x - y) + (d - a) * y,
                (false, false, _) => a + (c - a) * (y - x) + (d - a) * x,
                (true, _, true) => a + (b - a) * x + (c - a) * y,
                (true, _, false) => d + (c - d) * (1.0 - x) + (b - d) * (1.0 - y),
            };
            return Some(data.origin + point);
        }
    }

    /// A vertex as the shader draws it, relative to the tile's origin.
    fn drawn_vertex(&self, tile: &TileData, k: usize) -> DVec3 {
        let v = &tile.verts[k];
        let (pos, coarse) = (Vec3::from(v.pos).as_dvec3(), Vec3::from(v.coarse).as_dvec3());
        let g = &self.globes[tile.id.body as usize];
        let distance = g.focus.judge((tile.origin - self.eye + coarse).as_vec3()) as f64;
        pos.lerp(coarse, morph(distance, g.ranges[tile.id.level as usize]))
    }

    /// The widest step in the drawn ground across any border between tiles, in pixels. For tests.
    pub fn widest_gap(&self, view: &View, height: u32) -> f64 {
        let pixels = height as f64 * 0.5 / (view.fov_y as f64 * 0.5).tan();
        let mut widest = 0.0f64;
        for id in self.drawn.iter().map(|d| d.id) {
            let (n, g) = (id.body as usize, &self.globes[id.body as usize]);
            for k in 0..4 * 40 {
                let along = (k % 40) as f64 / 40.0 + 0.0117;
                let near = 1e-6;
                let at = |out: f64| match k / 40 {
                    0 => id.dir(along, -out),
                    1 => id.dir(along, 1.0 + out),
                    2 => id.dir(-out, along),
                    _ => id.dir(1.0 + out, along),
                };
                let (inside, outside) = (at(-near), at(near));
                let (Some(a), Some(b)) = (self.drawn_point(n, inside), self.drawn_point(n, outside)) else { continue };
                if !g.hides(self.eye, a, 0.0, a.distance(g.center)) {
                    // The two samples are a hair apart along the ground, which is not a gap.
                    let apart = (a.distance(b) - 4.0 * near * id.size(g.radius)).max(0.0);
                    widest = widest.max(apart / a.distance(self.eye) * pixels);
                }
            }
        }
        widest
    }

    /// Range of every level of the planet, metres. For tests.
    pub fn ranges(&self) -> &[f64] {
        &self.globes[0].ranges
    }

    fn measure_switches(&mut self, before: &[Drawn], pixels: f32) {
        let old: HashMap<TileId, u8> = before.iter().map(|d| (d.id, d.quarters)).collect();
        let (mut count, mut worst) = (0, 0.0f32);
        for d in &self.drawn {
            let fresh = d.quarters & !old.get(&d.id).copied().unwrap_or(0);
            if before.is_empty() || fresh == 0 {
                continue;
            }
            for q in (0..4).filter(|q| fresh >> q & 1 == 1) {
                // Either this tile replaced its parent here, or it replaced its own child.
                let child = d.id.child(q);
                let (id, part) = if old.contains_key(&child) { (child, None) } else { (d.id, Some(q)) };
                let Some(tile) = self.tiles.get(&id) else { continue };
                count += 1;
                let g = &self.globes[id.body as usize];
                let range = g.ranges[id.level as usize].max(1.0);
                for k in 0..SIDE * SIDE {
                    let (i, j) = (k % SIDE, k / SIDE);
                    if part.is_some_and(|q| (i > QUADS / 2) as usize != q & 1 || (j > QUADS / 2) as usize != q >> 1) {
                        continue;
                    }
                    let v = &tile.data.verts[k];
                    let (pos, coarse) = (Vec3::from(v.pos), Vec3::from(v.coarse));
                    let distance = (tile.data.origin + coarse.as_dvec3()).distance(self.eye);
                    let judged = g.focus.judge((tile.data.origin - self.eye).as_vec3() + coarse) as f64;
                    let left = 1.0 - morph(judged, range) as f32;
                    let jump = left * pos.distance(coarse) / distance.max(0.1) as f32 * pixels;
                    if jump > worst {
                        (worst, self.stats.switch_level) = (jump, id.level);
                    }
                }
            }
        }
        self.stats.switches = count;
        self.stats.switch_pixels = worst;
        self.stats.switch_pixels_worst = self.stats.switch_pixels_worst.max(worst);
    }

    pub fn draw(&mut self, globals: &Globals, shadow: &Shadow, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &shadow.bind_group, &[]);
        pass.set_bind_group(2, &self.ground, &[]);
        let (draws, triangles) = self.draw_tiles(pass, &globals.frame.view_proj, true);
        (self.stats.draws, self.stats.triangles) = (draws, triangles);
        self.rocks.draw(pass);
    }

    /// Use the rocks and pipelines of the other bodies without drawing any. See `Renderer::keep_at_hand`.
    pub fn touch(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_bind_group(2, &self.ground, &[]);
        self.rocks.touch(pass);
        self.bind_indices(pass, 0);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_vertex_buffer(1, self.instances.slice(..));
        for pipeline in self.others.get().into_iter().flatten() {
            pass.set_pipeline(pipeline);
            pass.draw_indexed(0..1, 0, 0..1);
        }
    }

    /// Groups 0 and 1 are already bound by `Shadow::begin`.
    pub fn draw_shadow(&self, pass: &mut wgpu::RenderPass<'_>, cascade: &Cascade) {
        pass.set_pipeline(&self.shadow_pipeline);
        self.draw_tiles(pass, &cascade.view_proj, false);
        self.rocks.draw_shadow(pass);
    }

    fn draw_tiles(&self, pass: &mut wgpu::RenderPass<'_>, matrix: &Mat4, shaded: bool) -> (u32, u32) {
        let mut count = (0, 0);
        let mut body = None;
        self.for_each_visible(matrix, |d| &d.bounds, |d, quarters| {
            if shaded && body != Some(d.id.body) {
                let pipeline = if d.id.body == 0 { Some(&self.pipeline) } else { self.others.get().map(|o| &o[d.id.body as usize - 1]) };
                let Some(pipeline) = pipeline else { return };
                body = Some(d.id.body);
                pass.set_pipeline(pipeline);
            }
            let slot = self.tiles[&d.id].slot;
            self.bind_tile(pass, d, &self.vertices, slot * VERTS * size_of::<Vertex>());
            self.bind_indices(pass, slot);
            self.draw_quarters(pass, quarters);
            count.0 += 1;
            count.1 += quarters.count_ones() * self.quarter_indices / 3;
        });
        count
    }

    /// Point the vertex buffers at one tile. The Mac runner's graphics driver keeps
    /// only 16 bits of a draw's base vertex, and there are more vertices than that.
    fn bind_tile(&self, pass: &mut wgpu::RenderPass<'_>, d: &Drawn, vertices: &wgpu::Buffer, offset: usize) {
        pass.set_vertex_buffer(0, vertices.slice(offset as u64..));
        pass.set_vertex_buffer(1, self.instances.slice((d.instance as usize * size_of::<Instance>()) as u64..));
    }

    fn bind_indices(&self, pass: &mut wgpu::RenderPass<'_>, slot: usize) {
        let size = self.quarter_indices as u64 * 8;
        pass.set_index_buffer(self.indices.slice(slot as u64 * size..(slot as u64 + 1) * size), wgpu::IndexFormat::Uint16);
    }

    fn draw_quarters(&self, pass: &mut wgpu::RenderPass<'_>, quarters: u8) {
        let n = self.quarter_indices;
        let mut q = 0;
        while q < 4 {
            let first = q;
            while q < 4 && quarters >> q & 1 == 1 {
                q += 1;
            }
            if q > first {
                pass.draw_indexed(first * n..q * n, 0, 0..1);
            } else {
                q += 1;
            }
        }
    }

    /// Tiles with quarters whose `bounds` are in view, and which quarters.
    fn for_each_visible(&self, matrix: &Mat4, bounds: impl Fn(&Drawn) -> &[Vec4; 4], mut f: impl FnMut(&Drawn, u8)) {
        let planes = side_planes(matrix);
        for d in &self.drawn {
            let bounds = bounds(d);
            let quarters = (0..4)
                .filter(|q| d.quarters >> q & 1 == 1)
                .filter(|q| planes.iter().all(|p| p.dot(bounds[*q].xyz().extend(1.0)) > -bounds[*q].w))
                .fold(0, |mask, q| mask | 1 << q);
            if quarters != 0 {
                f(d, quarters);
            }
        }
    }

    /// The water surfaces of the tiles in view. The caller sets the pipeline and its other bindings.
    pub(crate) fn draw_water(&self, pass: &mut wgpu::RenderPass<'_>, matrix: &Mat4) {
        self.bind_indices(pass, SLOTS);
        let grid = (QUADS * QUADS / 4 * 6) as u32;
        self.for_each_visible(matrix, |d| &d.water, |d, quarters| {
            let Some(slot) = self.tiles[&d.id].water_slot else { return };
            self.bind_tile(pass, d, &self.water_vertices, slot * SIDE * SIDE * size_of::<WaterVertex>());
            for q in (0..4).filter(|q| quarters >> q & 1 == 1) {
                let first = q * self.quarter_indices;
                pass.draw_indexed(first..first + grid, 0, 0..1);
            }
        });
    }

    /// Bind the water's own buffers and draw a single corner of nothing.
    pub(crate) fn touch_water(&self, pass: &mut wgpu::RenderPass<'_>) {
        self.bind_indices(pass, SLOTS);
        pass.set_vertex_buffer(0, self.water_vertices.slice(..));
        pass.set_vertex_buffer(1, self.instances.slice(..));
        pass.draw_indexed(0..1, 0, 0..1);
    }

    pub(crate) fn has_water(&self, matrix: &Mat4) -> bool {
        let mut any = false;
        self.for_each_visible(matrix, |d| &d.water, |d, _| any |= self.tiles[&d.id].water_slot.is_some());
        any
    }
}

pub(crate) const WATER_STRIDE: u64 = size_of::<WaterVertex>() as u64;
pub(crate) const TILE_SHADER: &str = include_str!("shaders/tile.wgsl");
pub(crate) const SURF_SHADER: &str = include_str!("shaders/surf.wgsl");

fn pipeline(
    gpu: &Gpu,
    label: &str,
    module: &wgpu::ShaderModule,
    groups: &[Option<&wgpu::BindGroupLayout>],
    fragment: Option<&str>,
    depth: wgpu::DepthStencilState,
) -> wgpu::RenderPipeline {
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
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[
                Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x3, 2 => Uint16x2],
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Instance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &TILE_ATTRIBUTES,
                }),
            ],
        },
        // Both sides are drawn so a hairline gap between tiles shows ground, not sky.
        primitive: Default::default(),
        depth_stencil: Some(depth),
        multisample: Default::default(),
        fragment: fragment.map(|entry| wgpu::FragmentState {
            module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            targets: const { &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })] },
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Triangles of each quarter in turn: its grid first, then the skirt on its outer edges.
/// Triangles of a tile, a quarter at a time: its squares, then its skirts.
fn quarter_indices(folds: &[bool]) -> Vec<u16> {
    let half = QUADS / 2;
    let mut out = Vec::new();
    for q in 0..4 {
        let (i0, j0) = ((q & 1) * half, (q >> 1) * half);
        for j in j0..j0 + half {
            for i in i0..i0 + half {
                let [a, b, c, d] = [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)].map(|(i, j)| grid_index(i, j) as u16);
                let folded = folds.get(j * QUADS + i) == Some(&true);
                out.extend(if folded { [a, b, c, b, d, c] } else { [a, b, d, a, d, c] });
            }
        }
        for (edge, start) in [(q >> 1, i0), (2 + (q & 1), j0)] {
            for k in start..start + half {
                let on_grid = |k| {
                    let (i, j) = build::edge_vertex(edge, k);
                    grid_index(i, j) as u16
                };
                let hung = |k| (SIDE * SIDE + edge * SIDE + k) as u16;
                out.extend([on_grid(k), on_grid(k + 1), hung(k + 1), on_grid(k), hung(k + 1), hung(k)]);
            }
        }
    }
    out
}

/// Left, right, bottom and top planes of a clip matrix, facing in, with unit normals.
pub(crate) fn side_planes(m: &Mat4) -> [Vec4; 4] {
    let (x, y, w) = (m.row(0), m.row(1), m.row(3));
    [w + x, w - x, w + y, w - y].map(|p| p / p.xyz().length())
}

#[cfg(test)]
mod tests;
