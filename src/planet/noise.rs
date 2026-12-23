//! Smooth deterministic noise with derivatives.

use glam::{DVec3, Vec3, Vec4};

pub fn hash(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    let mut h = seed
        ^ (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    h ^ (h >> 15)
}

/// A uniform value in 0..1 from a hash.
pub fn unit(h: u32) -> f64 {
    h as f64 * (1.0 / 4_294_967_296.0)
}

/// The 12 cube edges plus 4 repeats: directions a lattice corner can push in.
const PUSH: [[f32; 3]; 16] = [
    [1., 1., 0.], [-1., 1., 0.], [1., -1., 0.], [-1., -1., 0.],
    [1., 0., 1.], [-1., 0., 1.], [1., 0., -1.], [-1., 0., -1.],
    [0., 1., 1.], [0., -1., 1.], [0., 1., -1.], [0., -1., -1.],
    [1., 1., 0.], [0., -1., 1.], [-1., 1., 0.], [0., -1., -1.],
];

/// `floor` without the library call that plain x86-64 needs for it.
#[inline(always)]
fn floor(x: f64) -> (i32, f64) {
    let i = x as i32;
    let i = i - (x < i as f64) as i32;
    (i, i as f64)
}

/// Simplex noise in about -1..1 with its gradient. One feature is roughly one unit across.
#[inline]
pub fn simplex(p: DVec3, seed: u32) -> (f32, Vec3) {
    const F: f64 = 1.0 / 3.0;
    const G: f64 = 1.0 / 6.0;
    let s = (p.x + p.y + p.z) * F;
    let ((i, fi), (j, fj), (k, fk)) = (floor(p.x + s), floor(p.y + s), floor(p.z + s));
    let t = (fi + fj + fk) * G;
    let (x, y, z) = ((p.x - fi + t) as f32, (p.y - fj + t) as f32, (p.z - fk + t) as f32);
    // Order the axes by size to pick the simplex.
    let (xy, xz, yz) = ((x >= y) as i32, (x >= z) as i32, (y >= z) as i32);
    let rank = [xy + xz, 1 - xy + yz, 2 - xz - yz];
    let one = rank.map(|r| (r >= 2) as i32);
    let two = rank.map(|r| (r >= 1) as i32);
    const G1: f32 = 1.0 / 6.0;
    let dx = Vec4::new(x, x - one[0] as f32 + G1, x - two[0] as f32 + 2.0 * G1, x - 0.5);
    let dy = Vec4::new(y, y - one[1] as f32 + G1, y - two[1] as f32 + 2.0 * G1, y - 0.5);
    let dz = Vec4::new(z, z - one[2] as f32 + G1, z - two[2] as f32 + 2.0 * G1, z - 0.5);
    let push = |o: [i32; 3]| &PUSH[(hash(i + o[0], j + o[1], k + o[2], seed) >> 28) as usize];
    let (a, b, c, d) = (push([0, 0, 0]), push(one), push(two), push([1, 1, 1]));
    let gx = Vec4::new(a[0], b[0], c[0], d[0]);
    let gy = Vec4::new(a[1], b[1], c[1], d[1]);
    let gz = Vec4::new(a[2], b[2], c[2], d[2]);
    let t = (Vec4::splat(0.5) - dx * dx - dy * dy - dz * dz).max(Vec4::ZERO);
    let gd = gx * dx + gy * dy + gz * dz;
    let t2 = t * t;
    let t4 = t2 * t2;
    let pull = t2 * t * gd * 8.0;
    const N: f32 = 76.0;
    let slope = Vec3::new(t4.dot(gx) - pull.dot(dx), t4.dot(gy) - pull.dot(dy), t4.dot(gz) - pull.dot(dz));
    (t4.dot(gd) * N, slope * N)
}

/// Simplex noise at a point in metres with features `wavelength` metres across. No gradient.
pub fn at(p: DVec3, wavelength: f64, seed: u32) -> f64 {
    simplex(p / wavelength, seed).0 as f64
}

/// Plain fractal sum from `wavelength` downwards, about -1..1.
pub fn fbm(p: DVec3, wavelength: f64, octaves: u32, gain: f64, seed: u32) -> f64 {
    let (mut sum, mut amp, mut norm, mut w) = (0.0, 1.0, 0.0, wavelength);
    for o in 0..octaves {
        sum += amp * at(p, w, seed.wrapping_add(o * 7919));
        norm += amp;
        amp *= gain;
        w *= 0.4931;
    }
    sum / norm
}

pub fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
