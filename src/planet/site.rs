//! The authored place: a curled, broken ridge, the river that escapes through it, and the clearing beside them.
//!
//! Local coordinates are metres on the plane touching the planet at the centre of the curl: x east, y north.

use super::noise::{at, hash, lerp, smoothstep, unit};
use glam::{DVec2, DVec3};
use rayon::prelude::*;

/// Height of the valley floor around the clearing.
pub const FLOOR: f64 = 386.0;

type Course = &'static [(f64, f64, f64, f64)];

/// Rivers as control points in kilometres, with the water level there in metres and half the width in metres.
/// Where the width swells, the river is a lake.
///
/// The first rises in the south-eastern mountains, turns inside the curl, leaves through the gap and fills a lake beyond it.
/// The second drains the northern mountains through a long lake that lies towards the morning sun.
const RIVERS: [Course; 6] = [
    &[
        (128.0, -168.0, 1180.0, 6.0),
        (104.0, -140.0, 890.0, 9.0),
        (78.0, -112.0, 690.0, 12.0),
        (60.0, -82.0, 560.0, 15.0),
        (37.0, -55.0, 474.0, 17.0),
        (20.0, -33.0, 430.0, 18.0),
        (7.5, -21.5, 407.0, 19.0),
        (1.5, -13.0, 396.0, 20.0),
        (-2.2, -6.4, 390.5, 21.0),
        (1.2, -1.2, 386.5, 21.0),
        (4.0, 1.4, 384.6, 22.0),
        (3.3, 4.6, 382.4, 22.0),
        (1.15, 5.62, 380.9, 25.0),
        // A still pool at the clearing: wide enough to hold the whole horn upside down.
        (0.45, 5.78, 380.5, 52.0),
        (-0.2, 5.8, 380.4, 47.0),
        (-0.95, 5.66, 380.0, 25.0),
        (-2.6, 5.1, 378.9, 24.0),
        (-5.4, 3.7, 376.8, 23.0),
        (-8.3, 5.2, 372.0, 19.0),
        (-12.4, 8.6, 357.0, 25.0),
        (-19.0, 13.5, 337.0, 40.0),
        (-24.0, 19.0, 330.0, 300.0),
        (-31.0, 27.5, 330.0, 2300.0),
        (-41.0, 36.0, 330.0, 3700.0),
        (-52.0, 43.0, 330.0, 2600.0),
        (-60.0, 52.0, 330.0, 900.0),
        (-65.0, 60.0, 329.0, 70.0),
        (-80.0, 76.0, 205.0, 95.0),
        (-104.0, 95.0, 92.0, 130.0),
        (-124.0, 122.0, 14.0, 210.0),
        (-140.0, 138.0, 0.0, 420.0),
        (-165.0, 160.0, -2.0, 600.0),
    ],
    &[
        (96.0, 96.0, 1250.0, 8.0),
        (84.0, 80.0, 760.0, 14.0),
        (72.0, 66.0, 420.0, 30.0),
        (66.0, 58.0, 352.0, 500.0),
        (56.0, 49.0, 352.0, 2700.0),
        (43.0, 42.0, 352.0, 3300.0),
        (31.0, 41.0, 352.0, 1900.0),
        (22.0, 47.0, 352.0, 600.0),
        (17.0, 56.0, 350.0, 50.0),
        (4.0, 78.0, 268.0, 60.0),
        (-18.0, 108.0, 160.0, 85.0),
        (-38.0, 146.0, 60.0, 130.0),
        (-62.0, 178.0, 4.0, 260.0),
        (-78.0, 205.0, -2.0, 500.0),
    ],
    // Brooks that rise under the wall and in its notches, and cut hollows across the valley floor.
    &[(1.9, 11.7, 468.0, 2.2), (2.3, 9.6, 436.0, 2.8), (1.5, 8.0, 408.0, 3.2), (2.5, 6.4, 389.0, 3.8), (2.35, 5.15, 381.8, 4.5)],
    &[(-4.7, 10.1, 452.0, 2.2), (-3.9, 8.5, 418.0, 2.8), (-4.7, 7.0, 394.0, 3.4), (-3.7, 5.7, 381.0, 4.0), (-3.3, 4.8, 378.4, 4.5)],
    &[(12.1, 3.1, 478.0, 2.0), (9.5, 1.5, 438.0, 2.8), (7.1, 2.3, 408.0, 3.4), (5.3, 1.1, 391.0, 4.0), (4.05, 1.5, 384.7, 4.5)],
    &[(-9.6, -2.4, 446.0, 2.0), (-6.9, -3.7, 420.0, 2.8), (-4.7, -2.9, 402.0, 3.4), (-2.3, -4.4, 391.5, 4.0), (-0.5, -3.9, 388.6, 4.5)],
];

#[derive(Clone, Copy)]
pub struct Bank {
    pub at: DVec2,
    pub level: f64,
    pub half: f64,
}

/// Every river as a fine chain of points. The first passes the clearing.
pub fn rivers(seed: u32) -> Vec<Vec<Bank>> {
    RIVERS.iter().enumerate().map(|(i, r)| river(r, seed + 7 * i as u32)).collect()
}

fn river(course: Course, seed: u32) -> Vec<Bank> {
    let point = |i: isize| {
        let i = i.clamp(0, course.len() as isize - 1) as usize;
        DVec2::new(course[i].0, course[i].1) * 1000.0
    };
    let mut line: Vec<Bank> = Vec::new();
    for i in 0..course.len() as isize - 1 {
        let (p0, p1, p2, p3) = (point(i - 1), point(i), point(i + 1), point(i + 2));
        let k = |a: DVec2, b: DVec2| (b - a).length().sqrt().max(1.0);
        let (t1, t2, t3) = (k(p0, p1), k(p1, p2), k(p2, p3));
        // Centripetal Catmull-Rom: passes through the points without loops.
        let m1 = ((p1 - p0) / t1 - (p2 - p0) / (t1 + t2) + (p2 - p1) / t2) * t2;
        let m2 = ((p2 - p1) / t2 - (p3 - p1) / (t2 + t3) + (p3 - p2) / t3) * t2;
        let steps = ((p2 - p1).length() / 40.0).ceil() as usize;
        let (a, b) = (course[i as usize], course[i as usize + 1]);
        for s in 0..steps {
            let t = s as f64 / steps as f64;
            let (t2, t3) = (t * t, t * t * t);
            let at = p1 * (2.0 * t3 - 3.0 * t2 + 1.0) + m1 * (t3 - 2.0 * t2 + t) + p2 * (3.0 * t2 - 2.0 * t3) + m2 * (t3 - t2);
            line.push(Bank { at, level: lerp(a.2, b.2, t), half: lerp(a.3, b.3, t) });
        }
    }
    // Meanders, wider where the river is wider.
    let (mut along, mut turns) = (0.0, 0.0);
    let old = line.clone();
    for i in 1..line.len() - 1 {
        let gone = (old[i].at - old[i - 1].at).length();
        along += gone;
        turns += gone / (old[i].half * 50.0).max(600.0);
        let side = (old[i + 1].at - old[i - 1].at).normalize().perp();
        // Lakes keep their course, rivers wander across the valley.
        let swing = old[i].half.min(130.0) * smoothstep(1500.0, 300.0, old[i].half);
        let home = smoothstep(9_000.0, 40_000.0, old[i].at.length());
        let p = DVec3::new(along, 0.0, 0.0);
        let far = at(p, 9000.0, seed + 71) * 1900.0 * home * smoothstep(1500.0, 300.0, old[i].half);
        let mid = at(DVec3::new(turns, 0.0, 0.0), 1.0, seed + 72) * swing * lerp(5.0, 9.0, home);
        let small = at(p, 640.0, seed + 73) * 26.0;
        line[i].at += side * (far + mid + small);
    }
    line
}

/// Where a point lies relative to the ridge.
pub struct Crest {
    /// Angle around the curl in degrees, counter-clockwise from east.
    pub angle: f64,
    /// Metres outward from the crest line. Negative is inside the curl, towards the valley.
    pub out: f64,
    /// Height of the wall above the valley floor here, and of the crown on it.
    pub wall: f64,
    pub top: f64,
}

const TAIL: f64 = -62.0;
const HEAD: f64 = 208.0;

fn radius(angle: f64) -> f64 {
    17_500.0 - 10_200.0 * (angle - TAIL) / (HEAD - TAIL)
}

/// The wall under the crown: angle and height.
const WALL: &[(f64, f64)] = &[
    (-62.0, 0.0), (-50.0, 170.0), (-34.0, 380.0), (-16.0, 640.0), (-4.0, 700.0), (10.0, 980.0), (18.0, 1120.0), (26.0, 900.0), (40.0, 1240.0),
    (49.0, 1460.0), (57.0, 1050.0), (70.0, 1330.0), (78.0, 1560.0), (86.0, 1240.0), (99.0, 1750.0), (108.0, 1330.0), (112.0, 1020.0),
    (120.0, 1420.0), (128.0, 1010.0), (137.0, 1380.0), (140.0, 1200.0), (142.5, 160.0), (144.0, 0.0),
    // The gap where the river leaves, with one pillar still standing in it.
    (156.6, 0.0), (158.2, 420.0), (160.5, 900.0), (162.6, 420.0), (164.2, 0.0), (170.0, 120.0), (175.0, 560.0), (181.0, 640.0), (185.5, 160.0),
    (190.0, 330.0), (195.0, 260.0), (199.0, 40.0), (208.0, 0.0),
];

/// What breaks out of the wall: angle, height, reach back towards the tail and forward towards the head in degrees,
/// and how hollow the climb is (below 1 swells, above 1 sags). No two alike, and one twice as tall as the rest.
const BLADES: &[(f64, f64, f64, f64, f64)] = &[
    (-38.0, 610.0, 13.0, 2.2, 1.4),
    (-15.0, 1180.0, 16.0, 2.4, 1.6),
    (-7.0, 890.0, 4.0, 1.6, 0.9),
    (5.0, 1290.0, 6.0, 1.5, 1.6),
    (13.5, 2010.0, 8.0, 2.4, 1.7),
    (32.0, 1530.0, 6.0, 1.8, 1.2),
    // Two fins grown together.
    (43.5, 2480.0, 11.0, 1.6, 1.9),
    (46.6, 2190.0, 2.6, 2.4, 1.0),
    // A snapped stump, broken off on a slant.
    (60.5, 1960.0, 3.4, 5.0, 0.4),
    (75.5, 2560.0, 8.0, 1.9, 1.8),
    (89.5, 1700.0, 3.0, 1.3, 1.3),
    // The horn.
    (99.0, 4220.0, 11.5, 2.7, 2.6),
    (106.5, 1980.0, 3.0, 1.7, 1.2),
    (119.6, 2090.0, 2.4, 3.8, 0.5),
    (129.5, 1500.0, 3.0, 1.4, 1.0),
    (136.8, 2520.0, 7.0, 2.6, 1.9),
    // The pillar.
    (160.6, 2060.0, 1.9, 1.5, 0.5),
    (178.5, 1120.0, 4.5, 2.4, 1.2),
    (192.0, 560.0, 3.5, 2.0, 1.1),
];
pub const SUMMIT: f64 = 99.0;

/// Notches cut nearly to the floor, so low sun pours through: angle, half width in degrees, what is left standing.
const NOTCHES: &[(f64, f64, f64)] = &[(21.0, 3.0, 0.32), (53.2, 3.2, 0.14), (82.4, 3.4, 0.09), (113.4, 2.7, 0.24)];

/// Height of the wall, and of whatever stands on it.
fn crest_height(angle: f64) -> (f64, f64) {
    let i = WALL.partition_point(|w| w.0 <= angle);
    if i == 0 || i == WALL.len() {
        return (0.0, 0.0);
    }
    let (a, b) = (WALL[i - 1], WALL[i]);
    let wall = lerp(a.1, b.1, smoothstep(a.0, b.0, angle));
    let mut top = wall;
    for &(a, h, back, front, hollow) in BLADES {
        let d = angle - a;
        if d > -back && d < front {
            let f = if d < 0.0 { (1.0 + d / back).powf(hollow) } else { (1.0 - d / front).powf(0.7) };
            // Grow out of the wall instead of starting at its foot.
            top = top.max(wall + (h - wall).max(0.0) * f);
        }
    }
    let mut left = 1.0;
    for &(a, half, rest) in NOTCHES {
        left *= lerp(rest, 1.0, smoothstep(0.22, 1.0, (angle - a).abs() / half));
    }
    (wall * left, top * left)
}

pub fn crest(p: DVec2, seed: u32) -> Crest {
    let mut angle = p.y.atan2(p.x).to_degrees();
    if angle < TAIL - 45.0 {
        angle += 360.0;
    }
    let q = DVec3::new(p.x, p.y, 0.0);
    // Broken in plan as well: each blade steps in or out a little.
    let wobble = at(q, 6200.0, seed + 81) * 420.0 + at(q, 1900.0, seed + 82) * 170.0;
    let lean = {
        let mut l = 0.0;
        for (i, &(a, _, back, front, _)) in BLADES.iter().enumerate() {
            let d = angle - a;
            let w = smoothstep(-back * 0.7, -back * 0.2, d) * smoothstep(front, front * 0.3, d);
            l += w * if i % 2 == 0 { 170.0 } else { -150.0 };
        }
        l
    };
    let out = (p.length() - radius(angle) - wobble - lean) * 0.982;
    // A chipped skyline.
    let along = DVec3::new(angle.to_radians() * radius(angle), 0.0, 0.0);
    let chips = at(along, 640.0, seed + 86) * 0.045 + at(along, 230.0, seed + 87) * 0.025;
    let (wall, top) = crest_height(angle);
    Crest { angle, out, wall: wall * (1.0 + chips), top: top * (1.0 + chips) }
}

pub fn on_crest(angle: f64) -> DVec2 {
    DVec2::from_angle(angle.to_radians()) * radius(angle)
}

/// Height above the floor, and how hard the rock is (0 soil, 1 cliff).
pub fn ridge(p: DVec2, seed: u32) -> (f64, f64) {
    let c = crest(p, seed);
    if c.top < 1.0 {
        return (0.0, 0.0);
    }
    let q = DVec3::new(p.x, p.y, 0.0);
    // Low parts are also thinner.
    let size = 0.35 + 0.65 * (c.wall / 2200.0).powf(0.8);
    let s = c.out / size;
    let along = c.angle.to_radians() * radius(c.angle);
    // Ribs and chutes that run down the wall. Crests are narrow, chutes are broad.
    let rib = at(DVec3::new(along, s * 0.25, 0.0), 1300.0, seed + 83);
    let buttress = 1.0 - 2.0 * (rib * rib + 0.01).sqrt() - 0.25;
    let small = at(DVec3::new(along, s * 0.3, 40.0), 420.0, seed + 84);
    // Flutes the rain has cut into the face, sharp between and rounded within.
    let flute = |w: f64, k: u32| 0.3 - (at(DVec3::new(along + s * 0.2, s * 0.35, 80.0), w, seed + k).powi(2) + 0.01).sqrt();
    let flutes = 330.0 * flute(330.0, 89) + 130.0 * flute(150.0, 92);
    let part = if s < 0.0 {
        // The wall: an upper cliff, a ledge, a lower cliff, then a skirt of fallen rock
        // that reaches furthest below the chutes.
        let s = -s - buttress * 400.0 * smoothstep(20.0, 500.0, -s) + (small * 85.0 - flutes) * smoothstep(0.0, 200.0, -s);
        let step = |a: f64, b: f64| smoothstep(a, b, s);
        let share = 0.12 * at(DVec3::new(along, 0.0, 90.0), 3400.0, seed + 88);
        let upper = (0.50 + share) * step(-90.0, 520.0);
        let lower = (0.26 - share) * step(760.0 + 90.0 * small, 1150.0);
        let ledge = 0.05 * step(480.0, 820.0);
        let skirt = 0.19 * (1.0 - (-(s - 950.0).max(0.0) / (600.0 * (1.0 - 0.75 * buttress))).exp());
        1.0 - upper - lower - ledge - skirt
    } else {
        // The back: long ramps of tilted rock between deep furrows.
        let s = s * (1.0 + 0.32 * buttress * smoothstep(100.0, 900.0, s) + 0.12 * small) - flutes * 1.5 * smoothstep(0.0, 250.0, s);
        let s = s.max(0.0);
        (-(s / 1500.0).powf(0.92)).exp()
    };
    // The crown is a row of thin blades, cut off sharply on both faces.
    let blade = if s < 0.0 {
        smoothstep(430.0 + 90.0 * small, -20.0, -s)
    } else {
        smoothstep(1_050.0 * (1.0 + 0.3 * buttress), 0.0, s).powf(1.3)
    };
    let q_noise = at(q, 700.0, seed + 85);
    let high = part.clamp(0.0, 1.0);
    let height = c.wall * high + (c.top - c.wall) * blade;
    let hard = if s < 0.0 { smoothstep(0.17, 0.3, high) } else { smoothstep(0.25, 0.75, high + 0.12 * q_noise) * 0.9 };
    let strength = smoothstep(150.0, 700.0, c.top);
    (height, hard.max(blade) * strength)
}

/// How far the horn curls over: metres sideways for ground `above` the valley floor at `p`.
/// One height per place cannot hang over itself, so the drawn rock is shifted instead.
pub fn curl(p: DVec2, above: f64) -> DVec2 {
    let tip = on_crest(SUMMIT);
    let near = smoothstep(2_300.0, 1_300.0, (p - tip).length());
    let high = ((above - 1_600.0) / 3_100.0).clamp(0.0, 1.1);
    if near == 0.0 || high == 0.0 {
        return DVec2::ZERO;
    }
    // Along the crest towards the head of the curl, and a little out over the valley.
    let way = tip.normalize().perp() - tip.normalize() * 0.28;
    way * (2_100.0 * high.powf(1.9) * near)
}

/// Distance to the river (left bank positive), its level and half width, painted on a square grid.
pub struct RiverField {
    pub side: Vec<f32>,
    pub level: Vec<f32>,
    pub half: Vec<f32>,
}

/// Beyond this distance the river has no say.
pub const REACH: f64 = 9000.0;

/// A straight piece of river.
#[derive(Clone, Copy)]
struct Reach {
    a: Bank,
    b: Bank,
    along: DVec2,
    inv: f64,
}

impl Reach {
    /// Metres to the shore (negative in the water), distance to the middle of the stream, and how far along this piece.
    #[inline]
    fn near(&self, p: DVec2) -> (f64, f64, f64) {
        let t = ((p - self.a.at).dot(self.along) * self.inv).clamp(0.0, 1.0);
        let dist = (p - (self.a.at + self.along * t)).length();
        (dist - lerp(self.a.half, self.b.half, t), dist, t)
    }

    /// The pieces that could be nearest to some point within `radius` of `p`. The shore is what counts, so that a lake
    /// is not cut by the stream beside it.
    fn candidates(from: &[Reach], p: DVec2, radius: f64, reach: f64, out: &mut Vec<Reach>) -> f64 {
        out.clear();
        let best = from.iter().map(|r| r.near(p).0).fold(f64::MAX, f64::min);
        out.extend(from.iter().filter(|r| {
            let (shore, dist, _) = r.near(p);
            shore <= best + 2.6 * radius && dist <= reach + radius
        }));
        best
    }
}

impl RiverField {
    pub fn new(lines: &[Vec<Bank>], n: usize, cell: f64, reach: f64) -> Self {
        Self::around(lines, n, cell, reach, DVec2::ZERO)
    }

    /// On a grid centred somewhere else.
    pub fn around(lines: &[Vec<Bank>], n: usize, cell: f64, reach: f64, centre: DVec2) -> Self {
        let pieces: Vec<Reach> = lines
            .iter()
            .flat_map(|l| l.windows(2))
            .map(|w| {
                let along = w[1].at - w[0].at;
                Reach { a: w[0], b: w[1], along, inv: 1.0 / along.length_squared().max(1e-6) }
            })
            .collect();
        let half = n as f64 * cell * 0.5;
        let place = |x: usize, y: usize, size: usize| (DVec2::new(x as f64, y as f64) + size as f64 * 0.5) * cell - half + centre;
        let radius = |size: usize| size as f64 * cell * std::f64::consts::FRAC_1_SQRT_2;
        // Narrow the choice block by block: a few pieces are left to try for each cell.
        const BIG: usize = 64;
        const SMALL: usize = 8;
        let mut out = vec![(reach as f32, 0.0f32, 1.0f32); n * n];
        out.par_chunks_mut(n * BIG).enumerate().for_each(|(band, rows)| {
            let (mut wide, mut few) = (Vec::new(), Vec::new());
            for bx in (0..n).step_by(BIG) {
                let y0 = band * BIG;
                Reach::candidates(&pieces, place(bx, y0, BIG), radius(BIG), reach, &mut wide);
                if wide.is_empty() {
                    continue;
                }
                for k in 0..(BIG / SMALL) * (BIG / SMALL) {
                    let (x1, y1) = (bx + k % (BIG / SMALL) * SMALL, y0 + k / (BIG / SMALL) * SMALL);
                    let middle = place(x1, y1, SMALL);
                    let best = Reach::candidates(&wide, middle, radius(SMALL), reach, &mut few);
                    if best > 3_000.0 {
                        // Far from any shore the exact distance no longer matters.
                        if let Some(nearest) = wide.iter().min_by(|a, b| a.near(middle).0.total_cmp(&b.near(middle).0)) {
                            few.clear();
                            few.push(*nearest);
                        }
                    }
                    for y in y1..y1 + SMALL {
                        for x in x1..x1 + SMALL {
                            let p = place(x, y, 1);
                            let mut best = (f64::MAX, reach, 0.0, None);
                            for r in &few {
                                let (shore, dist, t) = r.near(p);
                                if shore < best.0 {
                                    best = (shore, dist, t, Some(r));
                                }
                            }
                            if let (_, dist, t, Some(r)) = best
                                && dist < reach
                            {
                                let side = if r.along.perp_dot(p - r.a.at) >= 0.0 { 1.0 } else { -1.0 };
                                rows[(y - y0) * n + x] =
                                    ((dist * side) as f32, lerp(r.a.level, r.b.level, t) as f32, lerp(r.a.half, r.b.half, t) as f32);
                            }
                        }
                    }
                }
            }
        });
        Self { side: out.iter().map(|o| o.0).collect(), level: out.iter().map(|o| o.1).collect(), half: out.iter().map(|o| o.2).collect() }
    }
}

/// A stable random value for a grid cell.
pub fn cell_random(i: usize, seed: u32) -> f32 {
    unit(hash(i as i32, 17, 5, seed)) as f32
}
