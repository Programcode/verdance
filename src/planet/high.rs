//! What the high ranges have that is too small for their grid: gullies, wind-packed snow, rocks in it, and the shore to land on.

use super::grid::Square;
use super::noise::{hash, smoothstep};
use super::peaks::{Tarn, at_flat};
use glam::DVec2;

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

/// Where to land by a mountain lake, in metres from the middle of the range.
pub struct Haven {
    pub landing: DVec2,
    /// Crest of the wall across the water.
    pub wall: DVec2,
    /// Of the lake.
    pub level: f64,
}

/// The lake with the greatest wall over it, seen across the water with the morning sun behind.
pub fn haven(tarns: &[Tarn], range: &Square, seed: u32) -> Haven {
    let height = |p: DVec2| range.sample(p.x, p.y, 0).0 as f64;
    let sun = DVec2::from_angle(0.31);
    let mut best = (f64::MIN, Haven { landing: DVec2::ZERO, wall: DVec2::Y, level: 0.0 });
    for t in tarns {
        let lit = (4..160).all(|k| height(t.at + sun * k as f64 * 64.0) < t.level + k as f64 * 64.0 * 0.25);
        if !lit {
            continue;
        }
        for k in 0..24 {
            let way = DVec2::from_angle(k as f64 * std::f64::consts::TAU / 24.0);
            let shore = (0..400).map(|m| t.at - way * m as f64 * 2.0).find(|p| t.off(*p, seed) > 1.0).unwrap_or(t.at);
            let landing = shore - way * 26.0;
            // The highest point of the skyline ahead.
            let (rise, wall) = (6..50).map(|m| landing + way * m as f64 * 64.0).map(|p| ((height(p) - t.level) / p.distance(landing), p)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            // The way in lies behind, and should be low and open.
            let behind = (1..40).map(|m| (height(landing - way * m as f64 * 64.0) - t.level) / (m as f64 * 64.0 + 60.0)).fold(0.0, f64::max);
            // How much of the wall the sun reaches.
            let bright = (0..15)
                .filter(|i| {
                    let along = DVec2::from_angle(((i % 3) as f64 - 1.0) * 0.3).rotate(way);
                    let p = landing + along * wall.distance(landing) * (0.55 + 0.1 * (i / 3) as f64);
                    let (h, a, b) = range.sample(p.x, p.y, 0);
                    let faces = 0.26 - DVec2::new(a as f64, b as f64).dot(sun);
                    faces > 0.25 && (2..100).all(|k| height(p + sun * k as f64 * 64.0) < h as f64 + k as f64 * 64.0 * 0.26)
                })
                .count() as f64
                / 15.0;
            // A wall that fills the view is high enough. Open country behind lets the lander in.
            let score = rise.min(0.35) + t.level / 8_000.0 - 4.0 * behind + 1.3 * bright;
            if score > best.0 {
                best = (score, Haven { landing, wall, level: t.level });
            }
        }
    }
    best.1
}

/// The way the wind blows over the high snow.
fn wind() -> DVec2 {
    DVec2::from_angle(-0.45)
}

/// Snow packed by the wind: long low drifts that rise gently and end in one sharp edge. Metres.
pub fn drifts(p: DVec2, min_wavelength: f64, seed: u32) -> f64 {
    let wind = wind();
    // Longer across the wind than along it.
    let q = DVec2::new(p.dot(wind), wind.perp_dot(p) * 0.3);
    let mut height = 0.0;
    for (k, (long, tall)) in [(12.0, 0.36), (3.3, 0.085)].into_iter().enumerate() {
        let seen = (long * 0.3 / min_wavelength.max(1e-9) - 1.0).clamp(0.0, 1.0);
        if seen == 0.0 {
            break;
        }
        let k = seed + 300 + 4 * k as u32;
        let t = q.x / long + 0.45 * at_flat(q, long * 2.3, k) + 0.9 * at_flat(q, long * 6.5, k + 1);
        let f = t - t.floor();
        let edge = if f < 0.86 { (f / 0.86).powf(1.5) } else { 1.0 - smoothstep(0.86, 1.0, f) };
        height += tall * seen * edge * smoothstep(-0.35, 0.45, at_flat(q, long * 3.7, k + 2));
    }
    height
}

/// Rocks standing out of the snow, each with a drift in its lee. Returns metres of height, and 1 on bare rock.
pub fn stones(p: DVec2, min_wavelength: f64, seed: u32) -> (f64, f64) {
    let wind = wind();
    let (mut top, mut bare) = (0.0f64, 0.0);
    for (k, (cell, chance)) in [(19.0, 0.34), (6.5, 0.26)].into_iter().enumerate() {
        let seen = (cell * 0.12 / min_wavelength.max(1e-9) - 1.0).clamp(0.0, 1.0);
        if seen == 0.0 {
            break;
        }
        // They lie in loose groups. Rocks and their drifts reach at most half a cell, so only the four nearest matter.
        let chance = chance * smoothstep(-0.3, 0.4, at_flat(p, 95.0, seed + 310));
        let c = (p / cell - 0.5).floor();
        for o in [DVec2::ZERO, DVec2::X, DVec2::Y, DVec2::ONE] {
            let own = c + o;
            let h = hash(own.x as i32, own.y as i32, k as i32, seed + 311);
            let u = |k: u32| super::reroll(h, k);
            if u(0) as f64 > chance {
                continue;
            }
            let r = cell * (0.045 + 0.085 * (u(1) * u(2)) as f64);
            let jitter = cell * 0.5 - 3.6 * r;
            let middle = (own + 0.5) * cell + DVec2::new(2.0 * u(3) as f64 - 1.0, 2.0 * u(4) as f64 - 1.0) * jitter;
            let off = (p - middle) / r;
            let (along, across) = (off.dot(wind), wind.perp_dot(off));
            if off.length_squared() < 1.0 {
                let turn = DVec2::from_angle(u(5) as f64 * std::f64::consts::TAU);
                let q = turn.rotate(off).as_vec2();
                let rock = 1.75 * r * super::facets(q.x, q.y, u) as f64 * seen;
                if rock > top {
                    (top, bare) = (rock, smoothstep(0.05, 0.25, rock / r));
                }
            }
            let narrow = 1.0 - 0.2 * along;
            if along > -0.4 && along < 3.5 && across.abs() < narrow {
                let side = 1.0 - (across / narrow).powi(2);
                let drift = 0.42 * r * side * smoothstep(-0.4, 0.7, along) * smoothstep(3.5, 0.7, along) * seen;
                if drift > top {
                    (top, bare) = (drift, 0.0);
                }
            }
        }
    }
    (top, bare)
}
