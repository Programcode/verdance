//! The high ranges far from home. The land is lifted while rivers cut it, until the two keep pace: that is what makes ridges
//! branch and gullies feed valleys. Then ice widens the high valleys and hollows out their heads.
//!
//! This runs after the country is finished and touches nothing near the landmark, on the coast or in the lowlands.

use super::erosion::{self, Flow, Rock, SquareMesh, Work};
use super::grid::Square;
use super::local::Local;
use super::noise::{at, fbm, hash, lerp, smoothstep};
use super::site::{self, Bank, RiverField};
use glam::{DVec2, DVec3};
use rayon::prelude::*;

pub const RANGE_N: usize = 2048;
pub const RANGE_CELL: f64 = 64.0;
/// Middle of the fine grid, metres east and north of the landmark.
pub const RANGE_MIDDLE: DVec2 = DVec2::new(-10_000.0, -148_000.0);

/// 0 around home, 1 where the land may turn into mountains.
pub fn away(p: DVec2) -> f64 {
    smoothstep(31_000.0, 47_000.0, p.length())
}

/// A square grid somewhere on the local map.
#[derive(Clone, Copy)]
struct Field {
    n: usize,
    cell: f64,
    middle: DVec2,
}

impl Field {
    fn at(&self, i: usize) -> DVec2 {
        let c = |c: usize| (c as f64 + 0.5 - self.n as f64 * 0.5) * self.cell;
        self.middle + DVec2::new(c(i % self.n), c(i / self.n))
    }
    fn rim(&self, i: usize) -> bool {
        let (x, y) = (i % self.n, i / self.n);
        x == 0 || y == 0 || x == self.n - 1 || y == self.n - 1
    }
}

/// What the ranges are carved from.
struct Block<'a> {
    /// The country before, and a smoothed copy of it.
    old: &'a Square,
    local: &'a Local,
    rivers: &'a [Vec<Bank>],
    seed: u32,
}

impl Block<'_> {
    /// How much of a place belongs to the mountains, 0 to 1.
    fn own(&self, p: DVec2) -> f64 {
        let away = away(p);
        let inside = smoothstep(1.0, 0.9, p.x.abs().max(p.y.abs()) / self.old.half());
        if away == 0.0 || inside == 0.0 {
            return 0.0;
        }
        smoothstep(1_000.0, 2_600.0, self.old.sample(p.x, p.y, 4).0 as f64) * away * inside
    }

    /// Lifts and cuts, from a coarse grid to a fine one. `start` is the ground to begin with, if there is any.
    fn carve(&self, field: Field, stages: &[(usize, usize, f64)], start: Option<&Square>) -> Vec<f32> {
        let mut height: Vec<f32> = Vec::new();
        for &(down, steps, lift) in stages {
            let here = Field { n: field.n / down, cell: field.cell * down as f64, ..field };
            let coarse = (!height.is_empty()).then(|| Square::new(here.n / 2, here.cell * 2.0, std::mem::take(&mut height), 1));
            let river = RiverField::around(self.rivers, here.n, here.cell, site::REACH, here.middle);
            struct Cell {
                h: f32,
                soft: f32,
                steep: f32,
                lift: f32,
                fixed: bool,
            }
            let cells: Vec<Cell> = (0..here.n * here.n)
                .into_par_iter()
                .map(|i| {
                    let p = here.at(i);
                    let old = self.old.sample(p.x, p.y, 0).0 as f64;
                    let own = self.own(p);
                    let wet = river.side[i].abs() < river.half[i].max(0.55 * here.cell as f32);
                    if own <= 0.0 || here.rim(i) || (wet && old > 0.0) {
                        let h = if wet && old > 0.0 { river.level[i].max(0.0) } else { start.map_or(old, |s| s.sample(p.x, p.y, 0).0 as f64) as f32 };
                        return Cell { h, soft: 1.0, steep: 1.0, lift: 0.0, fixed: true };
                    }
                    let w = self.local.to_dir(p.x, p.y) * super::PLANET_RADIUS;
                    let big = self.old.sample(p.x, p.y, 4).0 as f64;
                    let bump = at(w, here.cell * 2.7, self.seed + 200 + down as u32);
                    // Water on a grid runs in eight directions. Bending the land a little before every finer grid hides them.
                    let bend = |cell: f64, k: u32| {
                        let edge = own * smoothstep(1.0, 0.85, (p - here.middle).abs().max_element() / (here.n as f64 * here.cell * 0.5));
                        p + DVec2::new(at(w, cell * 7.0, self.seed + k), at(w, cell * 7.0, self.seed + k + 1)) * cell * 1.1 * edge
                            + DVec2::new(at(w, cell * 2.9, self.seed + k + 2), at(w, cell * 2.9, self.seed + k + 3)) * cell * 0.35 * edge
                    };
                    let h = match (&coarse, start) {
                        (Some(c), _) => {
                            let q = bend(c.cell, 220 + 4 * down as u32) - here.middle;
                            c.sample(q.x, q.y, 0).0 as f64 + bump * here.cell * 0.05 * own
                        }
                        (None, Some(s)) => {
                            let q = bend(s.cell, 260);
                            s.sample(q.x, q.y, 0).0 as f64 + bump * here.cell * 0.05 * own
                        }
                        (None, None) => lerp(old, 900.0 + 0.35 * big + 420.0 * fbm(w, 24_000.0, 5, 0.6, self.seed + 210), own),
                    };
                    // Hard and soft rock lie in bands that bend.
                    let band = at(w + DVec3::splat(3_500.0 * at(w, 21_000.0, self.seed + 212)), 7_500.0, self.seed + 211);
                    Cell {
                        h: h as f32,
                        soft: (1.0 - 0.45 * band) as f32 * (0.8 + 0.4 * site::cell_random(i, self.seed + 5)),
                        steep: (0.92 + 0.30 * band + 0.14 * at(w, 1_700.0, self.seed + 213)) as f32,
                        lift: (lift * smoothstep(0.0, 0.2, own) * (0.45 + 0.55 * smoothstep(1_500.0, 5_200.0, big)) * (1.0 + 0.38 * at(w, 47_000.0, self.seed + 214))) as f32,
                        fixed: false,
                    }
                })
                .collect();
            height = cells.iter().map(|c| c.h).collect();
            let fixed: Vec<bool> = cells.iter().map(|c| c.fixed).collect();
            let softness: Vec<f32> = cells.iter().map(|c| c.soft).collect();
            let steepest: Vec<f32> = cells.iter().map(|c| c.steep).collect();
            let uplift: Vec<f32> = cells.iter().map(|c| c.lift).collect();
            let mesh = SquareMesh { n: here.n, cell: here.cell };
            let rock = Rock { softness: &softness, steepest: &steepest, uplift: &uplift };
            erosion::run(&mesh, &mut height, &fixed, &rock, &Work { steps, strength: 72.0, pace: 1.0 }, None);
            if down == 2 && start.is_some() {
                self.ice(here, &mesh, &mut height, &fixed);
            }
            if down == 1 {
                let level = self.floors(here, &mesh, &mut height, &fixed);
                // The slopes above the new floors slump until they hold.
                let held: Vec<bool> = fixed.iter().zip(&level).map(|(a, b)| *a || *b).collect();
                let still = vec![0.0; held.len()];
                let rock = Rock { softness: &softness, steepest: &steepest, uplift: &still };
                erosion::run(&mesh, &mut height, &held, &rock, &Work { steps: 3, strength: 2.0, pace: 1.0 }, None);
                // What falls from the faces piles up at their feet in even slopes. Nothing is taken from the crests.
                for _ in 0..if start.is_some() { 10 } else { 0 } {
                    let bare = height.clone();
                    erosion::creep(&mesh, &mut height, &held, |_| 0.19);
                    height.par_iter_mut().zip(&bare).for_each(|(h, b)| *h = h.max(*b));
                }
            }
        }
        height
    }

    /// Rivers that have gathered a lot of land lay down what they carry: wide, level valley floors. Says where those are.
    fn floors(&self, here: Field, mesh: &SquareMesh, height: &mut [f32], fixed: &[bool]) -> Vec<bool> {
        let area = erosion::flow(mesh, height, fixed).area;
        let before = height.to_vec();
        let cell = here.cell as f32;
        let n = here.n as i32;
        // Every cell takes the level of the river it lies closest to, for the width of that river.
        let mut near = vec![(1.0f32, 0.0f32, 0.0f32); height.len()];
        for (i, a) in area.iter().enumerate() {
            let wide = 21.0 * (a * 1e-6).powf(0.44);
            if wide < 0.9 * cell || fixed[i] {
                continue;
            }
            let r = (1.6 * wide / cell).ceil() as i32;
            let (x, y) = (i as i32 % n, i as i32 / n);
            for b in (y - r).max(1)..(y + r + 1).min(n - 1) {
                for a in (x - r).max(1)..(x + r + 1).min(n - 1) {
                    let d = (((a - x) * (a - x) + (b - y) * (b - y)) as f32).sqrt() * cell / (1.6 * wide);
                    let j = (b * n + a) as usize;
                    if d < near[j].0 {
                        near[j] = (d, before[i], wide);
                    }
                }
            }
        }
        height.par_iter_mut().enumerate().for_each(|(i, h)| {
            let (d, floor, wide) = near[i];
            if d < 1.0 && !fixed[i] {
                // Level in the middle, then the foot of the slopes.
                let own = smoothstep(1.0, 0.45, d as f64) as f32;
                *h += (floor + 1.0 + (6.0 + 0.5 * wide) * d * d * d - *h) * own;
            }
        });
        near.iter().map(|n| n.0 < 0.4).collect()
    }

    /// Glaciers gather in the high valleys, wear them into broad troughs, and hollow out bowls where they begin.
    fn ice(&self, here: Field, mesh: &SquareMesh, height: &mut [f32], fixed: &[bool]) {
        let Flow { order, to, area, .. } = erosion::flow(mesh, height, fixed);
        let cell = here.cell as f32;
        let mut ice: Vec<f32> = (0..height.len()).into_par_iter().map(|i| 1e-6 * cell * cell * smoothstep(2_900.0, 3_900.0, height[i] as f64) as f32).collect();
        let mut heads = Vec::new();
        for &i in order.iter().rev() {
            let (i, t) = (i as usize, to[i as usize] as usize);
            if t != i {
                // Low down it melts.
                let left = ice[i] * (1.0 - 0.05 * smoothstep(3_000.0, 2_200.0, height[i] as f64) as f32);
                if ice[t] < 0.5 && ice[t] + left >= 0.5 && height[t] > 3_500.0 {
                    heads.push(t);
                }
                ice[t] += left;
            }
        }
        let _ = area;
        let before = height.to_vec();
        let mut cut = |i: usize, reach: f32, target: &dyn Fn(f32) -> f32| {
            let n = here.n as i32;
            let r = (reach / cell).ceil() as i32;
            let (x, y) = (i as i32 % n, i as i32 / n);
            for b in (y - r).max(1)..(y + r + 1).min(n - 1) {
                for a in (x - r).max(1)..(x + r + 1).min(n - 1) {
                    let d = (((a - x) * (a - x) + (b - y) * (b - y)) as f32).sqrt() * cell;
                    let j = (b * n + a) as usize;
                    if d < reach && !fixed[j] {
                        height[j] = height[j].min(target(d));
                    }
                }
            }
        };
        for i in 0..before.len() {
            if ice[i] > 0.8 && !fixed[i] {
                let wide = (190.0 * ice[i].powf(0.38)).min(1_100.0);
                let floor = before[i];
                cut(i, wide * 1.35, &|d| floor + 0.85 * wide * ((d / wide).powf(2.6) - 0.03).max(0.0));
            }
        }
        for (k, &i) in heads.iter().enumerate() {
            let wide = 300.0 + 330.0 * site::cell_random(k, self.seed + 7);
            let floor = before[i] - 25.0;
            cut(i, wide * 1.2, &|d| floor + wide * 1.1 * (d / wide).powi(4));
        }
    }
}

/// A lake in a bowl that ice has left: middle in metres from the middle of the range, level and reach.
#[derive(Clone, Copy, Debug)]
pub struct Tarn {
    pub at: DVec2,
    pub level: f64,
    pub reach: f64,
}

impl Tarn {
    /// Distance from the middle, 1 on the shore. Shores wander, the same here as where the bowl was cut.
    pub fn off(&self, p: DVec2, seed: u32) -> f64 {
        let ragged = 1.0 + 0.22 * at_flat(p, 420.0, seed + 280) + 0.10 * at_flat(p, 170.0, seed + 281);
        p.distance(self.at) / (self.reach * ragged)
    }
}

pub const TARNS: usize = 48;

/// Hollows out the heads of the highest valleys, each behind a low dam of rock, and says where the water stands.
fn tarns(field: Field, height: &mut [f32], seed: u32) -> Vec<Tarn> {
    let mesh = SquareMesh { n: field.n, cell: field.cell };
    let fixed: Vec<bool> = (0..height.len()).map(|i| field.rim(i)).collect();
    let Flow { order, to, area, .. } = erosion::flow(&mesh, height, &fixed);
    let n = field.n;
    let place = |i: usize| field.at(i) - field.middle;
    // Where a stream has gathered its first square kilometre or so, high up, and the way down eases off.
    let mut found: Vec<(f64, usize)> = Vec::new();
    for &i in &order {
        let i = i as usize;
        let gathered = area[i] * 1e-6;
        if !(0.55..1.6).contains(&gathered) || !(3_350.0..5_000.0).contains(&height[i]) || place(i).abs().max_element() > 0.38 * n as f64 * field.cell {
            continue;
        }
        let mut below = i;
        for _ in 0..5 {
            below = to[below] as usize;
        }
        let run = (place(i) - place(below)).length().max(field.cell);
        found.push(((height[i] - height[below]) as f64 / run, i));
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut out: Vec<Tarn> = Vec::new();
    for (_, i) in found {
        let mut below = i;
        for _ in 0..5 {
            below = to[below] as usize;
        }
        let up = (place(i) - place(below)).normalize_or(DVec2::X);
        let reach = 190.0 + 230.0 * site::cell_random(i, seed + 9) as f64;
        let at = place(i) + up * reach * 0.9;
        if out.iter().any(|t| t.at.distance(at) < 3_200.0) {
            continue;
        }
        let level = height[i] as f64 + 3.0;
        let tarn = Tarn { at, level, reach };
        let r = (2.3 * reach / field.cell).ceil() as i64;
        let c = at / field.cell + n as f64 * 0.5;
        for y in c.y as i64 - r..=c.y as i64 + r {
            for x in c.x as i64 - r..=c.x as i64 + r {
                let j = (y * n as i64 + x) as usize;
                let d = tarn.off(place(j), seed);
                let h = height[j] as f64;
                let bowl = if d < 1.0 { level - 26.0 * (1.0 - d * d) } else { level + 0.9 * reach * (d - 1.0).powi(2) * 1.6 + 5.0 * (d - 1.0) };
                // A dam where the ground would fall away, and the headwall cut back everywhere else.
                let dam = level + 7.0 * smoothstep(1.0, 1.25, d);
                let h = if d < 1.0 { bowl } else { h.min(bowl).max(dam * smoothstep(1.75, 1.35, d) + h.min(bowl) * (1.0 - smoothstep(1.75, 1.35, d))) };
                height[j] = lerp(h, height[j] as f64, smoothstep(1.9, 2.25, d)) as f32;
            }
        }
        out.push(tarn);
        if out.len() == TARNS {
            break;
        }
    }
    out
}

fn at_flat(p: DVec2, wave: f64, seed: u32) -> f64 {
    at(DVec3::new(p.x, p.y, 0.0), wave, seed)
}

/// Gullies and ribs too small for the grid. They run straight down the slope they lie on, and each finer set runs down the
/// sides of the one before, so they branch. Takes metres from the middle of the range and the slope there; returns height
/// and the slope it adds.
/// `coarse` is 1 where only the country grid holds the shape, which leaves wider ones to be made here.
pub fn gullies(p: DVec2, slope: DVec2, coarse: f64, min_wavelength: f64, seed: u32) -> (f64, DVec2) {
    let (mut height, mut lean) = (0.0, DVec2::ZERO);
    if slope.length_squared() < 0.09 {
        return (height, lean);
    }
    // Some faces are deeply cut, others are bare slabs or lie under their own rubble.
    let cut = 0.25 + 1.1 * smoothstep(-0.35, 0.55, at_flat(p, 1_900.0, seed + 291));
    for (k, (wave, tall)) in [(2_300.0, 0.090), (980.0, 0.080), (410.0, 0.060), (170.0, 0.052), (70.0, 0.050), (28.0, 0.042)].into_iter().enumerate() {
        let here = if k < 2 { coarse } else { 1.0 };
        if here == 0.0 {
            continue;
        }
        let seen = (wave * 0.5 / min_wavelength.max(1e-9) - 1.0).clamp(0.0, 1.0);
        let all = slope + lean;
        let steep = all.length();
        let own = seen * smoothstep(0.3, 0.95, steep) * (1.0 + 0.4 * steep.min(1.5)) * if k < 2 { here } else { cut };
        if own == 0.0 {
            continue;
        }
        let across = all.perp() / steep;
        // Waves around scattered middles, each lined up with the slope here, melt into one another.
        let q = p / (wave * 1.15);
        let c = q.round();
        let (mut cos, mut sin) = (0.0, 0.0);
        for y in -1..=1 {
            for x in -1..=1 {
                let cell = c + DVec2::new(x as f64, y as f64);
                let h = hash(cell.x as i32, cell.y as i32, k as i32, seed + 290);
                let middle = cell + DVec2::new((h & 1023) as f64, (h >> 10 & 1023) as f64) * (0.6 / 1023.0) - 0.3;
                let away = q - middle;
                let w = (1.0 - away.length_squared() / 1.44).max(0.0);
                let turn = std::f64::consts::TAU * (away.dot(across) * 1.15 + (h >> 20) as f64 / 4096.0);
                let (s, c) = turn.sin_cos();
                let w = w * w * w;
                cos += w * c;
                sin += w * s;
            }
        }
        let size = (cos * cos + sin * sin).sqrt().max(0.12);
        let (cos, sin) = (cos / size, sin / size);
        let tall = tall * wave * own;
        height += tall * cos;
        lean -= across * (sin * tall * std::f64::consts::TAU / wave);
    }
    (height, lean)
}

/// A saddle high on a ridge to set down on: metres from the middle of the range, and which way the view is.
#[derive(Clone, Copy, Debug)]
pub struct Pass {
    pub at: DVec2,
    pub look: DVec2,
}

/// The saddle with the best view: summits on both sides along the ridge, deep valleys to the
/// front and back, and peaks beyond them.
///
/// Ice once spilled over it and wore it broad, so there is room to land.
fn pass(field: Field, height: &mut [f32]) -> Pass {
    let n = field.n as i64;
    let before = height.to_vec();
    let at = |x: f64, y: f64| -> f64 {
        let (x, y) = ((x.round() as i64).clamp(0, n - 1), (y.round() as i64).clamp(0, n - 1));
        before[(y * n + x) as usize] as f64
    };
    let cell = field.cell;
    let rows: Vec<(f64, DVec2, DVec2)> = ((n / 5)..(n * 4 / 5))
        .into_par_iter()
        .filter_map(|y| {
            let mut best: Option<(f64, DVec2, DVec2)> = None;
            for x in (n / 5)..(n * 4 / 5) {
                let h = before[(y * n + x) as usize] as f64;
                if !(4_650.0..5_400.0).contains(&h) {
                    continue;
                }
                let (fx, fy) = (x as f64, y as f64);
                let near = |r: f64| (0..8).map(|k| f64::from(k) * std::f64::consts::FRAC_PI_4).map(move |a| (at(fx + r * a.cos(), fy + r * a.sin()) - h, a));
                if near(1.0).any(|(d, _)| d.abs() / cell > 0.75) {
                    continue;
                }
                // In the light of the morning sun, which stands 15 degrees high, a little north of east.
                let shaded = (-1..=1).any(|k| {
                    let d = DVec2::from_angle(0.31 + 0.13 * k as f64);
                    (1..60).any(|m| (at(fx + d.x * m as f64 * 2.0, fy + d.y * m as f64 * 2.0) - h + 40.0) / (m as f64 * 2.0 * cell) > 0.24)
                });
                if shaded {
                    continue;
                }
                for k in 0..8 {
                    let ridge = DVec2::from_angle(k as f64 * std::f64::consts::PI / 8.0);
                    let step = |d: DVec2, m: f64| at(fx + d.x * m / cell, fy + d.y * m / cell) - h;
                    let shoulders = step(ridge, 480.0).min(step(-ridge, 480.0));
                    let drop = -step(ridge.perp(), 600.0).max(step(-ridge.perp(), 600.0));
                    if shoulders < 45.0 || drop < 170.0 {
                        continue;
                    }
                    for look in [ridge.perp(), -ridge.perp()] {
                        // What lies in front: how deep the valley is, and how the skyline beyond it rises and falls.
                        let edge = step(look, 150.0);
                        let (mut deep, mut sum, mut square, mut blocked) = (0.0, 0.0, 0.0, 0.0);
                        for k in -6..=6 {
                            let d = DVec2::from_angle(k as f64 * 0.09).rotate(look);
                            let (mut seen, mut sky) = (0.0f64, -90.0f64);
                            let mut m = 300.0;
                            while m < 26_000.0 {
                                let rise = step(d, m) - edge - m * m / 1.27e7;
                                let angle = (rise / m).atan().to_degrees();
                                // Only depths that nothing hides count.
                                if angle > sky && rise < -300.0 {
                                    seen += (-rise).min(1_600.0) / 1_600.0;
                                }
                                sky = sky.max(angle);
                                m *= 1.13;
                            }
                            deep += seen / 13.0;
                            sum += sky / 13.0;
                            square += sky * sky / 13.0;
                            blocked += (sky - 5.0).max(0.0) / 13.0;
                        }
                        // The sun stands low in the east. Looking into it shows nothing.
                        let score = drop.min(500.0) / 500.0 + shoulders.min(260.0) / 260.0 + deep / 5.0 + (square - sum * sum).max(0.0).sqrt() / 1.5 - 0.5 * blocked - 1.2 * (look.x - 0.5).max(0.0);
                        if best.is_none_or(|b| score > b.0) {
                            best = Some((score, field.at((y * n + x) as usize) - field.middle, look));
                        }
                    }
                }
            }
            best
        })
        .collect();
    let best = rows.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, DVec2::ZERO, DVec2::Y));
    eprintln!("  pass scores {:.2}", best.0);
    let pass = Pass { at: best.1, look: best.2 };
    let level = at((pass.at.x / cell) + n as f64 * 0.5 - 0.5, (pass.at.y / cell) + n as f64 * 0.5 - 0.5) - 14.0;
    for (i, h) in height.iter_mut().enumerate() {
        let off = field.at(i) - field.middle - pass.at;
        if off.length_squared() < 60_000.0 {
            // Longer across the ridge than along it, and gently hollowed.
            let d = DVec2::new(off.dot(pass.look), 1.35 * off.perp_dot(pass.look)).length();
            let shelf = level + 0.00035 * off.perp_dot(pass.look).powi(2) - 0.00012 * off.dot(pass.look).powi(2);
            *h = lerp(*h as f64, shelf, smoothstep(200.0, 85.0, d)) as f32;
        }
    }
    pass
}

/// Rebuilds the ranges in the country grid, and returns the finer grid over the greatest of them and its lakes.
pub fn raise(country: &mut Vec<f32>, n: usize, cell: f64, local: &Local, rivers: &[Vec<Bank>], seed: u32) -> (Vec<f32>, Vec<Tarn>, Pass) {
    let old = Square::new(n, cell, country.clone(), 5);
    let block = Block { old: &old, local, rivers, seed };
    let whole = Field { n, cell, middle: DVec2::ZERO };
    let new = block.carve(whole, &[(4, 130, 42.0), (2, 40, 42.0), (1, 8, 42.0)], None);
    country.par_iter_mut().enumerate().for_each(|(i, h)| {
        let own = block.own(whole.at(i));
        if own > 0.0 {
            *h = lerp(*h as f64, new[i] as f64, smoothstep(0.0, 0.8, own)) as f32;
        }
    });
    let around = Square::new(n, cell, country.clone(), 1);
    let mut sorted: Vec<f32> = new.iter().enumerate().filter(|(i, _)| block.own(whole.at(*i)) > 0.9).map(|v| *v.1).collect();
    sorted.sort_by(f32::total_cmp);
    eprintln!("  mountains: {:?}", [0.05, 0.25, 0.5, 0.75, 0.95, 0.999].map(|q| sorted[(sorted.len() as f64 * q) as usize] as i32));
    let range = Field { n: RANGE_N, cell: RANGE_CELL, middle: RANGE_MIDDLE };
    let mut fine = block.carve(range, &[(4, 30, 42.0), (2, 14, 42.0), (1, 6, 8.0)], Some(&around));
    // Where the mountains run out into hills, both grids hold the same hills.
    fine.par_iter_mut().enumerate().for_each(|(i, h)| {
        let p = range.at(i);
        let own = smoothstep(0.0, 0.8, block.own(p));
        if own < 1.0 {
            *h = lerp(around.sample(p.x, p.y, 0).0 as f64, *h as f64, own) as f32;
        }
    });
    let lakes = tarns(range, &mut fine, seed);
    eprintln!("  lakes: {} at {:?}", lakes.len(), lakes.iter().take(6).collect::<Vec<_>>());
    let pass = pass(range, &mut fine);
    eprintln!("  {pass:?}");
    (fine, lakes, pass)
}
