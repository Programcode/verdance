//! What the high ranges have that is too small for their grid: gullies, wind-packed snow, rocks in it, and the shore to land on.

use super::erosion::{self, SquareMesh};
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

/// A brook in a high valley, with a meadow beside it near the tree line.
pub struct Brook {
    /// Where it runs, from its spring down, and the level of its water. Metres from the middle of the range.
    path: Vec<(DVec2, f64)>,
    low: DVec2,
    high: DVec2,
    pub meadow: DVec2,
}

/// Half the width of its water.
const BROOK: f64 = 2.6;
/// Metres to each side that it has levelled, and more by the meadow.
const FLAT: f64 = 55.0;

impl Brook {
    /// Finds the broadest valley floor that lies in the sun at the height where the trees end, and follows its water.
    pub fn new(range: &Square, seed: u32) -> Self {
        let at = |p: DVec2, level: usize| range.sample(p.x, p.y, level);
        let sun = DVec2::from_angle(0.31);
        let n = 180;
        let step = 0.66 * 2.0 * range.half() / n as f64;
        let mut best = (f64::MIN, DVec2::ZERO);
        for i in 0..n * n {
            let p = DVec2::new((i % n) as f64 - n as f64 * 0.5, (i / n) as f64 - n as f64 * 0.5) * step;
            let (h, a, b) = at(p, 1);
            let (h, lean) = (h as f64, a.hypot(b) as f64);
            if !(2_900.0..3_300.0).contains(&h) || lean > 0.16 {
                continue;
            }
            // Open on every side for a while, then walls.
            let around = |r: f64| (0..12).map(move |k| p + DVec2::from_angle(k as f64 * std::f64::consts::PI / 6.0) * r).map(|q| at(q, 0).0 as f64 - h);
            let flat = around(160.0).filter(|d| d.abs() < 18.0).count() as f64 / 12.0;
            let walls = around(1_400.0).map(|d| d.clamp(0.0, 700.0)).sum::<f64>() / 12.0 / 700.0;
            let lit = (3..120).all(|k| (at(p + sun * k as f64 * 64.0, 0).0 as f64) < h + 20.0 + k as f64 * 64.0 * 0.25);
            let score = 1.6 * flat + walls - 5.0 * lean + if lit { 3.0 } else { 0.0 } - (h - 3_050.0).abs() / 600.0;
            if score > best.0 {
                best = (score, p);
            }
        }
        let meadow = best.1;
        // Water on a small grid around it: down to the edge, and up to where little is left.
        let (n, cell) = (96usize, 64.0);
        let place = |i: usize| meadow + DVec2::new((i % n) as f64 - n as f64 * 0.5, (i / n) as f64 - n as f64 * 0.5) * cell;
        let height: Vec<f32> = (0..n * n).map(|i| at(place(i), 0).0).collect();
        let rim: Vec<bool> = (0..n * n).map(|i| i % n == 0 || i / n == 0 || i % n == n - 1 || i / n == n - 1).collect();
        let flow = erosion::flow(&SquareMesh { n, cell }, &height, &rim);
        // The largest stream close by.
        let middle = n / 2 * n + n / 2;
        let near = (0..n * n).filter(|&i| place(i).distance(meadow) < 200.0 && !rim[i]).max_by(|&a, &b| flow.area[a].total_cmp(&flow.area[b])).unwrap_or(middle);
        let mut cells = vec![near];
        while cells.len() < 30 {
            let here = cells[0];
            let from = (0..n * n).filter(|&i| i != here && flow.to[i] as usize == here && !rim[i]).max_by(|&a, &b| flow.area[a].total_cmp(&flow.area[b]));
            match from {
                Some(i) if flow.area[i] > 0.12e6 => cells.insert(0, i),
                _ => break,
            }
        }
        while cells.len() < 60 {
            let last = *cells.last().unwrap();
            let next = flow.to[last] as usize;
            if next == last || rim[next] {
                break;
            }
            cells.push(next);
        }
        // From corners to curves.
        let mut line: Vec<DVec2> = cells.iter().map(|&i| place(i)).collect();
        for _ in 0..4 {
            let mut round = vec![line[0]];
            round.extend(line.windows(2).flat_map(|w| [w[0].lerp(w[1], 0.25), w[0].lerp(w[1], 0.75)]));
            round.push(*line.last().unwrap());
            line = round;
        }
        let bent = |p: DVec2| p + DVec2::new(at_flat(p, 150.0, seed + 320), at_flat(p, 150.0, seed + 321)) * 17.0 + DVec2::new(at_flat(p, 46.0, seed + 322), at_flat(p, 46.0, seed + 323)) * 4.0;
        let mut path = Vec::new();
        let mut level = f64::MAX;
        for p in line.into_iter().map(bent) {
            level = level.min(at(p, 0).0 as f64 - 0.8);
            path.push((p, level));
        }
        let low = path.iter().fold(DVec2::MAX, |a, p| a.min(p.0)) - 160.0;
        let high = path.iter().fold(DVec2::MIN, |a, p| a.max(p.0)) + 160.0;
        // Stand a little off the water.
        let (i, _) = path.iter().enumerate().min_by(|a, b| a.1.0.distance(meadow).total_cmp(&b.1.0.distance(meadow))).unwrap();
        let along = (path[(i + 2).min(path.len() - 1)].0 - path[i.saturating_sub(2)].0).normalize_or(DVec2::X);
        let meadow = path[i].0 + along.perp() * 24.0;
        Self { path, low, high, meadow }
    }

    /// Metres from the edge of the water, its level there, and how much of the ground it has levelled.
    pub fn near(&self, p: DVec2) -> Option<(f64, f64, f64)> {
        if p.cmplt(self.low).any() || p.cmpgt(self.high).any() {
            return None;
        }
        const SKIP: usize = 12;
        let rough = (0..self.path.len()).step_by(SKIP).min_by(|&a, &b| self.path[a].0.distance_squared(p).total_cmp(&self.path[b].0.distance_squared(p)))?;
        if self.path[rough].0.distance(p) > 320.0 {
            return None;
        }
        let (from, to) = (rough.saturating_sub(5 * SKIP), (rough + 5 * SKIP).min(self.path.len() - 1));
        // Between two bends the ground passes from the level of one to that of the other.
        let (mut best, mut level, mut all) = (f64::MAX, 0.0, 0.0);
        for w in self.path[from..=to].windows(2) {
            let run = w[1].0 - w[0].0;
            let t = ((p - w[0].0).dot(run) / run.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let d = p.distance_squared(w[0].0 + run * t);
            best = best.min(d);
            let near = (d + 4.0).powi(-3) * run.length();
            level += near * (w[0].1 + (w[1].1 - w[0].1) * t);
            all += near;
        }
        let away = best.sqrt() - BROOK;
        let wide = FLAT + 60.0 * smoothstep(260.0, 90.0, p.distance(self.meadow));
        // It begins as a trickle and leaves the map where nobody sees it end.
        let ends = smoothstep(5.0, 60.0, p.distance(self.path[0].0)) * smoothstep(10.0, 90.0, p.distance(self.path[self.path.len() - 1].0));
        Some((away, level / all, smoothstep(wide, 0.35 * wide, away) * ends))
    }
}

/// The way the wind blows over the high snow.
pub fn wind() -> DVec2 {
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
