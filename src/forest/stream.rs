//! Keeps the cells around the eye loaded: grown on background threads, uploaded in pages of 64.

use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use crossbeam_channel::{Receiver, Sender, unbounded};
use glam::{DVec3, Vec3, Vec4};

use super::place::{CANOPY, CellId, Heights, Instance, LAYERS, MID, Patch, Placement, SHRUB, Trunk, smooth, square_size};
use crate::planet::Planet;
use crate::shadow::Glow;
use crate::view::View;

/// Plants per page, which is also what one culling workgroup looks at.
const PAGE: usize = 64;
/// The landing valley fills about three quarters. When it is full, the farthest cells stay empty.
const PAGES: usize = 13_312;
const CELLS: usize = 8192;
/// Seconds a freshly loaded cell takes to fade in.
const FADE_IN: f64 = 0.7;
/// Plants uploaded per frame while flying, 32 bytes each.
const UPLOAD: usize = 40_000;

/// Matches `Cell` in forest_common.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CellInfo {
    offset: Vec3,
    grown: f32,
}

struct Page {
    /// Bounds relative to the cell origin.
    center: Vec3,
    radius: f32,
    count: u32,
    id: u32,
}

struct Loaded {
    slot: usize,
    origin: DVec3,
    radius: f64,
    pages: Vec<Page>,
    glows: Vec<Glow>,
    /// Feet and scale of its canopy trees.
    trees: Vec<(Vec3, f32)>,
    /// Small trees, logs and boulders to bump into.
    solid: Vec<Trunk>,
    born: f64,
}

enum Entry {
    Growing,
    Here(Loaded),
}

/// What the last view wanted and did not have yet.
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct PlantsMissing {
    pub cells: usize,
    /// How far into its range the nearest missing cell is: 0 at the eye, 1 where plants fade out.
    pub nearest: f64,
}

#[derive(Default)]
struct Wanted {
    eye: Option<DVec3>,
    cells: Vec<(CellId, f64)>,
    heights: Heights,
}

pub struct Stream {
    placement: Arc<Placement>,
    planet: Arc<Planet>,
    jobs: Sender<CellId>,
    done: Receiver<Patch>,
    threads: usize,
    growing: usize,
    cells: HashMap<CellId, Entry>,
    wanted: [Wanted; LAYERS.len()],
    /// Cells still to ask for, nearest last.
    queue: Vec<(CellId, f64)>,
    free_slots: Vec<usize>,
    free_pages: Vec<u32>,
    infos: Vec<CellInfo>,
    time: f64,
    /// How far each shape reaches from its middle at scale 1, and the most any plant so far does.
    pub reaches: Vec<f32>,
    pub widest: f32,
    pub plants: wgpu::Buffer,
    pub cell_buffer: wgpu::Buffer,
}

impl Stream {
    pub fn new(device: &wgpu::Device, planet: Arc<Planet>, placement: Arc<Placement>) -> Self {
        let (jobs, inbox) = unbounded::<CellId>();
        let (outbox, done) = unbounded();
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        let threads = cores.saturating_sub(2).clamp(1, 6);
        for i in 0..threads {
            let (inbox, outbox) = (inbox.clone(), outbox.clone());
            let (planet, placement) = (planet.clone(), placement.clone());
            std::thread::Builder::new()
                .name(format!("forest {i}"))
                .spawn(move || {
                    for id in inbox {
                        if outbox.send(placement.grow(&planet, id)).is_err() {
                            return;
                        }
                    }
                })
                .expect("could not start a forest thread");
        }
        let storage = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Self {
            placement,
            planet,
            jobs,
            done,
            threads,
            growing: 0,
            cells: HashMap::new(),
            wanted: Default::default(),
            queue: Vec::new(),
            free_slots: (0..CELLS).rev().collect(),
            free_pages: (0..PAGES as u32).rev().collect(),
            infos: vec![Zeroable::zeroed(); CELLS],
            time: f64::MIN,
            reaches: Vec::new(),
            widest: 0.0,
            plants: storage("plants", PAGES * PAGE * size_of::<Instance>()),
            cell_buffer: storage("forest cells", CELLS * size_of::<CellInfo>()),
        }
    }

    /// Ask for what `view` needs and take in what is ready. True once nothing is missing.
    pub fn update(&mut self, queue: &wgpu::Queue, view: &View) -> bool {
        self.refresh_wanted(view.eye);
        while self.growing < self.threads * 3 {
            let Some((id, _)) = self.queue.pop() else { break };
            self.cells.insert(id, Entry::Growing);
            self.growing += 1;
            self.jobs.send(id).expect("forest threads are gone");
        }
        let mut room = UPLOAD;
        while room > 0 {
            let Ok(patch) = self.done.try_recv() else { break };
            self.growing -= 1;
            room = room.saturating_sub(patch.plants.len());
            self.take_in(queue, patch, view.time);
        }
        let ready = self.queue.is_empty() && self.growing == 0;
        if ready && self.time == view.time {
            // The clock is standing still for a still picture: skip the fades.
            for e in self.cells.values_mut() {
                if let Entry::Here(c) = e {
                    c.born = f64::MIN;
                }
            }
        }
        self.time = view.time;
        ready
    }

    /// Grow the one nearest cell of every layer right away.
    pub fn sample(&mut self, queue: &wgpu::Queue, eye: DVec3) {
        for (i, layer) in LAYERS.iter().enumerate() {
            let mut near = Vec::new();
            self.placement.cells_near(&self.planet, i, eye, square_size(layer.cell), &mut Heights::new(), &mut near);
            if let Some((id, _)) = near.into_iter().min_by(|a, b| a.1.total_cmp(&b.1)) {
                let patch = self.placement.grow(&self.planet, id);
                self.take_in(queue, patch, f64::MIN);
            }
        }
    }

    pub fn clear(&mut self) {
        let all: Vec<_> = self.cells.keys().copied().collect();
        all.into_iter().for_each(|id| self.drop_cell(id));
    }

    fn refresh_wanted(&mut self, eye: DVec3) {
        let mut changed = false;
        for (i, w) in self.wanted.iter_mut().enumerate() {
            let size = square_size(LAYERS[i].cell);
            if w.eye.is_some_and(|e| e.distance(eye) < size * 0.2) {
                continue;
            }
            w.eye = Some(eye);
            w.cells.clear();
            // A little early, so a cell is there before its first plant comes into range.
            self.placement.cells_near(&self.planet, i, eye, LAYERS[i].range + size * 0.3, &mut w.heights, &mut w.cells);
            changed = true;
        }
        if !changed {
            return;
        }
        let far: Vec<CellId> = (self.cells.iter())
            .filter_map(|(id, e)| match e {
                Entry::Here(c) => {
                    let l = &LAYERS[id.layer as usize];
                    let gone = l.range * 1.1 + square_size(l.cell) * 1.5 + l.tallest;
                    (c.origin.distance(eye) > gone).then_some(*id)
                }
                Entry::Growing => None,
            })
            .collect();
        for id in far {
            self.drop_cell(id);
        }
        self.queue.clear();
        for (i, w) in self.wanted.iter().enumerate() {
            let missing = w.cells.iter().filter(|(id, _)| !self.cells.contains_key(id));
            self.queue.extend(missing.map(|(id, d)| (*id, d / LAYERS[i].range)));
        }
        self.queue.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
    }

    fn drop_cell(&mut self, id: CellId) {
        if let Some(Entry::Here(c)) = self.cells.remove(&id) {
            self.free_slots.push(c.slot);
            self.free_pages.extend(c.pages.iter().map(|p| p.id));
        }
    }

    fn take_in(&mut self, queue: &wgpu::Queue, mut patch: Patch, time: f64) {
        let needed = patch.plants.len().div_ceil(PAGE);
        if self.free_slots.is_empty() || self.free_pages.len() < needed {
            // Full. Leave it empty: the farthest cells load last, so this shows as a shorter view.
            patch.plants.clear();
        }
        let Some(slot) = self.free_slots.pop() else {
            self.cells.remove(&patch.id);
            return;
        };
        for p in &mut patch.plants {
            p.cell = slot as u32;
            let scale = (p.yaw_scale >> 16) as f32 / 4096.0;
            let reach = self.reaches.get((p.shape_sky_random & 0xfff) as usize).copied().unwrap_or(f32::MAX);
            self.widest = self.widest.max(scale * reach);
        }
        let canopy = patch.id.layer as usize == CANOPY;
        let trees = patch.plants.iter().filter(|_| canopy).map(|p| (Vec3::from(p.pos), (p.yaw_scale >> 16) as f32 / 4096.0)).collect();
        let low = matches!(patch.id.layer as usize, MID | SHRUB);
        let solid = patch.plants.iter().filter(|_| low).flat_map(|p| self.placement.solid(p, patch.origin)).collect();
        let tallest = LAYERS[patch.id.layer as usize].tallest as f32;
        let mut pages = Vec::new();
        for plants in patch.plants.chunks(PAGE) {
            let id = self.free_pages.pop().expect("counted above");
            queue.write_buffer(&self.plants, id as u64 * (PAGE * size_of::<Instance>()) as u64, bytemuck::cast_slice(plants));
            let (lo, hi) = plants.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| {
                let p = Vec3::from(p.pos);
                (lo.min(p), hi.max(p))
            });
            pages.push(Page { center: (lo + hi) * 0.5, radius: (hi - lo).length() * 0.5 + tallest, count: plants.len() as u32, id });
        }
        self.cells.insert(patch.id, Entry::Here(Loaded { slot, origin: patch.origin, radius: patch.radius, pages, glows: patch.glows, trees, solid, born: time }));
    }

    /// Tell the GPU where every cell is relative to the eye this frame.
    pub fn place_cells(&mut self, queue: &wgpu::Queue, view: &View) {
        let mut top = 0;
        for e in self.cells.values() {
            let Entry::Here(c) = e else { continue };
            let grown = ((view.time - c.born) / FADE_IN).clamp(0.0, 1.0) as f32;
            self.infos[c.slot] = CellInfo { offset: (c.origin - view.eye).as_vec3(), grown };
            top = top.max(c.slot + 1);
        }
        queue.write_buffer(&self.cell_buffer, 0, bytemuck::cast_slice(&self.infos[..top]));
    }

    /// Pages that may be seen: page number and how many plants it holds.
    pub fn visible_pages(&self, eye: DVec3, planes: &[Vec4; 6], out: &mut Vec<[u32; 2]>) {
        out.clear();
        let outside = |p: Vec3, r: f32| planes.iter().any(|n| n.truncate().dot(p) + n.w < -r);
        for (id, e) in &self.cells {
            let Entry::Here(c) = e else { continue };
            let offset = (c.origin - eye).as_vec3();
            if c.pages.is_empty() || outside(offset, c.radius as f32) {
                continue;
            }
            let range = LAYERS[id.layer as usize].range as f32;
            for p in &c.pages {
                let at = offset + p.center;
                if at.length() - p.radius < range && !outside(at, p.radius) {
                    out.push([p.id, p.count]);
                }
            }
        }
        out.truncate(PAGES);
    }

    /// Small trees, logs and boulders that reach within `radius` metres of `pos`.
    pub fn solid(&self, pos: DVec3, radius: f64) -> impl Iterator<Item = Trunk> {
        let near = self.cells.values().filter_map(move |e| match e {
            Entry::Here(c) if !c.solid.is_empty() && c.origin.distance(pos) < c.radius + radius => Some(&c.solid),
            _ => None,
        });
        near.flatten().filter(move |t| t.base.distance(pos) < radius + t.radius as f64).copied()
    }

    /// How much canopy closes in around an eye beneath it: big trees close by count most, and none do from above.
    pub fn crowd(&self, eye: DVec3) -> f32 {
        let up = eye.normalize().as_vec3();
        let mut sum = 0.0;
        for e in self.cells.values() {
            let Entry::Here(c) = e else { continue };
            if c.trees.is_empty() || c.origin.distance(eye) > c.radius + 140.0 {
                continue;
            }
            let offset = (c.origin - eye).as_vec3();
            for (at, scale) in &c.trees {
                let to = offset + *at;
                let d = to.length();
                if d < 140.0 {
                    sum += scale * scale * smooth(140.0, 40.0, d) * smooth(45.0, 18.0, -to.dot(up));
                }
            }
        }
        sum
    }

    /// Lights of luminous plants within `range` metres.
    pub fn glows(&self, eye: DVec3, range: f64) -> Vec<Glow> {
        let near = self.cells.values().filter_map(|e| match e {
            Entry::Here(c) if !c.glows.is_empty() && c.origin.distance(eye) < c.radius + range => Some(&c.glows),
            _ => None,
        });
        near.flatten().filter(|g| g.pos.distance(eye) < range).copied().collect()
    }

    /// Plants loaded, and cells loaded.
    pub fn loaded(&self) -> (usize, usize) {
        let here = self.cells.values().filter_map(|e| match e {
            Entry::Here(c) => Some(c),
            Entry::Growing => None,
        });
        here.fold((0, 0), |(p, n), c| (p + c.pages.iter().map(|p| p.count as usize).sum::<usize>(), n + 1))
    }

    pub fn missing(&self) -> PlantsMissing {
        let mut out = PlantsMissing { cells: 0, nearest: 1.0 };
        for (i, w) in self.wanted.iter().enumerate() {
            for (id, d) in &w.cells {
                if !matches!(self.cells.get(id), Some(Entry::Here(_))) {
                    out.cells += 1;
                    out.nearest = out.nearest.min(d / LAYERS[i].range);
                }
            }
        }
        out
    }

    /// Share of the plant buffer in use. At 1 the farthest cells stay empty.
    pub fn pages_used(&self) -> f64 {
        1.0 - self.free_pages.len() as f64 / PAGES as f64
    }

    pub const MAX_PAGES: usize = PAGES;
}
