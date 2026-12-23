//! Two nested height grids around the landmark: the country as seen from orbit, and the valley as seen on approach.

use super::cache::Cache;
use super::erosion::{self, Rock, SquareMesh};
use super::globe::{self, Globe};
use super::grid::{Square, double};
use super::noise::{at, fbm, lerp, smoothstep};
use super::local::Local;
use super::site::{self, Bank, FLOOR, RiverField};
use glam::{DVec2, DVec3};
use rayon::prelude::*;

pub const COUNTRY_N: usize = 2048;
pub const COUNTRY_CELL: f64 = 400.0;
pub const VALLEY_N: usize = 2048;
pub const VALLEY_CELL: f64 = 28.0;

/// The code that decides each grid. A change to any of it makes a new grid instead of reusing a kept one.
const COUNTRY_CODE: &[&str] =
    &[globe::CODE[0], globe::CODE[1], globe::CODE[2], globe::CODE[3], globe::CODE[4], include_str!("region.rs"), include_str!("site.rs")];
const VALLEY_CODE: &[&str] = COUNTRY_CODE;

pub struct Patch {
    pub height: Square,
    /// Hardness of the rock, 0 soil to 1 cliff.
    pub hard: Square,
    pub side: Square,
    /// Metres to the nearest shore, negative in the water. Safe to blend where the nearest bend changes.
    pub shore: Square,
    pub level: Square,
    pub half: Square,
}

impl Patch {
    fn new(n: usize, cell: f64, height: Vec<f32>, hard: Vec<f32>, rivers: &[Vec<Bank>]) -> Self {
        let r = RiverField::new(rivers, n, cell, site::REACH);
        let one = |d| Square::new(n, cell, d, 1);
        Self { height: Square::new(n, cell, height, 6), hard: one(hard), shore: one(r.side.iter().zip(&r.half).map(|(s, h)| s.abs() - h).collect()), side: one(r.side), level: one(r.level), half: one(r.half) }
    }

    /// 1 inside, fading to 0 at the rim.
    #[inline]
    pub fn weight(&self, x: f64, y: f64) -> f64 {
        smoothstep(1.0, 0.86, x.abs().max(y.abs()) / self.height.half())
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
    let swell = 26.0 * (fbm(q, 2600.0, 4, 0.5, seed + 91) + 0.4);
    // Low ground between the clearing and the summit keeps the foot of the wall in sight.
    let view = smoothstep(3_400.0, 1_000.0, (p.x + 500.0).abs()) * smoothstep(3_000.0, 5_500.0, p.y);
    let rise = (1.0 - (-away / 2500.0).exp()) * (1.0 - 0.6 * view);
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

fn country(globe: &Globe, local: &Local, rivers: &[Vec<Bank>], seed: u32) -> Vec<f32> {
    let mut height: Vec<f32> = Vec::new();
    // A wide view of the river, so the land around it leans towards it.
    let (wn, wcell) = (512, 1600.0);
    let wide = RiverField::new(rivers, wn, wcell, 40_000.0);
    let (wide_side, wide_level) = (Square::new(wn, wcell, wide.side.iter().zip(&wide.half).map(|(s, h)| (s.abs() - h).max(0.0)).collect(), 1), Square::new(wn, wcell, wide.level, 1));
    for (down, steps) in [(4usize, 26), (2, 9), (1, 5)] {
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
                let relief = globe.relief.sample(dir, 0) as f64;
                let (ridge, hard) = site::ridge(p, seed);
                // The valley inside the curl is old and low. Lift there would bury the foot of the wall behind hills.
                let quiet = smoothstep(15_000.0, 32_000.0, p.length());
                let river = fine.side[i].abs() < (fine.half[i]).max(0.55 * cell as f32);
                let h = match &coarse {
                    Some(c) if c[i] <= 0.0 => c[i] as f64,
                    Some(c) => c[i] as f64 + at(w, cell * 2.6, seed + 100 + down as u32) * (3.0 + 7.0 * hilly(w, seed) + 26.0 * relief) * cell / 250.0 * smoothstep(0.0, 60.0, c[i] as f64).max(0.05),
                    None => {
                        let base = globe.height.sample(dir, 0) as f64;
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
        for _ in 0..steps {
            erosion::step(&mesh, &mut height, &fixed, &Rock { softness: &softness, steepest: &steepest, uplift: &uplift }, 27.0);
            erosion::creep(&mesh, &mut height, &fixed, |i| 0.03 * softness[i].min(1.0));
        }
    }
    height
}

fn valley(country: &Patch, rivers: &[Vec<Bank>], seed: u32) -> Vec<f32> {
    let mut height: Vec<f32> = Vec::new();
    for (down, steps) in [(4usize, 14), (2, 8), (1, 5)] {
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
                let edge = country.height.half().min(n as f64 * cell * 0.5);
                let inner = smoothstep(1.0, 0.8, p.x.abs().max(p.y.abs()) / edge);
                let bump = at(q, cell * 2.7, seed + 110 + down as u32);
                let h = match &coarse {
                    Some(c) => {
                        // Bring the cliffs back to full sharpness at each finer grid.
                        let sharp = home_ground(p, FLOOR, away, seed) + ridge;
                        let c = c[i] as f64;
                        lerp(c, sharp.min(c + 450.0).max(c - 90.0), hard * 0.7) + bump * cell * lerp(0.022, 0.05, hard)
                    }
                    None => {
                        let (h, ..) = country.height.sample(p.x, p.y, 0);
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
                    if away < 55.0f64.max(cell * 0.7) { 1.0 } else { 0.0 },
                ]
            })
            .collect();
        height = cells.iter().enumerate().map(|(i, c)| if c[3] > 0.0 { river.level[i] + if river.side[i].abs() > river.half[i] { 2.0 } else { 0.0 } } else { c[0] }).collect();
        let fixed: Vec<bool> = cells.iter().enumerate().map(|(i, c)| c[3] > 0.0 || rim(i, n)).collect();
        let softness: Vec<f32> = cells.iter().map(|c| c[1]).collect();
        let steepest: Vec<f32> = cells.iter().map(|c| c[2]).collect();
        let uplift = vec![0.0; n * n];
        let mesh = SquareMesh { n, cell };
        for _ in 0..steps {
            erosion::step(&mesh, &mut height, &fixed, &Rock { softness: &softness, steepest: &steepest, uplift: &uplift }, 9.0);
            erosion::creep(&mesh, &mut height, &fixed, |i| 0.10 * softness[i].min(1.0));
        }
        // Water steps from cell to cell. On a cliff those steps show as scales, so even them out.
        for _ in 0..3 {
            erosion::creep(&mesh, &mut height, &fixed, |i| if softness[i] < 0.3 { 0.19 } else { 0.0 });
        }
    }
    height
}

fn hardness(n: usize, cell: f64, seed: u32) -> Vec<f32> {
    (0..n * n).into_par_iter().map(|i| site::ridge(centre(i, n, cell), seed).1 as f32).collect()
}

/// Builds both grids and makes the coarser ones agree with the finer ones inside them.
pub fn build(globe: &mut Globe, local: &Local, rivers: &[Vec<Bank>], seed: u32, cache: &Cache) -> (Patch, Patch) {
    let country_height = cache.get("country", COUNTRY_CODE, COUNTRY_N * COUNTRY_N, || country(globe, local, rivers, seed));
    let mut country = Patch::new(COUNTRY_N, COUNTRY_CELL, country_height, hardness(COUNTRY_N, COUNTRY_CELL, seed), rivers);
    let valley_height = cache.get("valley", VALLEY_CODE, VALLEY_N * VALLEY_N, || valley(&country, rivers, seed));
    let valley = Patch::new(VALLEY_N, VALLEY_CELL, valley_height, hardness(VALLEY_N, VALLEY_CELL, seed), rivers);

    let mut data = std::mem::take(&mut country.height.levels[0]);
    let own = Square::new(COUNTRY_N, COUNTRY_CELL, data.clone(), 1);
    data.par_iter_mut().enumerate().for_each(|(i, h)| {
        let p = centre(i, COUNTRY_N, COUNTRY_CELL);
        let w = valley.weight(p.x, p.y);
        if w > 0.0 {
            *h = lerp(own.sample(p.x, p.y, 0).0 as f64, valley.height.sample(p.x, p.y, 4).0 as f64, w) as f32;
        }
    });
    country.height = Square::new(COUNTRY_N, COUNTRY_CELL, data, 6);
    globe.adopt(local, |x, y| (country.weight(x, y), country.height.sample(x, y, 5).0));
    (country, valley)
}
