//! Turns the planet into tiles on background threads.

use super::tree::TileId;
use crate::planet::{PLANET_RADIUS, Planet};
use crossbeam_channel::{Receiver, Sender};
use glam::{DVec3, Vec3, Vec4};
use std::collections::HashSet;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

/// Quads along a tile edge.
pub const QUADS: usize = 32;
pub const SIDE: usize = QUADS + 1;
/// Grid vertices, then a skirt along each edge that hides hairline gaps.
pub const VERTS: usize = SIDE * SIDE + 4 * SIDE;
/// Slope texels along an edge. Edge texels lie exactly on the tile border.
pub const RELIEF: usize = 129;
pub const COVER: usize = 65;
/// Shortest ripple kept in the slopes, in texels. Any shorter and they alias into a weave.
const RIPPLE: f64 = 4.0;
/// Cover texels between a point and the neighbours that decide how hollow it is.
const REACH: usize = 3;
/// Widest mesh quad that still follows a river, metres. Matches the level in terrain.wgsl.
const RIVER_QUAD: f64 = 12.0;
/// Widest quad that can hold a puddle, metres. Matches the level in tile.wgsl.
const PUDDLE_QUAD: f64 = 2.5;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable, Default)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub height: f32,
    /// The same vertex on the parent tile's surface.
    pub coarse: [f32; 3],
    pub grid: [u16; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable, Default)]
pub struct WaterVertex {
    pub pos: [f32; 3],
    /// 0 dry, 1 where there is a river, lake or sea, 2 for puddles.
    pub wet: f32,
    pub coarse: [f32; 3],
    pub grid: [u16; 2],
}

#[derive(Clone, Copy, Debug)]
pub struct Sphere {
    pub center: DVec3,
    pub radius: f64,
    /// Highest point inside, metres from the planet's centre.
    pub top: f64,
}

pub struct TileData {
    pub id: TileId,
    pub origin: DVec3,
    pub verts: Vec<Vertex>,
    pub water: Option<Vec<WaterVertex>>,
    /// Slope along the face's u and v axes, as half floats.
    pub relief: Vec<[u16; 2]>,
    /// Rock, snow, sand, forest.
    pub cover: Vec<[u8; 4]>,
    /// Moisture, hollowness, water depth, distance to the river bank.
    pub extra: Vec<[u8; 4]>,
    /// Bounds of each quarter, both shapes included.
    pub quarters: [Sphere; 4],
    /// Tight bounds for judging distance: 16 patches in each quarter, centre relative to `origin` and radius.
    pub patches: Vec<Vec4>,
    pub build_ms: f32,
}

/// Patches along the edge of a quarter.
const PATCHES: usize = 4;
pub const PATCHES_PER_QUARTER: usize = PATCHES * PATCHES;

pub fn grid_index(i: usize, j: usize) -> usize {
    j * SIDE + i
}

/// Signed water depth squeezed into a byte: 0.5 is the waterline, 0 is dry land far from water.
fn pack_depth(depth: f64) -> u8 {
    let s = (depth.abs() / 2000.0).min(1.0).sqrt() * depth.signum();
    ((0.5 + 0.5 * s) * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Distance to a river's edge up to a kilometre, finest close to it. 0.5 is the edge itself.
fn pack_bank(bank: f32) -> u8 {
    unorm(0.5 + 0.5 * (bank.abs() / 1000.0).min(1.0).sqrt() * bank.signum())
}

fn unorm(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn half(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = (bits >> 16 & 0x8000) as u16;
    let exp = (bits >> 23 & 0xff) as i32 - 112;
    let mantissa = bits & 0x7f_ffff;
    match exp {
        ..=-11 => sign,
        -10..=0 => sign | ((mantissa | 0x80_0000) >> (14 - exp)) as u16,
        1..=30 => sign | ((exp as u32) << 10 | mantissa >> 13) as u16,
        _ => sign | 0x7bff,
    }
}

#[cfg(test)]
pub fn unhalf(v: u16) -> f32 {
    let sign = if v >> 15 == 1 { -1.0 } else { 1.0 };
    let (exp, mantissa) = ((v >> 10 & 31) as i32, (v & 1023) as f32);
    sign * if exp == 0 { mantissa * 2f32.powi(-24) } else { (1.0 + mantissa / 1024.0) * 2f32.powi(exp - 15) }
}

pub fn build(planet: &Planet, id: TileId, parent: Option<&TileData>) -> TileData {
    let start = Instant::now();
    let size = id.size();
    let quad = size / QUADS as f64;
    let texel = size / (RELIEF - 1) as f64;
    let at = |i: usize, j: usize| id.dir(i as f64 / QUADS as f64, j as f64 / QUADS as f64);

    // The mesh drops detail its vertices cannot carry. The finest level keeps everything.
    let mesh_wave = if id.level == super::tree::MAX_LEVEL { 0.0 } else { quad * 2.0 };
    let mut world = Vec::with_capacity(SIDE * SIDE);
    for j in 0..SIDE {
        for i in 0..SIDE {
            let dir = at(i, j);
            let height = planet.height(dir, mesh_wave);
            world.push((dir * (PLANET_RADIUS + height) + planet.overhang(dir, height), height as f32));
        }
    }
    let origin = world[grid_index(QUADS / 2, QUADS / 2)].0;

    let mut verts: Vec<Vertex> = Vec::with_capacity(VERTS);
    for j in 0..SIDE {
        for i in 0..SIDE {
            let (p, height) = world[grid_index(i, j)];
            let pos = p - origin;
            let coarse = parent.map_or(pos, |parent| {
                let p = on_parent(id, i, j, |k| DVec3::from(glam::Vec3::from(parent.verts[k].pos).as_dvec3()));
                p + (parent.origin - origin)
            });
            verts.push(Vertex {
                pos: pos.as_vec3().to_array(),
                height,
                coarse: coarse.as_vec3().to_array(),
                grid: [i as u16, j as u16],
            });
        }
    }
    let quarters = std::array::from_fn(|q| {
        let half = QUADS / 2;
        let (i0, j0) = ((q & 1) * half, (q >> 1) * half);
        let points = || {
            (0..=half).flat_map(move |j| (0..=half).map(move |i| grid_index(i0 + i, j0 + j))).flat_map(|k| {
                [glam::Vec3::from(verts[k].pos).as_dvec3(), glam::Vec3::from(verts[k].coarse).as_dvec3()]
            })
        };
        let (lo, hi) = points().fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
        let mid = (lo + hi) * 0.5;
        Sphere {
            center: origin + mid,
            radius: points().map(|p| p.distance(mid)).fold(0.0, f64::max),
            // Coarse tiles miss the sharpest peaks, so leave room for them.
            top: points().map(|p| (origin + p).length()).fold(PLANET_RADIUS, f64::max) + (size * 0.02).min(1_500.0),
        }
    });
    let mut patches = Vec::with_capacity(4 * PATCHES_PER_QUARTER);
    for q in 0..4 {
        for patch in 0..PATCHES_PER_QUARTER {
            let side = QUADS / 2 / PATCHES;
            let i0 = (q & 1) * QUADS / 2 + patch % PATCHES * side;
            let j0 = (q >> 1) * QUADS / 2 + patch / PATCHES * side;
            let points = || {
                (0..(side + 1) * (side + 1))
                    .map(move |k| grid_index(i0 + k % (side + 1), j0 + k / (side + 1)))
                    .flat_map(|k| [Vec3::from(verts[k].pos), Vec3::from(verts[k].coarse)])
            };
            let (lo, hi) = points().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
            let mid = (lo + hi) * 0.5;
            patches.push(mid.extend(points().map(|p| p.distance(mid)).fold(0.0, f32::max)));
        }
    }
    let drop = (origin.normalize() * size * 0.015).as_vec3();
    for edge in 0..4 {
        for k in 0..SIDE {
            let (i, j) = edge_vertex(edge, k);
            let mut v = verts[grid_index(i, j)];
            v.pos = (glam::Vec3::from(v.pos) - drop).to_array();
            v.coarse = (glam::Vec3::from(v.coarse) - drop).to_array();
            verts.push(v);
        }
    }

    // Heights every other slope texel, reaching a little past the border.
    let cover_step = size / (COVER - 1) as f64;
    let ring = COVER + 2 * REACH;
    let around: Vec<f64> = (0..ring * ring)
        .map(|k| {
            let at = |c: usize| (c as f64 - REACH as f64) / (COVER - 1) as f64;
            planet.height(id.dir(at(k % ring), at(k / ring)), texel * RIPPLE)
        })
        .collect();
    let relief = slopes(id, &around, ring);

    let mut cover = Vec::with_capacity(COVER * COVER);
    let mut extra = Vec::with_capacity(COVER * COVER);
    for j in 0..COVER {
        for i in 0..COVER {
            let dir = id.dir(i as f64 / (COVER - 1) as f64, j as f64 / (COVER - 1) as f64);
            let s = planet.surface(dir, cover_step * 2.0);
            cover.push([s.rock, s.snow, s.sand, s.forest].map(unorm));
            let depth = if s.water == f64::MIN { -2000.0 } else { s.water - s.height };
            // How far the ground sits below its surroundings, for soft shading in valleys and gullies.
            let here = around[j * ring + i + REACH * ring + REACH];
            let sum: f64 = [(REACH, 0), (0, REACH), (REACH * 2, REACH), (REACH, REACH * 2)]
                .iter()
                .map(|(di, dj)| around[(j + dj) * ring + i + di] - here)
                .sum();
            let hollow = sum / (4.0 * REACH as f64 * cover_step);
            extra.push([unorm(s.moisture), unorm(0.5 + hollow as f32), pack_depth(depth), pack_bank(s.bank)]);
        }
    }

    let water = water_mesh(planet, id, origin, parent, quad);
    TileData {
        id,
        origin,
        verts,
        water,
        relief,
        cover,
        extra,
        quarters,
        patches,
        build_ms: start.elapsed().as_secs_f32() * 1e3,
    }
}

/// Slopes at every relief texel from heights at every other one. A cubic through them loses nothing
/// that `RIPPLE` had left in. Neighbouring tiles share the heights, so they agree along their border.
fn slopes(id: TileId, heights: &[f64], ring: usize) -> Vec<[u16; 2]> {
    // Value and change per step on a node, or halfway to the next one.
    let value = |h: [f64; 4], halfway: bool| {
        if halfway { (9.0 * (h[1] + h[2]) - h[0] - h[3]) / 16.0 } else { h[1] }
    };
    let change = |h: [f64; 4], halfway: bool| {
        if halfway { 1.375 * (h[2] - h[1]) + 0.125 * (h[0] - h[3]) } else { 0.5 * (h[2] - h[0]) }
    };
    let step = 1.0 / (COVER - 1) as f64;
    let mut out = Vec::with_capacity(RELIEF * RELIEF);
    for j in 0..RELIEF {
        for i in 0..RELIEF {
            let (x, y) = (i / 2 + REACH - 1, j / 2 + REACH - 1);
            let (mid_x, mid_y) = (i % 2 == 1, j % 2 == 1);
            let at = |dx: usize, dy: usize| heights[(y + dy) * ring + x + dx];
            let along_u: [f64; 4] = std::array::from_fn(|dx| value(std::array::from_fn(|dy| at(dx, dy)), mid_y));
            let along_v: [f64; 4] = std::array::from_fn(|dy| value(std::array::from_fn(|dx| at(dx, dy)), mid_x));
            // Metres in a step, which varies a little across a cube face.
            let (u, v) = (i as f64 * 0.5 * step, j as f64 * 0.5 * step);
            let here = id.dir(u, v);
            let metres = |d: DVec3| here.distance(d) * PLANET_RADIUS;
            out.push([
                half((change(along_u, mid_x) / metres(id.dir(u + step, v))) as f32),
                half((change(along_v, mid_y) / metres(id.dir(u, v + step))) as f32),
            ]);
        }
    }
    out
}

/// Grid position of the k-th vertex along an edge: bottom, top, left, right.
pub fn edge_vertex(edge: usize, k: usize) -> (usize, usize) {
    match edge {
        0 => (k, 0),
        1 => (k, QUADS),
        2 => (0, k),
        _ => (QUADS, k),
    }
}

/// The point on the parent's drawn triangles above a child's grid vertex.
fn on_parent(id: TileId, i: usize, j: usize, mut at: impl FnMut(usize) -> DVec3) -> DVec3 {
    let q = id.quadrant();
    let (a, b) = ((q & 1) * QUADS + i, (q >> 1) * QUADS + j);
    let low = grid_index(a / 2, b / 2);
    // Quads split along the diagonal from low to high corner, so midpoints on it stay on the surface.
    let high = grid_index(a.div_ceil(2), b.div_ceil(2));
    if low == high { at(low) } else { (at(low) + at(high)) * 0.5 }
}

fn water_mesh(
    planet: &Planet,
    id: TileId,
    origin: DVec3,
    parent: Option<&TileData>,
    quad: f64,
) -> Option<Vec<WaterVertex>> {
    let mut levels: Vec<Option<f64>> = (0..SIDE * SIDE)
        .map(|k| {
            let dir = id.dir((k % SIDE) as f64 / QUADS as f64, (k / SIDE) as f64 / QUADS as f64);
            let s = planet.surface(dir, quad * 2.0);
            // Past the bank the surface carries on under the ground, which draws the shoreline itself.
            // Rivers too narrow for this mesh are painted on the ground instead.
            let river = quad < RIVER_QUAD && (s.bank as f64) < quad * 2.5;
            if s.water != f64::MIN && (s.height < 0.0 || river) { Some(s.water) } else { river.then_some(s.river) }
        })
        .collect();
    let mut puddle = vec![false; SIDE * SIDE];
    if quad < PUDDLE_QUAD && levels.iter().all(Option::is_none) {
        puddles(planet, id, quad, &mut levels, &mut puddle);
    }
    if levels.iter().all(Option::is_none) {
        return None;
    }
    // The same at the seaside.
    for _ in 0..if puddle.contains(&true) { 0 } else { 3 } {
        let before = levels.clone();
        for j in 0..SIDE {
            for i in 0..SIDE {
                if before[grid_index(i, j)].is_some() {
                    continue;
                }
                let near = (j.saturating_sub(1)..=(j + 1).min(QUADS))
                    .flat_map(|y| (i.saturating_sub(1)..=(i + 1).min(QUADS)).map(move |x| (x, y)));
                let (sum, n) = near
                    .filter_map(|(x, y)| before[grid_index(x, y)])
                    .fold((0.0, 0), |(sum, n), h| (sum + h, n + 1));
                levels[grid_index(i, j)] = (n > 0).then(|| sum / n as f64);
            }
        }
    }
    let parent_water = parent.and_then(|p| p.water.as_ref().map(|w| (p.origin, w)));
    Some(
        levels
            .iter()
            .enumerate()
            .map(|(k, level)| {
                let (i, j) = (k % SIDE, k / SIDE);
                let dir = id.dir(i as f64 / QUADS as f64, j as f64 / QUADS as f64);
                let pos = dir * (PLANET_RADIUS + level.unwrap_or(0.0)) - origin;
                let coarse = parent_water.map_or(pos, |(parent_origin, water)| {
                    let mut dry = false;
                    let p = on_parent(id, i, j, |k| {
                        dry |= water[k].wet == 0.0;
                        glam::Vec3::from(water[k].pos).as_dvec3()
                    });
                    if dry { pos } else { p + (parent_origin - origin) }
                });
                WaterVertex {
                    pos: pos.as_vec3().to_array(),
                    wet: level.map_or(0.0, |_| if puddle[k] { 2.0 } else { 1.0 }),
                    coarse: coarse.as_vec3().to_array(),
                    grid: [i as u16, j as u16],
                }
            })
            .collect(),
    )
}

/// Damp level ground holds water where it dips below its own average.
fn puddles(planet: &Planet, id: TileId, quad: f64, levels: &mut [Option<f64>], puddle: &mut [bool]) {
    const BROAD: f64 = 9.0;
    let mut any = false;
    let mut found = vec![None; SIDE * SIDE];
    for (k, found) in found.iter_mut().enumerate() {
        let at = |i: f64, j: f64| id.dir(i / QUADS as f64, j / QUADS as f64);
        let (i, j) = ((k % SIDE) as f64, (k / SIDE) as f64);
        let step = 3.0 / quad;
        let smooth = |di: f64, dj: f64| planet.height(at(i + di * step, j + dj * step), BROAD);
        let (here, east, north) = (smooth(0.0, 0.0), smooth(1.0, 0.0), smooth(0.0, 1.0));
        let slope = (east - here).hypot(north - here) / 3.0;
        // Judged coarsely, so a puddle's edge comes from the ground and not from this test.
        let damp = planet.surface(at(i, j), BROAD);
        // On dry or tilted ground the surface sinks out of sight.
        let hold = (damp.moisture as f64 - 0.45).clamp(-0.5, 0.3) - slope * 1.6 - damp.snow as f64;
        let level = here - 0.16 + hold * 0.35;
        *found = Some(level);
        any |= level > planet.height(at(i, j), quad * 2.0);
    }
    if any {
        levels.copy_from_slice(&found);
        puddle.fill(true);
    }
}

pub struct Want {
    pub id: TileId,
    pub urgency: f64,
    pub parent: Option<Arc<TileData>>,
}

#[derive(Default)]
struct Queue {
    /// Most urgent last.
    wants: Vec<Want>,
    building: HashSet<TileId>,
    closed: bool,
}

/// Threads that build the most urgent tile first. The wish list is replaced every frame.
pub struct Builders {
    shared: Arc<(Mutex<Queue>, Condvar)>,
    done: Receiver<TileData>,
}

impl Builders {
    pub fn new(planet: Arc<Planet>) -> Self {
        let shared = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let (send, done) = crossbeam_channel::unbounded();
        // Leave room for the frame itself, the system and plant placement.
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        for _ in 0..cores.saturating_sub(3).clamp(2, 6) {
            let (shared, send, planet) = (shared.clone(), send.clone(), planet.clone());
            std::thread::Builder::new()
                .name("terrain".into())
                .spawn(move || work(&shared, &send, &planet))
                .expect("could not start a terrain thread");
        }
        Self { shared, done }
    }

    pub fn request(&self, mut wants: Vec<Want>) {
        wants.sort_unstable_by(|a, b| b.urgency.total_cmp(&a.urgency));
        let mut queue = self.shared.0.lock().unwrap();
        wants.retain(|w| !queue.building.contains(&w.id));
        queue.wants = wants;
        self.shared.1.notify_all();
    }

    pub fn finished(&self) -> Option<TileData> {
        let tile = self.done.try_recv().ok()?;
        self.shared.0.lock().unwrap().building.remove(&tile.id);
        Some(tile)
    }
}

impl Drop for Builders {
    fn drop(&mut self) {
        self.shared.0.lock().unwrap().closed = true;
        self.shared.1.notify_all();
    }
}

fn work(shared: &(Mutex<Queue>, Condvar), done: &Sender<TileData>, planet: &Planet) {
    loop {
        let want = {
            let mut queue = shared.0.lock().unwrap();
            loop {
                if queue.closed {
                    return;
                }
                if let Some(want) = queue.wants.pop() {
                    queue.building.insert(want.id);
                    break want;
                }
                queue = shared.1.wait(queue).unwrap();
            }
        };
        if done.send(build(planet, want.id, want.parent.as_deref())).is_err() {
            return;
        }
    }
}
