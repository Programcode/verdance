//! Turns planet and moon into tiles on background threads.

use super::tree::{TileId, finest_level};
use crate::body::Ground;
use crate::planet::Surface;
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
const PUDDLE_QUAD: f64 = 1.3;
/// How much closer to the ground, in quads, the other fold must bring a quad's middle.
const FOLD_GAIN: f64 = 0.02;
/// On tiles up to this size, metres, one sample per mesh vertex is enough to say what the ground is made of.
const SPARSE_SIZE: f64 = 200.0;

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
    /// Metres of still sea over the ground, here and on the parent, negative ashore. `INLAND` where the water is not the sea.
    pub depth: [f32; 2],
}

/// Deep enough for waves not to feel the ground.
const INLAND: f32 = 5_000.0;

#[derive(Clone, Copy, Debug)]
pub struct Sphere {
    pub center: DVec3,
    pub radius: f64,
    /// Highest point inside, metres from the body's centre.
    pub top: f64,
}

pub struct TileData {
    pub id: TileId,
    pub origin: DVec3,
    pub verts: Vec<Vertex>,
    /// Quads folded along the other diagonal, from the bottom right corner to the top left.
    pub folds: Vec<bool>,
    pub water: Option<Vec<WaterVertex>>,
    /// Bounds of the water in each quarter, which can lie far above the ground: centre relative to
    /// `origin` and radius. A quarter without water has a radius of minus infinity.
    pub water_bounds: [Vec4; 4],
    /// Slope along the face's u and v axes, as half floats.
    pub relief: Vec<[u16; 2]>,
    /// Rock, cold (young dust on the moon), sand, forest.
    pub cover: Vec<[u8; 4]>,
    /// Moisture, hollowness, water depth, distance to the river bank.
    pub extra: Vec<[u8; 4]>,
    /// Bounds of each quarter, both shapes included.
    pub quarters: [Sphere; 4],
    /// Tight bounds for judging distance: 16 patches in each quarter, centre relative to `origin` and radius.
    pub patches: Vec<Vec4>,
    /// Height of the nearest river or the sea at the corners: along u first, then v. Far below when there is none.
    pub levels: [f32; 4],
    /// How far mountains have ridges of their own at the corners, 0 to 15, four bits each.
    pub carved: u32,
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

pub fn build(body: &dyn Ground, id: TileId, parent: Option<&TileData>) -> TileData {
    let start = Instant::now();
    let (center, radius) = (body.center(), body.radius());
    let size = id.size(radius);
    let quad = size / QUADS as f64;
    let texel = size / (RELIEF - 1) as f64;
    let at = |i: usize, j: usize| id.dir(i as f64 / QUADS as f64, j as f64 / QUADS as f64);

    // One pass over the body serves the ground cover, the mesh and the water. It leaves out detail
    // the mesh's vertices cannot carry.
    let finest = id.level == finest_level(radius);
    let stride = if size > SPARSE_SIZE { 2 } else { 1 };
    let side = QUADS * stride + 1;
    let samples: Vec<Surface> = (0..side * side)
        .map(|k| {
            let at = |c: usize| c as f64 / (side - 1) as f64;
            body.surface(id.dir(at(k % side), at(k / side)), quad * 2.0)
        })
        .collect();
    let mesh_sample = |k: usize| &samples[(k / SIDE * stride) * side + k % SIDE * stride];
    let mut world = Vec::with_capacity(SIDE * SIDE);
    for j in 0..SIDE {
        for i in 0..SIDE {
            let dir = at(i, j);
            // The finest level keeps everything, because feet stand on it.
            let height = if finest { body.height(dir, 0.0) } else { mesh_sample(grid_index(i, j)).height };
            world.push((center + dir * (radius + height) + body.overhang(dir, height), height as f32));
        }
    }
    let origin = world[grid_index(QUADS / 2, QUADS / 2)].0;

    let mut verts: Vec<Vertex> = Vec::with_capacity(VERTS);
    for j in 0..SIDE {
        for i in 0..SIDE {
            let (p, height) = world[grid_index(i, j)];
            let pos = p - origin;
            let coarse = parent.map_or(pos, |parent| {
                let p = on_parent(id, i, j, &parent.folds, |k| DVec3::from(glam::Vec3::from(parent.verts[k].pos).as_dvec3()));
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
            top: points().map(|p| (origin + p).distance(center)).fold(radius, f64::max) + (size * 0.02).min(1_500.0),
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
    let drop = ((origin - center).normalize() * size * 0.015).as_vec3();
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
            body.height(id.dir(at(k % ring), at(k / ring)), texel * RIPPLE)
        })
        .collect();
    let relief = slopes(id, radius, &around, ring);
    let level = |k: usize| {
        let s = &samples[[0, side - 1, side * (side - 1), side * side - 1][k]];
        if s.bank < 600.0 { Some(s.river as f32) } else { (body.has_air() && s.height < 40.0).then_some(0.0) }
    };
    let any = (0..4).find_map(level).unwrap_or(-1e5);
    let levels = std::array::from_fn(|k| level(k).unwrap_or(any));
    let carved = (0..4).map(|k| (body.carved(id.dir((k & 1) as f64, (k >> 1) as f64)) * 15.0).round() as u32) .rev().fold(0, |all, c| all << 4 | c);
    // A crest or gully cuts across the squares of the mesh. Fold each square the way the ground runs through
    // its middle, or crests break up into teeth.
    let folds = (0..QUADS * QUADS)
        .map(|k| {
            let at = |x: usize, y: usize| around[(k / QUADS * 2 + y + REACH) * ring + k % QUADS * 2 + x + REACH];
            let miss = |a: f64, b: f64| ((a + b) * 0.5 - at(1, 1)).abs();
            miss(at(2, 0), at(0, 2)) + quad * FOLD_GAIN < miss(at(0, 0), at(2, 2))
        })
        .collect();

    let cover = to_cover(side, |k| {
        let s = &samples[k];
        [s.rock, if body.has_air() { s.cold } else { s.snow }, s.sand, s.forest].map(unorm)
    });
    let mut extra = to_cover(side, |k| {
        let s = &samples[k];
        let depth = if s.water == f64::MIN { -2000.0 } else { s.water - s.height };
        [unorm(s.moisture), 0, pack_depth(depth), pack_bank(s.bank)]
    });
    for (k, extra) in extra.iter_mut().enumerate() {
        // How far the ground sits below its surroundings, for soft shading in valleys and gullies.
        let (i, j) = (k % COVER, k / COVER);
        let here = around[(j + REACH) * ring + i + REACH];
        let sum: f64 = [(REACH, 0), (0, REACH), (REACH * 2, REACH), (REACH, REACH * 2)]
            .iter()
            .map(|(di, dj)| around[(j + dj) * ring + i + di] - here)
            .sum();
        extra[1] = unorm(0.5 + (sum / (4.0 * REACH as f64 * cover_step)) as f32);
    }

    let surface: Vec<&Surface> = (0..SIDE * SIDE).map(mesh_sample).collect();
    let ground: Vec<f32> = world.iter().map(|w| w.1).collect();
    let water =
        body.has_air().then(|| water_mesh(body, id, origin, parent, quad, &surface, &ground)).flatten();
    let water_bounds = std::array::from_fn(|q| water_quarter(water.as_deref().unwrap_or_default(), q));
    TileData {
        id,
        origin,
        verts,
        folds,
        water,
        water_bounds,
        relief,
        cover,
        extra,
        quarters,
        patches,
        levels,
        carved,
        build_ms: start.elapsed().as_secs_f32() * 1e3,
    }
}

/// Slopes at every relief texel from heights at every other one. A cubic through them loses nothing
/// that `RIPPLE` had left in. Neighbouring tiles share the heights, so they agree along their border.
fn slopes(id: TileId, radius: f64, heights: &[f64], ring: usize) -> Vec<[u16; 2]> {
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
            let metres = |d: DVec3| here.distance(d) * radius;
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
fn on_parent(id: TileId, i: usize, j: usize, folds: &[bool], mut at: impl FnMut(usize) -> DVec3) -> DVec3 {
    let q = id.quadrant();
    let (a, b) = ((q & 1) * QUADS + i, (q >> 1) * QUADS + j);
    let (mut low, mut high) = (grid_index(a / 2, b / 2), grid_index(a.div_ceil(2), b.div_ceil(2)));
    // The middle of a quad lies on its fold.
    if a % 2 == 1 && b % 2 == 1 && folds.get(b / 2 * QUADS + a / 2) == Some(&true) {
        (low, high) = (grid_index(a / 2 + 1, b / 2), grid_index(a / 2, b / 2 + 1));
    }
    if low == high { at(low) } else { (at(low) + at(high)) * 0.5 }
}

fn water_mesh(
    body: &dyn Ground,
    id: TileId,
    origin: DVec3,
    parent: Option<&TileData>,
    quad: f64,
    surface: &[&Surface],
    ground: &[f32],
) -> Option<Vec<WaterVertex>> {
    let mut levels: Vec<Option<f64>> = surface
        .iter()
        .map(|s| {
            // Past the bank the surface carries on under the ground, which draws the shoreline itself.
            // Rivers too narrow for this mesh are painted on the ground instead.
            let river = quad < RIVER_QUAD && (s.bank as f64) < quad * 2.5;
            // Waves run up a beach by the sea.
            if s.salt > 0.3 && s.height >= 0.0 && s.height < 1.6 {
                return Some(0.0);
            }
            if s.water != f64::MIN && (s.height < 0.0 || river || quad < 1.3) { Some(s.water) } else { river.then_some(s.river) }
        })
        .collect();
    let mut puddle = vec![false; SIDE * SIDE];
    // Beside a river the ground shader fills its own.
    if quad < PUDDLE_QUAD && levels.iter().all(Option::is_none) && surface.iter().all(|s| s.bank > 40.0) {
        puddles(body, id, quad, ground, &mut levels, &mut puddle);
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
                let pos = body.center() + dir * (body.radius() + level.unwrap_or(0.0)) - origin;
                let depth = if *level != Some(0.0) { INLAND } else if ground[k] < 0.0 { surface[k].shoal } else { -ground[k] };
                let mut coarse_depth = (0.0, 0.0);
                let coarse = parent_water.map_or(pos, |(parent_origin, water)| {
                    let mut dry = false;
                    let p = on_parent(id, i, j, &[], |k| {
                        dry |= water[k].wet == 0.0;
                        coarse_depth = (coarse_depth.0 + water[k].depth[0], coarse_depth.1 + 1.0);
                        glam::Vec3::from(water[k].pos).as_dvec3()
                    });
                    if dry {
                        coarse_depth.1 = 0.0;
                        pos
                    } else {
                        p + (parent_origin - origin)
                    }
                });
                let coarse_depth = if coarse_depth.1 > 0.0 { coarse_depth.0 / coarse_depth.1 } else { depth };
                WaterVertex {
                    pos: pos.as_vec3().to_array(),
                    wet: level.map_or(0.0, |_| if puddle[k] { 2.0 } else { 1.0 }),
                    coarse: coarse.as_vec3().to_array(),
                    grid: [i as u16, j as u16],
                    depth: [depth, coarse_depth],
                }
            })
            .collect(),
    )
}

/// Bounds of the water in one quarter, both shapes included.
fn water_quarter(water: &[WaterVertex], q: usize) -> Vec4 {
    let half = QUADS / 2;
    let points = || {
        let inside = |v: &&WaterVertex| {
            let (i, j) = (v.grid[0] as usize, v.grid[1] as usize);
            v.wet > 0.0 && i.abs_diff((q & 1) * QUADS) <= half && j.abs_diff((q >> 1) * QUADS) <= half
        };
        water.iter().filter(inside).flat_map(|v| [Vec3::from(v.pos), Vec3::from(v.coarse)])
    };
    let (lo, hi) = points().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
    if lo.x > hi.x {
        return Vec3::ZERO.extend(f32::NEG_INFINITY);
    }
    let mid = (lo + hi) * 0.5;
    mid.extend(points().map(|p| p.distance(mid)).fold(0.0, f32::max))
}

/// Damp level ground holds water where it dips below its own average.
fn puddles(body: &dyn Ground, id: TileId, quad: f64, ground: &[f32], levels: &mut [Option<f64>], puddle: &mut [bool]) {
    const BROAD: f64 = 9.0;
    // The surface is smooth over metres, so a few points and straight lines between them will do.
    let mut stride = 1;
    while stride < 8 && (stride * 2) as f64 * quad <= 3.0 {
        stride *= 2;
    }
    let nodes = QUADS / stride + 1;
    let level_at: Vec<f64> = (0..nodes * nodes)
        .map(|k| {
            let (i, j) = ((k % nodes * stride) as f64, (k / nodes * stride) as f64);
            let at = |i: f64, j: f64| id.dir(i / QUADS as f64, j / QUADS as f64);
            let step = 3.0 / quad;
            // Judged coarsely, so a puddle's edge comes from the ground and not from this test.
            let damp = body.surface(at(i, j), BROAD);
            let here = damp.height;
            let (east, north) = (body.height(at(i + step, j), BROAD), body.height(at(i, j + step), BROAD));
            let slope = (east - here).hypot(north - here) / 3.0;
            // On dry or tilted ground the surface sinks out of sight.
            let hold = (damp.moisture as f64 - 0.45).clamp(-0.5, 0.3) - slope * 1.6 - damp.snow as f64;
            here - 0.16 + hold * 0.35
        })
        .collect();
    let found: Vec<f64> = (0..SIDE * SIDE)
        .map(|k| {
            let (i, j) = (k % SIDE, k / SIDE);
            let (x, y) = ((i / stride).min(nodes - 2), (j / stride).min(nodes - 2));
            let (u, v) = ((i - x * stride) as f64 / stride as f64, (j - y * stride) as f64 / stride as f64);
            let n = |x: usize, y: usize| level_at[y * nodes + x];
            let row = |y: usize| n(x, y) + (n(x + 1, y) - n(x, y)) * u;
            row(y) + (row(y + 1) - row(y)) * v
        })
        .collect();
    if found.iter().zip(ground).any(|(level, ground)| *level > *ground as f64) {
        for (to, level) in levels.iter_mut().zip(found) {
            *to = Some(level);
        }
        puddle.fill(true);
    }
}

/// Packs samples into the cover texture, filling in between when there are half as many.
fn to_cover(side: usize, pack: impl Fn(usize) -> [u8; 4]) -> Vec<[u8; 4]> {
    let packed: Vec<[u8; 4]> = (0..side * side).map(pack).collect();
    if side == COVER {
        return packed;
    }
    (0..COVER * COVER)
        .map(|k| {
            let (i, j) = (k % COVER, k / COVER);
            let corner = |i: usize, j: usize| packed[j * side + i].map(u32::from);
            let four = [
                corner(i / 2, j / 2),
                corner(i.div_ceil(2), j / 2),
                corner(i / 2, j.div_ceil(2)),
                corner(i.div_ceil(2), j.div_ceil(2)),
            ];
            std::array::from_fn(|c| ((four.iter().map(|f| f[c]).sum::<u32>() + 2) / 4) as u8)
        })
        .collect()
}

pub struct Want {
    pub body: Arc<dyn Ground>,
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
    pub fn new() -> Self {
        let shared = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let (send, done) = crossbeam_channel::unbounded();
        // Leave room for the frame itself, the system and plant placement.
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        for _ in 0..cores.saturating_sub(3).clamp(2, 6) {
            let (shared, send) = (shared.clone(), send.clone());
            std::thread::Builder::new()
                .name("terrain".into())
                .spawn(move || work(&shared, &send))
                .expect("could not start a terrain thread");
        }
        Self { shared, done }
    }

    pub fn request(&self, mut wants: Vec<Want>) {
        wants.sort_unstable_by(|a, b| a.urgency.total_cmp(&b.urgency));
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

fn work(shared: &(Mutex<Queue>, Condvar), done: &Sender<TileData>) {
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
        if done.send(build(&*want.body, want.id, want.parent.as_deref())).is_err() {
            return;
        }
    }
}
