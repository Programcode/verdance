//! Two nested height grids around the landmark: the country as seen from orbit, and the valley as seen on approach.

use super::cache::Cache;
use super::erosion::{self, Rock, SquareMesh};
use super::globe::Globe;
use super::grid::{Square, double};
use super::noise::{at, fbm, lerp, smoothstep};
use super::site::{self, Bank, FLOOR, Local, RiverField};
use glam::{DVec2, DVec3};
use rayon::prelude::*;

pub const COUNTRY_N: usize = 2048;
pub const COUNTRY_CELL: f64 = 250.0;
pub const VALLEY_N: usize = 2048;
pub const VALLEY_CELL: f64 = 28.0;

pub struct Patch {
    pub height: Square,
    /// Hardness of the rock, 0 soil to 1 cliff.
    pub hard: Square,
    pub side: Square,
    pub level: Square,
    pub half: Square,
}

impl Patch {
    fn new(n: usize, cell: f64, height: Vec<f32>, hard: Vec<f32>, line: &[Bank]) -> Self {
        let r = RiverField::new(line, n, cell, site::REACH);
        let one = |d| Square::new(n, cell, d, 1);
        Self { height: Square::new(n, cell, height, 6), hard: one(hard), side: one(r.side), level: one(r.level), half: one(r.half) }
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
    let rise = 1.0 - (-away / 2500.0).exp();
    level + 5.0 + (swell + 55.0 + outside * 420.0 * hills.max(0.0)) * rise + away * 0.004
}

fn country(globe: &Globe, local: &Local, line: &[Bank], seed: u32) -> Vec<f32> {
    let mut height: Vec<f32> = Vec::new();
    // A wide view of the river, so the land around it leans towards it.
    let (wn, wcell) = (256, 2000.0);
    let wide = RiverField::new(line, wn, wcell, 40_000.0);
    let (wide_side, wide_level) = (Square::new(wn, wcell, wide.side.iter().map(|s| s.abs()).collect(), 1), Square::new(wn, wcell, wide.level, 1));
    for (down, steps) in [(4usize, 26), (2, 9), (1, 5)] {
        let n = COUNTRY_N / down;
        let cell = COUNTRY_CELL * down as f64;
        let fine = RiverField::new(line, n, cell, site::REACH);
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
                let river = fine.side[i].abs() < (fine.half[i]).max(0.55 * cell as f32);
                let h = match &coarse {
                    Some(c) => c[i] as f64 + at(w, cell * 2.6, seed + 100 + down as u32) * (0.8 + 24.0 * relief) * cell / 250.0,
                    None => {
                        let base = globe.height.sample(dir, 0) as f64;
                        let hills = fbm(w, 26_000.0, 6, 0.55, seed + 101);
                        let mut h = base + hills * (28.0 + 620.0 * relief) * smoothstep(-300.0, 60.0, base).max(0.15);
                        if h > 0.0 {
                            let away = wide_side.sample(p.x, p.y, 0).0 as f64;
                            let level = wide_level.sample(p.x, p.y, 0).0 as f64;
                            let near = smoothstep(32_000.0, 6_000.0, away);
                            h = lerp(h, level + 6.0 + away * 0.008 + hills.max(-0.3) * (25.0 + 500.0 * relief) * smoothstep(0.0, 9000.0, away), near);
                            let home = 1.0 - smoothstep(20_000.0, 34_000.0, p.length());
                            if home > 0.0 {
                                h = lerp(h, home_ground(p, level, away, seed), home);
                            }
                        }
                        h + ridge
                    }
                };
                let sea = globe.height.sample(dir, 0) as f64 + fbm(w, 26_000.0, 6, 0.55, seed + 101) * 28.0 <= 0.0 && h <= 0.0;
                let h = if sea { h } else { h.max(1.0) };
                Cell {
                    h: if river && h > 0.0 { fine.level[i].max(0.0) } else { h as f32 },
                    soft: lerp((0.55 + 0.9 * site::cell_random(i, seed)) as f64, 0.02, hard) as f32,
                    steep: lerp(0.75 + 0.35 * at(w, 9000.0, seed + 102), 3.6, hard) as f32,
                    lift: (0.25 + 5.0 * relief) as f32 * (1.0 - hard as f32),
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
            erosion::step(&mesh, &mut height, &fixed, &Rock { softness: &softness, steepest: &steepest, uplift: &uplift }, 16.0);
            erosion::creep(&mesh, &mut height, &fixed, |i| 0.03 * softness[i].min(1.0));
        }
    }
    height
}

fn valley(country: &Patch, line: &[Bank], seed: u32) -> Vec<f32> {
    let mut height: Vec<f32> = Vec::new();
    for (down, steps) in [(4usize, 14), (2, 8), (1, 5)] {
        let n = VALLEY_N / down;
        let cell = VALLEY_CELL * down as f64;
        let river = RiverField::new(line, n, cell, 9000.0);
        let coarse = (!height.is_empty()).then(|| double(&height, n / 2));
        let cells: Vec<[f32; 4]> = (0..n * n)
            .into_par_iter()
            .map(|i| {
                let p = centre(i, n, cell);
                let q = DVec3::new(p.x, p.y, 0.0);
                let (ridge, hard) = site::ridge(p, seed);
                let away = river.side[i].abs() as f64;
                let edge = country.height.half().min(n as f64 * cell * 0.5);
                let inner = smoothstep(1.0, 0.8, p.x.abs().max(p.y.abs()) / edge);
                let bump = at(q, cell * 2.7, seed + 110 + down as u32);
                let h = match &coarse {
                    Some(c) => {
                        // Bring the cliffs back to full sharpness at each finer grid.
                        let sharp = home_ground(p, FLOOR, away, seed) + ridge;
                        let c = c[i] as f64;
                        lerp(c, sharp.min(c + 90.0).max(c - 90.0), hard * 0.7) + bump * cell * lerp(0.022, 0.16, hard)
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
                    lerp(steep, 5.0, hard * hard) as f32,
                    if away < (river.half[i] as f64 + 55.0).max(cell * 0.7) { 1.0 } else { 0.0 },
                ]
            })
            .collect();
        height = cells.iter().enumerate().map(|(i, c)| if c[3] > 0.0 { river.level[i] + 2.0 } else { c[0] }).collect();
        let fixed: Vec<bool> = cells.iter().enumerate().map(|(i, c)| c[3] > 0.0 || rim(i, n)).collect();
        let softness: Vec<f32> = cells.iter().map(|c| c[1]).collect();
        let steepest: Vec<f32> = cells.iter().map(|c| c[2]).collect();
        let uplift = vec![0.0; n * n];
        let mesh = SquareMesh { n, cell };
        for _ in 0..steps {
            erosion::step(&mesh, &mut height, &fixed, &Rock { softness: &softness, steepest: &steepest, uplift: &uplift }, 9.0);
            erosion::creep(&mesh, &mut height, &fixed, |i| 0.10 * softness[i].min(1.0));
        }
    }
    height
}

fn hardness(n: usize, cell: f64, seed: u32) -> Vec<f32> {
    (0..n * n).into_par_iter().map(|i| site::ridge(centre(i, n, cell), seed).1 as f32).collect()
}

/// Builds both grids and makes the coarser ones agree with the finer ones inside them.
pub fn build(globe: &mut Globe, local: &Local, line: &[Bank], seed: u32, cache: &Cache) -> (Patch, Patch) {
    let country_height = cache.get("country", COUNTRY_N * COUNTRY_N, || country(globe, local, line, seed));
    let mut country = Patch::new(COUNTRY_N, COUNTRY_CELL, country_height, hardness(COUNTRY_N, COUNTRY_CELL, seed), line);
    let valley_height = cache.get("valley", VALLEY_N * VALLEY_N, || valley(&country, line, seed));
    let valley = Patch::new(VALLEY_N, VALLEY_CELL, valley_height, hardness(VALLEY_N, VALLEY_CELL, seed), line);

    let mut data = std::mem::take(&mut country.height.levels[0]);
    let own = Square::new(COUNTRY_N, COUNTRY_CELL, data.clone(), 1);
    data.par_iter_mut().enumerate().for_each(|(i, h)| {
        let p = centre(i, COUNTRY_N, COUNTRY_CELL);
        let w = valley.weight(p.x, p.y);
        if w > 0.0 {
            *h = lerp(own.sample(p.x, p.y, 0).0 as f64, valley.height.sample(p.x, p.y, 3).0 as f64, w) as f32;
        }
    });
    country.height = Square::new(COUNTRY_N, COUNTRY_CELL, data, 6);
    globe.adopt(local, |x, y| (country.weight(x, y), country.height.sample(x, y, 5).0));
    (country, valley)
}
