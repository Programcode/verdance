//! The authored place: a curled, broken ridge, the river that escapes through it, and the clearing beside them.
//!
//! Local coordinates are metres on the plane touching the planet at the centre of the curl: x east, y north.

use super::noise::{at, hash, lerp, smoothstep, unit};
use super::{PLANET_RADIUS as R, east_north_up};
use glam::{DVec2, DVec3};
use rayon::prelude::*;

const LATITUDE: f64 = 11.0;
const LONGITUDE: f64 = 24.0;

#[derive(Clone, Copy)]
pub struct Local {
    pub east: DVec3,
    pub north: DVec3,
    pub up: DVec3,
}

impl Local {
    pub fn new() -> Self {
        let (lat, lon) = (LATITUDE.to_radians(), LONGITUDE.to_radians());
        let up = DVec3::new(lat.cos() * lon.cos(), lat.sin(), -lat.cos() * lon.sin());
        let (east, north, up) = east_north_up(up);
        Self { east, north, up }
    }

    /// Only meaningful on the near side of the planet, see `faces`.
    #[inline]
    pub fn to_local(&self, dir: DVec3) -> (f64, f64) {
        let k = R / dir.dot(self.up);
        (dir.dot(self.east) * k, dir.dot(self.north) * k)
    }

    #[inline]
    pub fn faces(&self, dir: DVec3) -> bool {
        dir.dot(self.up) > 0.8
    }

    pub fn to_dir(&self, x: f64, y: f64) -> DVec3 {
        (self.up * R + self.east * x + self.north * y).normalize()
    }
}

/// Height of the valley floor around the clearing.
pub const FLOOR: f64 = 386.0;

/// Control points of the river in kilometres, with the water level there in metres and half its width in metres.
/// It rises in the south-eastern mountains, turns inside the curl and leaves through the gap.
const RIVER: &[(f64, f64, f64, f64)] = &[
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
    (3.9, 2.4, 384.2, 22.0),
    (3.2, 6.3, 382.0, 22.0),
    (0.4, 8.0, 380.4, 23.0),
    (-2.4, 7.2, 378.9, 24.0),
    (-5.2, 4.6, 376.8, 23.0),
    (-8.3, 5.2, 372.0, 19.0),
    (-12.4, 8.6, 361.0, 25.0),
    (-20.0, 15.5, 346.0, 32.0),
    (-34.0, 30.0, 318.0, 42.0),
    (-56.0, 46.0, 262.0, 60.0),
    (-78.0, 75.0, 184.0, 85.0),
    (-104.0, 95.0, 92.0, 120.0),
    (-124.0, 122.0, 14.0, 190.0),
    (-140.0, 138.0, 0.0, 330.0),
    (-165.0, 160.0, -2.0, 420.0),
];

#[derive(Clone, Copy)]
pub struct Bank {
    pub at: DVec2,
    pub level: f64,
    pub half: f64,
}

/// The river as a fine chain of points.
pub fn river(seed: u32) -> Vec<Bank> {
    let point = |i: isize| {
        let i = i.clamp(0, RIVER.len() as isize - 1) as usize;
        DVec2::new(RIVER[i].0, RIVER[i].1) * 1000.0
    };
    let mut line: Vec<Bank> = Vec::new();
    for i in 0..RIVER.len() as isize - 1 {
        let (p0, p1, p2, p3) = (point(i - 1), point(i), point(i + 1), point(i + 2));
        let k = |a: DVec2, b: DVec2| (b - a).length().sqrt().max(1.0);
        let (t1, t2, t3) = (k(p0, p1), k(p1, p2), k(p2, p3));
        // Centripetal Catmull-Rom: passes through the points without loops.
        let m1 = ((p1 - p0) / t1 - (p2 - p0) / (t1 + t2) + (p2 - p1) / t2) * t2;
        let m2 = ((p2 - p1) / t2 - (p3 - p1) / (t2 + t3) + (p3 - p2) / t3) * t2;
        let steps = ((p2 - p1).length() / 40.0).ceil() as usize;
        let (a, b) = (RIVER[i as usize], RIVER[i as usize + 1]);
        for s in 0..steps {
            let t = s as f64 / steps as f64;
            let (t2, t3) = (t * t, t * t * t);
            let at = p1 * (2.0 * t3 - 3.0 * t2 + 1.0) + m1 * (t3 - 2.0 * t2 + t) + p2 * (3.0 * t2 - 2.0 * t3) + m2 * (t3 - t2);
            line.push(Bank { at, level: lerp(a.2, b.2, t), half: lerp(a.3, b.3, t) });
        }
    }
    // Meanders, wider where the river is wider.
    let mut along = 0.0;
    let old = line.clone();
    for i in 1..line.len() - 1 {
        along += (old[i].at - old[i - 1].at).length();
        let side = (old[i + 1].at - old[i - 1].at).normalize().perp();
        let swing = old[i].half;
        let home = smoothstep(9_000.0, 40_000.0, old[i].at.length());
        let p = DVec3::new(along, 0.0, 0.0);
        let far = at(p, 9000.0, seed + 71) * 1900.0 * home;
        let mid = at(p, swing * 55.0, seed + 72) * swing * lerp(5.5, 13.0, home);
        let small = at(p, 520.0, seed + 73) * 34.0;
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
    /// Crest height above the valley floor here.
    pub top: f64,
}

const TAIL: f64 = -62.0;
const HEAD: f64 = 208.0;

fn radius(angle: f64) -> f64 {
    17_500.0 - 10_200.0 * (angle - TAIL) / (HEAD - TAIL)
}

/// Blades of rock along the crest: angle, height, reach back towards the tail and forward towards the head, in degrees.
/// Each climbs towards the head of the curl and then breaks off, so the skyline reads as a row of leaning fins.
const BLADES: &[(f64, f64, f64, f64)] = &[
    (-44.0, 420.0, 16.0, 7.0),
    (-27.0, 780.0, 17.0, 6.0),
    (-11.0, 1050.0, 17.0, 5.0),
    (5.0, 1480.0, 18.0, 5.0),
    (20.0, 1720.0, 17.0, 5.5),
    (36.0, 2230.0, 19.0, 5.0),
    (50.0, 2420.0, 16.0, 5.0),
    (66.0, 2960.0, 19.0, 5.5),
    (79.0, 2880.0, 14.0, 5.0),
    (97.0, 3680.0, 22.0, 7.0),
    (110.0, 3020.0, 14.0, 6.0),
    (124.0, 2740.0, 15.0, 5.0),
    (137.0, 2350.0, 13.0, 4.6),
    // The gap where the river leaves.
    (163.0, 2480.0, 9.5, 5.0),
    (178.0, 1640.0, 7.5, 4.6),
    (190.5, 1050.0, 6.0, 4.2),
    (201.0, 560.0, 5.0, 4.0),
];
pub const SUMMIT: f64 = 97.0;

fn crest_height(angle: f64) -> f64 {
    let mut top = 0.0f64;
    let mut sum = 0.0f64;
    for &(a, h, back, front) in BLADES {
        let d = angle - a;
        let f = if d < 0.0 { 1.0 - (-d / back).powf(1.45) } else { (1.0 - d / front).max(0.0).powf(1.5) };
        let v = h * f.max(0.0);
        top = top.max(v);
        sum += v.powi(6);
    }
    // Slightly rounded where blades meet.
    lerp(top, sum.powf(1.0 / 6.0), 0.6)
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
        for (i, &(a, _, back, front)) in BLADES.iter().enumerate() {
            let d = angle - a;
            let w = smoothstep(-back * 0.7, -back * 0.2, d) * smoothstep(front, front * 0.3, d);
            l += w * if i % 2 == 0 { 210.0 } else { -190.0 };
        }
        l
    };
    let out = (p.length() - radius(angle) - wobble - lean) * 0.982;
    Crest { angle, out, top: crest_height(angle) }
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
    let size = 0.35 + 0.65 * (c.top / 3000.0).powf(0.8);
    let s = c.out / size;
    let along = c.angle.to_radians() * radius(c.angle);
    let buttress = at(DVec3::new(along, s * 0.25, 0.0), 1150.0, seed + 83);
    let small = at(DVec3::new(along, s * 0.3, 40.0), 420.0, seed + 84);
    let part = if s < 0.0 {
        // The wall: an upper cliff, a ledge, a lower cliff, then a skirt of fallen rock.
        let s = -s + buttress * 190.0 * smoothstep(60.0, 500.0, -s) + small * 60.0 * smoothstep(60.0, 300.0, -s);
        let step = |a: f64, b: f64| smoothstep(a, b, s);
        let upper = 0.50 * step(-90.0, 520.0);
        let lower = 0.26 * step(760.0 + 90.0 * small, 1150.0);
        let ledge = 0.05 * step(480.0, 820.0);
        let skirt = 0.19 * (1.0 - (-(s - 1000.0).max(0.0) / 620.0).exp());
        1.0 - upper - lower - ledge - skirt
    } else {
        // The back: long ramps of tilted rock between deep furrows.
        let s = s * (1.0 + 0.32 * buttress * smoothstep(100.0, 900.0, s) + 0.12 * small);
        (-(s / 1500.0).powf(0.92)).exp()
    };
    let q_noise = at(q, 700.0, seed + 85);
    let high = part.clamp(0.0, 1.0);
    let hard = if s < 0.0 { smoothstep(0.17, 0.3, high) } else { smoothstep(0.25, 0.75, high + 0.12 * q_noise) * 0.9 };
    let strength = smoothstep(150.0, 700.0, c.top);
    (c.top * high, hard * strength)
}

/// Distance to the river (left bank positive), its level and half width, painted on a square grid.
pub struct RiverField {
    pub side: Vec<f32>,
    pub level: Vec<f32>,
    pub half: Vec<f32>,
}

/// Beyond this distance the river has no say.
pub const REACH: f64 = 2600.0;

impl RiverField {
    pub fn new(line: &[Bank], n: usize, cell: f64, reach: f64) -> Self {
        let half = n as f64 * cell * 0.5;
        let far = (reach as f32, 0.0f32, 1.0f32);
        let mut out = vec![far; n * n];
        let bands = 32;
        out.par_chunks_mut(n * n / bands).enumerate().for_each(|(band, rows)| {
            let first = band * n / bands;
            let count = rows.len() / n;
            for w in line.windows(2) {
                let (a, b) = (w[0], w[1]);
                let lo = a.at.min(b.at) - DVec2::splat(reach);
                let hi = a.at.max(b.at) + DVec2::splat(reach);
                let c = |v: f64| ((v + half) / cell - 0.5).clamp(0.0, n as f64);
                let (y0, y1) = ((c(lo.y) as usize).max(first), (c(hi.y).ceil() as usize).min(first + count));
                let (x0, x1) = (c(lo.x) as usize, c(hi.x).ceil() as usize);
                let d = b.at - a.at;
                let inv = 1.0 / d.length_squared().max(1e-6);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let p = DVec2::new((x as f64 + 0.5) * cell - half, (y as f64 + 0.5) * cell - half);
                        let t = ((p - a.at).dot(d) * inv).clamp(0.0, 1.0);
                        let off = p - (a.at + d * t);
                        let dist = off.length() as f32;
                        let o = &mut rows[(y - first) * n + x];
                        if dist < o.0.abs() {
                            let side = if d.perp_dot(off) >= 0.0 { 1.0 } else { -1.0 };
                            *o = (dist * side, lerp(a.level, b.level, t) as f32, lerp(a.half, b.half, t) as f32);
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
