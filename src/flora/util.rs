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

/// Random values at the eight corners of a cell, x first.
fn corners(x: i32, y: i32, z: i32, seed: u32) -> [f32; 8] {
    std::array::from_fn(|i| {
        let i = i as i32;
        unit(lattice(x + (i & 1), y + (i >> 1 & 1), z + (i >> 2), seed))
    })
}

#[inline]
fn between(c: &[f32; 8], fx: f32, fy: f32, fz: f32) -> f32 {
    let (wx, wy, wz) = (fade(fx), fade(fy), fade(fz));
    let side = |i: usize| mix(mix(c[i], c[i + 1], wx), mix(c[i + 2], c[i + 3], wx), wy);
    mix(side(0), side(4), wz) * 2.0 - 1.0
}

/// Smooth value noise, -1..1.
pub fn noise3(p: Vec3, seed: u32) -> f32 {
    let ((x, fx), (y, fy), (z, fz)) = (split(p.x), split(p.y), split(p.z));
    between(&corners(x, y, z, seed), fx, fy, fz)
}

pub fn fbm3(p: Vec3, octaves: u32, seed: u32) -> f32 {
    octaves_of(p, octaves, |q, o| noise3(q, seed + o * 17))
}

fn octaves_of(p: Vec3, octaves: u32, mut noise: impl FnMut(Vec3, u32) -> f32) -> f32 {
    let (mut sum, mut amp, mut q) = (0.0, 0.5, p);
    for o in 0..octaves {
        sum += amp * noise(q, o);
        q *= 2.03;
        amp *= 0.5;
    }
    sum
}

/// Noise for one point after another. Most land in the same cell as the point before, so its
/// corners are kept instead of being hashed again. Start each point with `step`, and ask for the
/// same noises in the same order at every one.
pub struct Walk {
    flat: [(Key, [[f32; 4]; 2]); 32],
    solid: [(Key, [f32; 8]); 16],
    cells: [(Key, [(f32, f32, u32); 9]); 4],
    next: [usize; 3],
}

/// Cell and seed.
type Key = (i32, i32, i32, u32);
const NOWHERE: Key = (i32::MIN, 0, 0, 0);

impl Walk {
    pub fn new() -> Self {
        Walk {
            flat: [(NOWHERE, [[0.0; 4]; 2]); 32],
            solid: [(NOWHERE, [0.0; 8]); 16],
            cells: [(NOWHERE, [(0.0, 0.0, 0); 9]); 4],
            next: [0; 3],
        }
    }

    pub fn step(&mut self) {
        self.next = [0; 3];
    }

    /// `noise3`
    #[inline]
    pub fn noise3(&mut self, p: Vec3, seed: u32) -> f32 {
        let ((x, fx), (y, fy), (z, fz)) = (split(p.x), split(p.y), split(p.z));
        let slot = &mut self.solid[self.next[1] % 16];
        self.next[1] += 1;
        if slot.0 != (x, y, z, seed) {
            *slot = ((x, y, z, seed), corners(x, y, z, seed));
        }
        between(&slot.1, fx, fy, fz)
    }

    /// `fbm3`
    pub fn fbm3(&mut self, p: Vec3, octaves: u32, seed: u32) -> f32 {
        octaves_of(p, octaves, |q, o| self.noise3(q, seed + o * 17))
    }

    /// Gradient noise that repeats every `period` cells, about -1..1.
    #[inline]
    pub fn tile(&mut self, p: Vec2, period: (i32, i32), seed: u32) -> f32 {
        // Sixteen directions are plenty and cost no trigonometry.
        const DIRS: [(f32, f32); 16] = [
            (1.0, 0.0), (0.924, 0.383), (0.707, 0.707), (0.383, 0.924),
            (0.0, 1.0), (-0.383, 0.924), (-0.707, 0.707), (-0.924, 0.383),
            (-1.0, 0.0), (-0.924, -0.383), (-0.707, -0.707), (-0.383, -0.924),
            (0.0, -1.0), (0.383, -0.924), (0.707, -0.707), (0.924, -0.383),
        ];
        let ((x, fx), (y, fy)) = (split(p.x), split(p.y));
        let slot = &mut self.flat[self.next[0] % 32];
        self.next[0] += 1;
        if slot.0 != (x, y, 0, seed) {
            let (x0, y0) = (x.rem_euclid(period.0), y.rem_euclid(period.1));
            slot.0 = (x, y, 0, seed);
            for i in 0..4 {
                let h = lattice(wrap(x0, i & 1, period.0), wrap(y0, i >> 1, period.1), 0, seed);
                let d = DIRS[(h >> 13) as usize & 15];
                (slot.1[0][i as usize], slot.1[1][i as usize]) = d;
            }
        }
        let [gx, gy] = &slot.1;
        let g = |i: usize| gx[i] * (fx - (i & 1) as f32) + gy[i] * (fy - (i >> 1) as f32);
        let (wx, wy) = (fade(fx), fade(fy));
        1.5 * mix(mix(g(0), g(1), wx), mix(g(2), g(3), wx), wy)
    }

    /// `uv` 0..1 covers `period` cells of the first octave.
    #[inline]
    pub fn fbm(&mut self, uv: Vec2, period: (i32, i32), octaves: u32, seed: u32) -> f32 {
        let (mut sum, mut amp, mut per) = (0.0, 0.5, period);
        for o in 0..octaves {
            let p = uv * Vec2::new(per.0 as f32, per.1 as f32);
            sum += amp * self.tile(p, per, seed + o * 31);
            per = (per.0 * 2, per.1 * 2);
            amp *= 0.5;
        }
        sum
    }

    /// Distance to the nearest and second nearest cell point, and the nearest cell's random value.
    #[inline]
    pub fn cells(&mut self, uv: Vec2, period: (i32, i32), seed: u32) -> (f32, f32, f32) {
        let p = uv * Vec2::new(period.0 as f32, period.1 as f32);
        let ((x, fx), (y, fy)) = (split(p.x), split(p.y));
        let slot = &mut self.cells[self.next[2] % 4];
        self.next[2] += 1;
        if slot.0 != (x, y, 0, seed) {
            let (x0, y0) = (x.rem_euclid(period.0), y.rem_euclid(period.1));
            slot.0 = (x, y, 0, seed);
            for (i, c) in slot.1.iter_mut().enumerate() {
                let (dx, dy) = (i as i32 % 3 - 1, i as i32 / 3 - 1);
                let h = lattice(wrap(x0, dx, period.0), wrap(y0, dy, period.1), 1, seed);
                *c = (dx as f32 + (h & 0xffff) as f32 / 65536.0, dy as f32 + (h >> 16) as f32 / 65536.0, h);
            }
        }
        let (mut a, mut b, mut id) = (81.0f32, 81.0f32, 0);
        for &(cx, cy, h) in &slot.1 {
            let (u, v) = (cx - fx, cy - fy);
            let d = u * u + v * v;
            if d < a {
                (b, a, id) = (a, d, h);
            } else if d < b {
                b = d;
            }
        }
        (a.sqrt(), b.sqrt(), unit(hash(id ^ 0x77)))
    }
}
