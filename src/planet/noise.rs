//! Smooth deterministic noise with derivatives, and the octave stack built on it.

use glam::{DMat3, DVec3, Vec3};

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

fn gradient(h: u32) -> Vec3 {
    // The 12 cube edges plus 4 repeats, scaled to equal length.
    const G: [[f32; 3]; 16] = [
        [1., 1., 0.], [-1., 1., 0.], [1., -1., 0.], [-1., -1., 0.],
        [1., 0., 1.], [-1., 0., 1.], [1., 0., -1.], [-1., 0., -1.],
        [0., 1., 1.], [0., -1., 1.], [0., 1., -1.], [0., -1., -1.],
        [1., 1., 0.], [0., -1., 1.], [-1., 1., 0.], [0., -1., -1.],
    ];
    Vec3::from_array(G[(h >> 28) as usize])
}

/// Simplex noise in about -1..1 with its gradient. One feature is roughly one unit across.
#[inline]
pub fn simplex(p: DVec3, seed: u32) -> (f32, Vec3) {
    const F: f64 = 1.0 / 3.0;
    const G: f64 = 1.0 / 6.0;
    let s = (p.x + p.y + p.z) * F;
    let (i, j, k) = ((p.x + s).floor(), (p.y + s).floor(), (p.z + s).floor());
    let t = (i + j + k) * G;
    let d0 = (p - DVec3::new(i - t, j - t, k - t)).as_vec3();
    let (i, j, k) = (i as i64 as i32, j as i64 as i32, k as i64 as i32);
    // Order the axes by size to pick the simplex.
    let xy = (d0.x >= d0.y) as i32;
    let xz = (d0.x >= d0.z) as i32;
    let yz = (d0.y >= d0.z) as i32;
    let rank = [xy + xz, 1 - xy + yz, 2 - xz - yz];
    let one = rank.map(|r| (r >= 2) as i32);
    let two = rank.map(|r| (r >= 1) as i32);
    const G1: f32 = 1.0 / 6.0;
    let corner = |o: [i32; 3], shift: f32| {
        let d = d0 - Vec3::new(o[0] as f32, o[1] as f32, o[2] as f32) + Vec3::splat(shift);
        let t = (0.5 - d.length_squared()).max(0.0);
        let g = gradient(hash(i + o[0], j + o[1], k + o[2], seed));
        let gd = g.dot(d);
        let t2 = t * t;
        (t2 * t2 * gd, g * (t2 * t2) - d * (8.0 * t2 * t * gd))
    };
    let a = corner([0, 0, 0], 0.0);
    let b = corner(one, G1);
    let c = corner(two, 2.0 * G1);
    let d = corner([1, 1, 1], 3.0 * G1);
    const N: f32 = 76.0;
    ((a.0 + b.0 + c.0 + d.0) * N, (a.1 + b.1 + c.1 + d.1) * N)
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

pub const OCTAVES: usize = 17;
/// Wavelength of the first detail octave in metres.
pub const TOP: f64 = 20_000.0;
pub const STEP: f64 = 0.4931;

/// Octaves of terrain detail from `TOP` metres down to about 0.3 m, each turned so no lattice direction repeats.
pub struct Detail {
    turn: [DMat3; OCTAVES],
    back: [glam::Mat3; OCTAVES],
    pub wavelength: [f64; OCTAVES],
    seed: u32,
}

/// How rough the ground is.
pub struct Roughness {
    /// Height in metres of features one kilometre across.
    pub relief: f32,
    /// How fast features shrink in height as they shrink in width. 1 keeps the same steepness at every size.
    pub falloff: f32,
    /// 0 for rounded bumps, 1 for sharp crests.
    pub ridged: f32,
    /// How far inside the country and valley grids this is. They already hold the bigger shapes.
    pub country: f32,
    pub valley: f32,
}

impl Detail {
    pub fn new(seed: u32) -> Self {
        let mut wavelength = [0.0; OCTAVES];
        let mut turn = [DMat3::IDENTITY; OCTAVES];
        let mut w = TOP;
        let mut rot = DMat3::IDENTITY;
        let step = DMat3::from_axis_angle(DVec3::new(0.36, 0.48, 0.8).normalize(), 1.176);
        for o in 0..OCTAVES {
            wavelength[o] = w;
            turn[o] = rot * (1.0 / w);
            rot = step * rot;
            w *= STEP;
        }
        let back = turn.map(|m| m.transpose().as_mat3());
        Self { turn, back, wavelength, seed }
    }

    /// Adds detail finer than `r.top` and coarser than `min_wavelength`. Returns height and slope vector.
    pub fn sample(&self, p: DVec3, up: Vec3, r: &Roughness, min_wavelength: f64) -> (f32, Vec3) {
        let mut h = 0.0f32;
        let mut g = Vec3::ZERO;
        let mut size = r.relief * ((TOP * 1e-3) as f32).powf(r.falloff);
        let shrink = (STEP as f32).powf(r.falloff);
        for o in 0..OCTAVES {
            let w = self.wavelength[o];
            if w < min_wavelength {
                break;
            }
            let below = |top: f32| (2.0 * (top / w as f32 - 1.0)).clamp(0.0, 1.0);
            let inner = below(620.0) * (1.0 - r.valley) + below(75.0) * r.valley;
            let fade_in = 1.0 - r.country + inner * r.country;
            let amp = size;
            size *= shrink;
            if fade_in == 0.0 {
                continue;
            }
            let fade = fade_in * ((w / min_wavelength.max(1e-9) - 1.0) as f32).clamp(0.0, 1.0);
            let (n, d) = simplex(self.turn[o] * p, self.seed.wrapping_add(o as u32 * 7919));
            let d = self.back[o] * d;
            // A rounded absolute value gives crests without a hard crease. The offset keeps its average at zero.
            let soft = (n * n + 0.004).sqrt();
            let (rn, rd) = (0.62 - 2.0 * soft, d * (-2.0 * n / soft));
            let n = n + (rn - n) * r.ridged;
            let d = d + (rd - d) * r.ridged;
            // Steep ground sheds small detail, flat ground collects it: valleys stay smooth and crests stay sharp.
            let damp = 1.0 / (1.0 + 1.5 * g.length_squared());
            let amp = amp * fade * damp;
            h += amp * n;
            g += (d - up * d.dot(up)) * amp;
        }
        (h, g)
    }
}
