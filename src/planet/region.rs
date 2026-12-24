//! Two nested height grids around the landmark: the country as seen from orbit, and the valley as seen on approach.

use super::erosion::{self, Mesh, Rock, SquareMesh, Work};
use super::globe::{self, Draft, Plan};
use super::grid::{Cube, Sparse, Square, double};
use super::noise::{at, fbm, lerp, simplex, smoothstep};
use super::local::Local;
use super::peaks;
use super::pack::Layer;
use super::site::{self, Bank, FLOOR, RiverField};
use glam::{DVec2, DVec3};
use rayon::prelude::*;

pub const COUNTRY_N: usize = 2048;
pub const COUNTRY_CELL: f64 = 400.0;
pub const VALLEY_N: usize = 2048;
pub const VALLEY_CELL: f64 = 28.0;

pub struct Patch {
    pub height: Square,
    pub side: Sparse,
    /// Metres to the nearest shore, negative in the water. Safe to blend where the nearest bend changes.
    pub shore: Sparse,
    pub level: Sparse,
    pub half: Sparse,
}

impl Patch {
    pub fn new(n: usize, cell: f64, height: Vec<f32>, rivers: &[Vec<Bank>]) -> Self {
        let r = RiverField::new(rivers, n, cell, site::REACH);
        let one = |d: &[f32]| Sparse::new(n, cell, d);
        Self { height: Square::new(n, cell, height, 6), shore: one(&r.side.iter().zip(&r.half).map(|(s, h)| s.abs() - h).collect::<Vec<_>>()), side: one(&r.side), level: one(&r.level), half: one(&r.half) }
    }

    /// 1 inside, fading to 0 at the rim.
    #[inline]
    pub fn weight(&self, x: f64, y: f64) -> f64 {
        weight(self.height.half(), x, y)
    }
}

fn centre(i: usize, n: usize, cell: f64) -> DVec2 {
    let c = |c: usize| (c as f64 + 0.5 - n as f64 * 0.5) * cell;
    DVec2::new(c(i % n), c(i / n))
}

fn rim(i: usize, n: usize) -> bool {
    let (x, y) = (i % n, i / n);
    x == 0 || y == 0 || x == n - 1 || y == n - 1
}

/// Ground at the landmark before rivers and without the ridge: a flat floor inside the curl, hills outside.
fn home_ground(p: DVec2, level: f64, away: f64, seed: u32) -> f64 {
    let q = DVec3::new(p.x, p.y, 0.0);
    let c = site::crest(p, seed);
    let outside = smoothstep(-500.0, 5000.0, c.out).max(smoothstep(13_000.0, 22_000.0, p.length()));
    let hills = fbm(q, 7000.0, 5, 0.5, seed + 90) * 0.5 + 0.35;
    // Rises and hollows a few hundred metres across, so the canopy over them rolls.
    let swell = 70.0 * (fbm(q, 1900.0, 4, 0.5, seed + 91) + 0.35) - 55.0 * smoothstep(0.22, 0.0, at(q, 2300.0, seed + 92).abs());
    // Low ground between the clearing and the summit keeps the foot of the wall in sight.
    let view = smoothstep(3_400.0, 1_000.0, (p.x + 500.0).abs()) * smoothstep(3_000.0, 5_500.0, p.y);
    let rise = (1.0 - (-away / 2500.0).exp()) * (1.0 - 0.45 * view);
    level + 5.0 + (swell + 45.0 + outside * 900.0 * hills.max(0.0)) * rise + away * 0.004
}

/// Where the country is hilly (1) and where it is plain (0).
fn hilly(p: DVec3, seed: u32) -> f64 {
    smoothstep(-0.25, 0.35, fbm(p, 85_000.0, 3, 0.5, seed + 103))
}

/// Bends noise so hills line up into ranges.
fn twist(p: DVec3, seed: u32) -> DVec3 {
    DVec3::new(at(p, 38_000.0, seed + 104), at(p, 38_000.0, seed + 105), at(p, 38_000.0, seed + 106)) * 7_000.0
}

/// One doubling of a grid: how much coarser than the finished grid, steps, and what each step stands for.
type Stage = (usize, usize, f32);
const COUNTRY_DRAFT: &[Stage] = &[(8, 20, 1.0), (4, 10, 1.0), (2, 8, 1.0)];
const COUNTRY_FINISH: &[Stage] = &[(1, 5, 1.0)];
const VALLEY: &[Stage] = &[(8, 10, 1.0), (4, 8, 1.0), (2, 5, 1.0), (1, 5, 1.0)];

/// What the country is grown from.
struct Ground<'a> {
    globe: &'a Cube,
    relief: &'a Cube,
    local: &'a Local,
    rivers: &'a [Vec<Bank>],
    seed: u32,
}

fn country(ground: &Ground, mut height: Vec<f32>, stages: &[Stage]) -> Vec<f32> {
    let &Ground { globe, relief, local, rivers, seed } = ground;
    // A wide view of the river, so the land around it leans towards it.
    let (wn, wcell) = (512, 1600.0);
    let wide = RiverField::new(rivers, wn, wcell, 40_000.0);
    let (wide_side, wide_level) = (Square::new(wn, wcell, wide.side.iter().zip(&wide.half).map(|(s, h)| (s.abs() - h).max(0.0)).collect(), 1), Square::new(wn, wcell, wide.level, 1));
    for &(down, steps, pace) in stages {
        let n = COUNTRY_N / down;
        let cell = COUNTRY_CELL * down as f64;
        let fine = RiverField::new(rivers, n, cell, site::REACH);
        let coarse = (!height.is_empty()).then(|| double(&height, n / 2));
        struct Cell {
            h: f32,
            soft: f32,
            steep: f32,
            lift: f32,
            fixed: bool,
        }
        let cells: Vec<Cell> = (0..n * n)
            .into_par_iter()
            .map(|i| {
                let p = centre(i, n, cell);
                let dir = local.to_dir(p.x, p.y);
                let w = dir * super::PLANET_RADIUS;
                let relief = relief.sample(dir, 0) as f64;
                let (ridge, hard) = site::ridge(p, seed);
                // The valley inside the curl is old and low. Lift there would bury the foot of the wall behind hills.
                let quiet = smoothstep(15_000.0, 32_000.0, p.length());
                let river = fine.side[i].abs() < (fine.half[i]).max(0.55 * cell as f32);
                let h = match &coarse {
                    Some(c) if c[i] <= 0.0 => c[i] as f64,
                    Some(c) => c[i] as f64 + at(w, cell * 2.6, seed + 100 + down as u32) * (3.0 + 7.0 * hilly(w, seed) + 26.0 * relief) * cell / 250.0 * smoothstep(0.0, 60.0, c[i] as f64).max(0.05),
                    None => {
                        let base = globe.sample(dir, 0) as f64;
                        let hills = 1.6 * fbm(w + twist(w, seed), 21_000.0, 6, 0.55, seed + 101);
                        let tall = 130.0 + 1150.0 * hilly(w, seed) + 2400.0 * relief;
                        // Shores stay low, so noise shapes the coast without breaking it into islands.
                        let mut h = base + hills * tall.min(9.0 + base.abs() * 0.75);
                        if h > 0.0 {
                            let away = wide_side.sample(p.x, p.y, 0).0 as f64;
                            let level = wide_level.sample(p.x, p.y, 0).0 as f64;
                            let near = smoothstep(30_000.0, 4_000.0, away);
                            h = lerp(h, level + 6.0 + away * 0.008 + (hills + 0.35).max(0.0) * tall * smoothstep(0.0, 11_000.0, away), near);
                            let home = 1.0 - smoothstep(20_000.0, 34_000.0, p.length());
                            if home > 0.0 {
                                h = lerp(h, home_ground(p, level, away, seed), home);
                            }
                        }
                        h + ridge
                    }
                };
                let sea = h <= 0.0;
                Cell {
                    h: if river && h > 0.0 { fine.level[i].max(0.0) } else { h as f32 },
                    soft: lerp((0.55 + 0.9 * site::cell_random(i, seed)) as f64, 0.02, hard) as f32,
                    steep: lerp(0.75 + 0.35 * at(w, 9000.0, seed + 102), 3.6, hard) as f32,
                    lift: (1.2 + 19.0 * hilly(w, seed) + 38.0 * relief) as f32 * (1.0 - hard as f32) * quiet as f32,
                    fixed: sea || river || rim(i, n),
                }
            })
            .collect();
        height = cells.iter().map(|c| c.h).collect();
        let fixed: Vec<bool> = cells.iter().map(|c| c.fixed).collect();
        let softness: Vec<f32> = cells.iter().map(|c| c.soft).collect();
        let steepest: Vec<f32> = cells.iter().map(|c| c.steep).collect();
        let uplift: Vec<f32> = cells.iter().map(|c| c.lift).collect();
        let mesh = SquareMesh { n, cell };
        let rock = Rock { softness: &softness, steepest: &steepest, uplift: &uplift };
        erosion::run(&mesh, &mut height, &fixed, &rock, &Work { steps, strength: 27.0, pace }, Some(&|i| 0.03 * softness[i].min(1.0)));
    }
    height
}

/// Where the bay of cove.rs lies, which has drawn its own shore to fit the coast on both sides.
pub const BAY: DVec2 = DVec2::new(-62_000.0, 139_000.0);

/// Land and sea part on the first and coarsest grid, so shores follow its squares, 3 km wide, and a small lake keeps
/// four straight sides. Bends and rounds them, but leaves the mouths of rivers where they are.
fn bend_shores(height: &mut Vec<f32>, local: &Local, rivers: &[Vec<Bank>], seed: u32) {
    let (n, cell) = (COUNTRY_N, COUNTRY_CELL);
    let old = Square::new(n, cell, height.clone(), 3);
    let land = Square::new(n, cell, height.iter().map(|h| (*h > 0.0) as u32 as f32).collect(), 5);
    let river = RiverField::new(rivers, n, cell, 6_000.0);
    height.par_iter_mut().enumerate().for_each(|(i, h)| {
        let p = centre(i, n, cell);
        let share = land.sample(p.x, p.y, 4).0 as f64;
        let by_shore = smoothstep(0.02, 0.35, 4.0 * share * (1.0 - share));
        let own = by_shore * smoothstep(1_500.0, 5_000.0, (river.side[i].abs() - river.half[i]) as f64) * smoothstep(9_500.0, 15_000.0, p.distance(BAY));
        if own > 0.0 {
            let w = local.to_dir(p.x, p.y) * super::PLANET_RADIUS;
            let bend = |k: u32| 1_900.0 * at(w, 9_500.0, seed + 180 + k) + 800.0 * at(w, 3_900.0, seed + 182 + k) + 350.0 * at(w, 1_700.0, seed + 184 + k);
            let q = p + own * DVec2::new(bend(0), bend(1));
            let (sharp, round) = (old.sample(q.x, q.y, 0).0, old.sample(q.x, q.y, 2).0);
            *h = lerp(sharp as f64, round as f64, 0.7 * own) as f32;
        }
    });
}

fn valley(country: &Square, rivers: &[Vec<Bank>], seed: u32) -> Vec<f32> {
    let mut height: Vec<f32> = Vec::new();
    for &(down, steps, pace) in VALLEY {
        let n = VALLEY_N / down;
        let cell = VALLEY_CELL * down as f64;
        let river = RiverField::new(rivers, n, cell, 9000.0);
        let coarse = (!height.is_empty()).then(|| double(&height, n / 2));
        let cells: Vec<[f32; 4]> = (0..n * n)
            .into_par_iter()
            .map(|i| {
                let p = centre(i, n, cell);
                let q = DVec3::new(p.x, p.y, 0.0);
                let (ridge, hard) = site::ridge(p, seed);
                let away = (river.side[i].abs() - river.half[i]).max(0.0) as f64;
                let edge = country.half().min(n as f64 * cell * 0.5);
                let inner = smoothstep(1.0, 0.8, p.x.abs().max(p.y.abs()) / edge);
                let bump = at(q, cell * 2.7, seed + 110 + down as u32);
                let h = match &coarse {
                    Some(c) => {
                        // Bring the cliffs back to full sharpness at each finer grid.
                        let sharp = home_ground(p, FLOOR, away, seed) + ridge;
                        let c = c[i] as f64;
                        lerp(c, sharp.min(c + 450.0).max(c - 90.0), hard * 0.92) + bump * cell * lerp(0.022, 0.05, hard)
                    }
                    None => {
                        let (h, ..) = country.sample(p.x, p.y, 0);
                        let own = home_ground(p, FLOOR, away, seed) + ridge;
                        let own_weight = smoothstep(12.0, 90.0, ridge);
                        lerp(h as f64, own, own_weight) + bump * cell * 0.05 * inner
                    }
                };
                let soft = 0.5 + site::cell_random(i, seed + 1) as f64;
                let steep = 0.62 + 0.2 * at(q, 1500.0, seed + 111);
                [
                    h as f32,
                    lerp(soft, 0.045, hard.powf(0.5)) as f32,
                    lerp(steep, 14.0, hard * hard) as f32,
                    if away < (river.half[i] as f64 * 2.5).min(55.0).max(cell * 0.7) { 1.0 } else { 0.0 },
                ]
            })
            .collect();
        height = cells.iter().enumerate().map(|(i, c)| if c[3] > 0.0 { river.level[i] + if river.side[i].abs() > river.half[i] { 2.0 } else { 0.0 } } else { c[0] }).collect();
        let fixed: Vec<bool> = cells.iter().enumerate().map(|(i, c)| c[3] > 0.0 || rim(i, n)).collect();
        let softness: Vec<f32> = cells.iter().map(|c| c[1]).collect();
        let steepest: Vec<f32> = cells.iter().map(|c| c[2]).collect();
        let uplift = vec![0.0; n * n];
        let mesh = SquareMesh { n, cell };
        let rock = Rock { softness: &softness, steepest: &steepest, uplift: &uplift };
        erosion::run(&mesh, &mut height, &fixed, &rock, &Work { steps, strength: 9.0, pace }, Some(&|i| 0.10 * softness[i].min(1.0)));
        // Water steps from cell to cell. On a cliff those steps show as scales, so even them out.
        for _ in 0..3 {
            erosion::creep(&mesh, &mut height, &fixed, |i| if softness[i] < 0.3 { 0.19 } else { 0.0 });
        }
    }
    height
}

/// Hardness of the rock in the valley, 0 soil to 1 cliff.
fn hardness(seed: u32) -> Vec<f32> {
    (0..VALLEY_N * VALLEY_N).into_par_iter().map(|i| site::ridge(centre(i, VALLEY_N, VALLEY_CELL), seed).1 as f32).collect()
}

/// Ground kept wet by streams, 0 to 1: a belt along every one, wider where more land drains into it.
/// Streams start where `spring` square kilometres have gathered. Each cell away from one loses `drying`.
fn damp(height: &[f32], n: usize, cell: f64, spring: f32, drying: f32) -> Vec<f32> {
    let mesh = SquareMesh { n, cell };
    let fixed: Vec<bool> = (0..n * n).map(|i| height[i] <= 0.0 || rim(i, n)).collect();
    let area = erosion::flow(&mesh, height, &fixed).area;
    let mut wet: Vec<f32> = area.par_iter().map(|a| (0.55 + 0.32 * (a * 1e-6 / spring).log10()).clamp(0.0, 1.3) * smooth_start(a * 1e-6 / spring)).collect();
    for _ in 0..6 {
        wet = (0..n * n)
            .into_par_iter()
            .map(|i| {
                let around = mesh.neighbours(i);
                let reach = |k: usize, lost: f32| if around[k] == erosion::NONE { 0.0 } else { wet[around[k] as usize] - lost };
                (0..8).fold(wet[i], |w, k| w.max(reach(k, if k < 4 { drying } else { drying * 1.41 })))
            })
            .collect();
    }
    wet.iter_mut().for_each(|w| *w = w.min(1.0));
    wet
}

/// How dry the air over a place is, around 0. The same everywhere the grids do not reach.
pub fn climate(p: DVec3, seed: u32) -> f64 {
    0.10 + fbm(p, 46_000.0, 3, 0.55, seed + 170) + 1.2 * fbm(p, 1.3e6, 3, 0.5, seed + 173)
}

/// Dryness around home: broad belts, driest on high ground, never beside a stream. The air changes slowly from place to place,
/// so it is worked out for every `skip`th cell only.
#[allow(clippy::too_many_arguments)]
fn dryness(height: &[f32], n: usize, cell: f64, damp: Square, wave: f64, skip: usize, country: &Square, local: &Local, seed: u32) -> Vec<f32> {
    let (few, wide) = (n / skip, cell * skip as f64);
    let air: Vec<[f32; 3]> = (0..few * few)
        .into_par_iter()
        .map(|i| {
            let c = centre(i, few, wide);
            let p = local.to_dir(c.x, c.y) * super::PLANET_RADIUS;
            let (a, b) = simplex(p / wave, seed + 171);
            let dry = 0.10 + fbm(p, 46_000.0, 5, 0.55, seed + 170) + 0.75 * at(p, 190_000.0, seed + 169);
            [dry as f32, a, b.x.clamp(-2.0, 2.0)]
        })
        .collect();
    let [air, a, b] = [0, 1, 2].map(|k| Square::new(few, wide, air.iter().map(|v| v[k]).collect(), 1));
    (0..n * n)
        .into_par_iter()
        .map(|i| {
            let c = centre(i, n, cell);
            let of = |s: &Square| s.sample(c.x, c.y, 0).0 as f64;
            // Water on flat ground runs straight from cell to cell. Bend that.
            let wet = damp.sample(c.x + wave * 0.09 * of(&a), c.y + wave * 0.05 * of(&b), 0).0 as f64;
            let above = (height[i] - country.sample(c.x, c.y, 4).0) as f64;
            (of(&air) + (above / 260.0).clamp(-0.6, 0.6) - 1.3 * wet) as f32
        })
        .collect()
}

fn smooth_start(gathered: f32) -> f32 {
    smoothstep(0.4, 1.2, gathered as f64) as f32
}

/// Every grid, finest detail in place, ready to keep on disk.
pub struct Grids {
    pub globe: Vec<f32>,
    pub relief: Vec<f32>,
    pub rain: Vec<f32>,
    pub country: Vec<f32>,
    pub valley: Vec<f32>,
    pub country_dry: Vec<f32>,
    pub valley_dry: Vec<f32>,
    pub hard: Vec<f32>,
    pub range: Vec<f32>,
    /// Its lakes, four numbers each: where, level, reach. Unused ones reach nowhere. Last the pass: where, and the way to look.
    pub tarns: Vec<f32>,
}

/// Grows all grids at once. Each finer place starts as soon as its surroundings are half done.
pub fn grow(plan: &Plan, local: &Local, rivers: &[Vec<Bank>], seed: u32) -> Grids {
    let draft = Draft::new(plan);
    let relief = draft.relief();
    let (heights, steepness) = (draft.heights(), Cube::new(globe::RELIEF_N, &relief, 1));
    let ground = Ground { globe: &heights, relief: &steepness, local, rivers, seed };
    let ((mut globe, rain), (mut country, valley)) = rayon::join(
        || rayon::join(|| draft.finish(plan), || draft.rain(plan)),
        || {
            let half = country(&ground, Vec::new(), COUNTRY_DRAFT);
            let around = Square::new(COUNTRY_N / 2, COUNTRY_CELL * 2.0, half.clone(), 1);
            rayon::join(|| country(&ground, half, COUNTRY_FINISH), || valley(&around, rivers, seed))
        },
    );

    bend_shores(&mut country, local, rivers, seed);

    // Coarser grids take their heights from finer ones, so every distance shows the same place.
    let fine = Square::new(VALLEY_N, VALLEY_CELL, valley.clone(), 5);
    let own = Square::new(COUNTRY_N, COUNTRY_CELL, country.clone(), 1);
    country.par_iter_mut().enumerate().for_each(|(i, h)| {
        let p = centre(i, COUNTRY_N, COUNTRY_CELL);
        let w = weight(fine.half(), p.x, p.y);
        if w > 0.0 {
            *h = lerp(own.sample(p.x, p.y, 0).0 as f64, fine.sample(p.x, p.y, 4).0 as f64, w) as f32;
        }
    });
    let (range, lakes, pass) = peaks::raise(&mut country, COUNTRY_N, COUNTRY_CELL, local, rivers, seed);
    let mut tarns: Vec<f32> = lakes.iter().flat_map(|t| [t.at.x as f32, t.at.y as f32, t.level as f32, t.reach as f32]).collect();
    tarns.resize(4 * peaks::TARNS, 0.0);
    tarns.extend([pass.at.x, pass.at.y, 1_000.0 * pass.look.x, 1_000.0 * pass.look.y].map(|v| v as f32));
    let fine = Square::new(peaks::RANGE_N, peaks::RANGE_CELL, range.clone(), 4);
    let own = Square::new(COUNTRY_N, COUNTRY_CELL, country.clone(), 1);
    country.par_iter_mut().enumerate().for_each(|(i, h)| {
        let p = centre(i, COUNTRY_N, COUNTRY_CELL) - peaks::RANGE_MIDDLE;
        let w = weight(fine.half(), p.x, p.y);
        if w > 0.0 {
            let c = p + peaks::RANGE_MIDDLE;
            *h = lerp(own.sample(c.x, c.y, 0).0 as f64, fine.sample(p.x, p.y, 3).0 as f64, w) as f32;
        }
    });
    let fine = Square::new(COUNTRY_N, COUNTRY_CELL, country.clone(), 6);
    globe::adopt(&mut globe, local, |x, y| (weight(fine.half(), x, y), fine.sample(x, y, 5).0));
    let dry = |height: &[f32], n, cell, wet: Vec<f32>, wave, skip| dryness(height, n, cell, Square::new(n, cell, wet, 1), wave, skip, &fine, local, seed);
    let (country_dry, valley_dry) = rayon::join(
        || dry(&country, COUNTRY_N, COUNTRY_CELL, damp(&country, COUNTRY_N, COUNTRY_CELL, 5.0, 0.34), 7_000.0, 2),
        || dry(&valley, VALLEY_N, VALLEY_CELL, damp(&valley, VALLEY_N, VALLEY_CELL, 0.35, 0.15), 900.0, 8),
    );
    Grids { globe, relief, rain, country, valley, country_dry, valley_dry, hard: hardness(seed), range, tarns }
}

impl Grids {
    /// How they lie one after another, and how exactly each is kept.
    pub const LAYERS: [Layer; 10] = [
        Layer { width: globe::N, rows: 6 * globe::N, step: 0.5 },
        Layer { width: globe::RELIEF_N, rows: 6 * globe::RELIEF_N, step: 1.0 / 512.0 },
        Layer { width: globe::CLIMATE_N, rows: 6 * globe::CLIMATE_N, step: 1.0 / 512.0 },
        Layer { width: COUNTRY_N, rows: COUNTRY_N, step: 0.125 },
        Layer { width: VALLEY_N, rows: VALLEY_N, step: 1.0 / 64.0 },
        Layer { width: COUNTRY_N, rows: COUNTRY_N, step: 1.0 / 128.0 },
        Layer { width: VALLEY_N, rows: VALLEY_N, step: 1.0 / 128.0 },
        Layer { width: VALLEY_N, rows: VALLEY_N, step: 1.0 / 256.0 },
        Layer { width: peaks::RANGE_N, rows: peaks::RANGE_N, step: 1.0 / 16.0 },
        Layer { width: 4, rows: peaks::TARNS + 1, step: 1.0 / 16.0 },
    ];

    pub fn join(self) -> Vec<f32> {
        [self.globe, self.relief, self.rain, self.country, self.valley, self.country_dry, self.valley_dry, self.hard, self.range, self.tarns].concat()
    }

    pub fn split(mut all: Vec<f32>) -> Self {
        let mut take = |n: usize| all.split_off(all.len() - n);
        let tarns = take(4 * (peaks::TARNS + 1));
        let range = take(peaks::RANGE_N * peaks::RANGE_N);
        let hard = take(VALLEY_N * VALLEY_N);
        let valley_dry = take(VALLEY_N * VALLEY_N);
        let country_dry = take(COUNTRY_N * COUNTRY_N);
        let valley = take(VALLEY_N * VALLEY_N);
        let country = take(COUNTRY_N * COUNTRY_N);
        let rain = take(6 * globe::CLIMATE_N * globe::CLIMATE_N);
        let relief = take(6 * globe::RELIEF_N * globe::RELIEF_N);
        Self { globe: all, relief, rain, country, valley, country_dry, valley_dry, hard, range, tarns }
    }
}

/// 1 inside a grid, fading to 0 at its rim.
#[inline]
pub fn weight(half: f64, x: f64, y: f64) -> f64 {
    smoothstep(1.0, 0.86, x.abs().max(y.abs()) / half)
}
