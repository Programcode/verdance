//! Random numbers and noise.

use glam::{Quat, Vec2, Vec3};

pub fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / 16_777_216.0
}

#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u32, stream: u32) -> Self {
        Rng((seed as u64) << 32 | hash(stream ^ 0x5bd1_e995) as u64)
    }
    pub fn u32(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) as u32
    }
    /// 0..1
    pub fn f(&mut self) -> f32 {
        unit(self.u32())
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
    /// -1..1
    pub fn signed(&mut self) -> f32 {
        self.f() * 2.0 - 1.0
    }
    pub fn chance(&mut self, p: f32) -> bool {
        self.f() < p
    }
    pub fn below(&mut self, n: usize) -> usize {
        self.u32() as usize % n
    }
    pub fn angle(&mut self) -> f32 {
        self.f() * std::f32::consts::TAU
    }
    pub fn in_sphere(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(self.signed(), self.signed(), self.signed());
            if v.length_squared() < 1.0 {
                return v;
            }
        }
    }
    pub fn dir(&mut self) -> Vec3 {
        (self.in_sphere() + Vec3::splat(1e-5)).normalize()
    }
}

pub fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Horizontal unit vector at an angle.
pub fn around(a: f32) -> Vec3 {
    Vec3::new(a.cos(), 0.0, a.sin())
}

/// Any unit vector at right angles to `d`.
pub fn perp(d: Vec3) -> Vec3 {
    let a = if d.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    d.cross(a).normalize()
}

pub fn turn(v: Vec3, axis: Vec3, a: f32) -> Vec3 {
    Quat::from_axis_angle(axis, a) * v
}

fn lattice(x: i32, y: i32, z: i32, s: u32) -> u32 {
    hash(
        (x as u32).wrapping_mul(0x8da6_b343)
            ^ (y as u32).wrapping_mul(0xd816_3841)
            ^ (z as u32).wrapping_mul(0xcb1a_b31f)
            ^ s.wrapping_mul(0x9e37_79b9),
    )
}

/// Floor and fraction. Spelled out because `f32::floor` is a slow call on older x86 targets.
#[inline]
fn split(x: f32) -> (i32, f32) {
    let i = x as i32 - (x < 0.0) as i32;
    (i, x - i as f32)
}

#[inline]
fn fade(f: f32) -> f32 {
    f * f * f * (f * (f * 6.0 - 15.0) + 10.0)
}

/// `v + d` wrapped to `n`, for `v` already inside and `d` within one step.
#[inline]
fn wrap(v: i32, d: i32, n: i32) -> i32 {
    let x = v + d;
    if x >= n {
        x - n
    } else if x < 0 {
        x + n
    } else {
        x
    }
}

/// Smooth value noise, -1..1.
pub fn noise3(p: Vec3, seed: u32) -> f32 {
    let ((x, fx), (y, fy), (z, fz)) = (split(p.x), split(p.y), split(p.z));
    let w = Vec3::new(fade(fx), fade(fy), fade(fz));
    let c = |dx, dy, dz| unit(lattice(x + dx, y + dy, z + dz, seed));
    let l = |a, b, t| mix(a, b, t);
    let a = l(
        l(c(0, 0, 0), c(1, 0, 0), w.x),
        l(c(0, 1, 0), c(1, 1, 0), w.x),
        w.y,
    );
    let b = l(
        l(c(0, 0, 1), c(1, 0, 1), w.x),
        l(c(0, 1, 1), c(1, 1, 1), w.x),
        w.y,
    );
    l(a, b, w.z) * 2.0 - 1.0
}

pub fn fbm3(p: Vec3, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut q) = (0.0, 0.5, p);
    for o in 0..octaves {
        sum += amp * noise3(q, seed + o * 17);
        q *= 2.03;
        amp *= 0.5;
    }
    sum
}

/// Gradient noise that repeats every `period` cells, about -1..1.
pub fn tile_noise(p: Vec2, period: (i32, i32), seed: u32) -> f32 {
    let ((x, fx), (y, fy)) = (split(p.x), split(p.y));
    let (f, w) = (Vec2::new(fx, fy), Vec2::new(fade(fx), fade(fy)));
    // Sixteen directions are plenty and cost no trigonometry.
    const DIRS: [(f32, f32); 16] = [
        (1.0, 0.0), (0.924, 0.383), (0.707, 0.707), (0.383, 0.924),
        (0.0, 1.0), (-0.383, 0.924), (-0.707, 0.707), (-0.924, 0.383),
        (-1.0, 0.0), (-0.924, -0.383), (-0.707, -0.707), (-0.383, -0.924),
        (0.0, -1.0), (0.383, -0.924), (0.707, -0.707), (0.924, -0.383),
    ];
    let (x0, y0) = (x.rem_euclid(period.0), y.rem_euclid(period.1));
    let g = |dx: i32, dy: i32| {
        let h = lattice(wrap(x0, dx, period.0), wrap(y0, dy, period.1), 0, seed);
        let d = DIRS[(h >> 13) as usize & 15];
        d.0 * (f.x - dx as f32) + d.1 * (f.y - dy as f32)
    };
    1.5 * mix(
        mix(g(0, 0), g(1, 0), w.x),
        mix(g(0, 1), g(1, 1), w.x),
        w.y,
    )
}

/// `uv` 0..1 covers `period` cells of the first octave.
pub fn tile_fbm(uv: Vec2, period: (i32, i32), octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut per) = (0.0, 0.5, period);
    for o in 0..octaves {
        let p = uv * Vec2::new(per.0 as f32, per.1 as f32);
        sum += amp * tile_noise(p, per, seed + o * 31);
        per = (per.0 * 2, per.1 * 2);
        amp *= 0.5;
    }
    sum
}

/// Distance to the nearest and second nearest cell point, and the nearest cell's random value.
pub fn tile_cells(uv: Vec2, period: (i32, i32), seed: u32) -> (f32, f32, f32) {
    let p = uv * Vec2::new(period.0 as f32, period.1 as f32);
    let ((x, fx), (y, fy)) = (split(p.x), split(p.y));
    let (x0, y0) = (x.rem_euclid(period.0), y.rem_euclid(period.1));
    let (mut a, mut b, mut id) = (81.0f32, 81.0f32, 0);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let h = lattice(wrap(x0, dx, period.0), wrap(y0, dy, period.1), 1, seed);
            let u = dx as f32 + (h & 0xffff) as f32 / 65536.0 - fx;
            let v = dy as f32 + (h >> 16) as f32 / 65536.0 - fy;
            let d = u * u + v * v;
            if d < a {
                (b, a, id) = (a, d, h);
            } else if d < b {
                b = d;
            }
        }
    }
    (a.sqrt(), b.sqrt(), unit(hash(id ^ 0x77)))
}
