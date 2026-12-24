//! Height grids with coarser copies of themselves: flat squares and a cube wrapped around the planet.

use glam::DVec3;
use rayon::prelude::*;

/// Weights of a cubic B-spline: smooth to the second derivative, so slopes have no visible grid lines.
#[inline]
fn weights(t: f32) -> [f32; 4] {
    let t2 = t * t;
    let t3 = t2 * t;
    let u = 1.0 - t;
    [u * u * u / 6.0, (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0, (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0, t3 / 6.0]
}

/// Value and derivative per cell at cell coordinates (x, y), where cell centres sit on whole numbers.
#[inline]
fn spline(data: &[f32], stride: usize, x: f64, y: f64) -> (f32, f32, f32) {
    let corner = corner(stride, x, y);
    blend(&data[corner.1 as usize * stride + corner.0 as usize..], stride, corner, x, y)
}

/// The lowest of the 4x4 cells around (x, y) in a grid of `n` cells a side.
#[inline]
fn corner(n: usize, x: f64, y: f64) -> (f64, f64) {
    let max = (n - 4) as f64;
    ((x.floor() - 1.0).clamp(0.0, max), (y.floor() - 1.0).clamp(0.0, max))
}

/// Blends the 4x4 cells that `data` starts with.
#[inline]
fn blend(data: &[f32], stride: usize, (fx, fy): (f64, f64), x: f64, y: f64) -> (f32, f32, f32) {
    let (tx, ty) = ((x - fx - 1.0).clamp(0.0, 1.0) as f32, (y - fy - 1.0).clamp(0.0, 1.0) as f32);
    let (wx, wy) = (weights(tx), weights(ty));
    let d = |t: f32| {
        let u = 1.0 - t;
        [-0.5 * u * u, 1.5 * t * t - 2.0 * t, -1.5 * t * t + t + 0.5, 0.5 * t * t]
    };
    let (dx, dy) = (d(tx), d(ty));
    let (mut v, mut gx, mut gy) = (0.0, 0.0, 0.0);
    for r in 0..4 {
        let row: &[f32; 4] = data[r * stride..][..4].try_into().unwrap();
        let a = row[0] * wx[0] + row[1] * wx[1] + row[2] * wx[2] + row[3] * wx[3];
        let b = row[0] * dx[0] + row[1] * dx[1] + row[2] * dx[2] + row[3] * dx[3];
        v += a * wy[r];
        gx += b * wy[r];
        gy += a * dy[r];
    }
    (v, gx, gy)
}

/// Picks the copy whose cells are about half of `min_wavelength`.
#[inline]
pub fn level_for(cell: f64, min_wavelength: f64, levels: usize) -> usize {
    let mut l = 0;
    let mut c = cell * 4.0;
    while c <= min_wavelength && l + 1 < levels {
        c *= 2.0;
        l += 1;
    }
    l
}

/// A square of `n * n` cells centred on (0, 0).
pub struct Square {
    pub n: usize,
    pub cell: f64,
    pub levels: Vec<Vec<f32>>,
}

impl Square {
    pub fn new(n: usize, cell: f64, data: Vec<f32>, levels: usize) -> Self {
        assert_eq!(data.len(), n * n);
        let mut s = Self { n, cell, levels: vec![data] };
        for l in 1..levels {
            let half = halve(&s.levels[l - 1], n >> (l - 1));
            s.levels.push(half);
        }
        s
    }

    pub fn half(&self) -> f64 {
        self.n as f64 * self.cell * 0.5
    }

    /// Value and slope (per metre) at metres (x, y).
    #[inline]
    pub fn sample(&self, x: f64, y: f64, level: usize) -> (f32, f32, f32) {
        let n = self.n >> level;
        let inv = 1.0 / (self.cell * (1u32 << level) as f64);
        let c = n as f64 * 0.5 - 0.5;
        let (v, gx, gy) = spline(&self.levels[level], n, x * inv + c, y * inv + c);
        (v, gx * inv as f32, gy * inv as f32)
    }
}

/// A `Square` without coarser copies that holds the same value over most of its area. Blocks where nothing changes are
/// kept once.
pub struct Sparse {
    n: usize,
    cell: f64,
    /// Where each block begins in `data`.
    blocks: Vec<u32>,
    data: Vec<f32>,
}

/// Cells along a block, and along what is kept of it, so that all 4x4 cells of any place lie in one.
const BLOCK: usize = 64;
const KEPT: usize = BLOCK + 3;

impl Sparse {
    pub fn new(n: usize, cell: f64, dense: &[f32]) -> Self {
        assert_eq!(dense.len(), n * n);
        let mut s = Self { n, cell, blocks: Vec::new(), data: Vec::new() };
        let mut even = std::collections::HashMap::new();
        for (y, x) in (0..n).step_by(BLOCK).flat_map(|y| (0..n).step_by(BLOCK).map(move |x| (y, x))) {
            let at = |i: usize| dense[(y + i / KEPT).min(n - 1) * n + (x + i % KEPT).min(n - 1)];
            let begin = s.data.len() as u32;
            let first = at(0).to_bits();
            let same = (0..KEPT * KEPT).all(|i| at(i).to_bits() == first);
            let kept = if same { *even.entry(first).or_insert(begin) } else { begin };
            if kept == begin {
                s.data.extend((0..KEPT * KEPT).map(at));
            }
            s.blocks.push(kept);
        }
        s.data.shrink_to_fit();
        s
    }

    /// The value at metres (x, y), to the last bit what a `Square` gives.
    #[inline]
    pub fn sample(&self, x: f64, y: f64) -> f32 {
        let inv = 1.0 / self.cell;
        let c = self.n as f64 * 0.5 - 0.5;
        let (x, y) = (x * inv + c, y * inv + c);
        let corner = corner(self.n, x, y);
        let (cx, cy) = (corner.0 as usize, corner.1 as usize);
        let block = self.blocks[cy / BLOCK * self.n.div_ceil(BLOCK) + cx / BLOCK] as usize;
        blend(&self.data[block + cy % BLOCK * KEPT + cx % BLOCK..], KEPT, corner, x, y).0
    }
}

/// Averages 2x2 blocks.
pub fn halve(data: &[f32], n: usize) -> Vec<f32> {
    let h = n / 2;
    let mut out = vec![0.0; h * h];
    out.par_chunks_mut(h).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = 2 * y * n + 2 * x;
            *o = 0.25 * (data[i] + data[i + 1] + data[i + n] + data[i + n + 1]);
        }
    });
    out
}

/// Doubles resolution with a smooth curve through the coarse cells.
pub fn double(data: &[f32], n: usize) -> Vec<f32> {
    let m = n * 2;
    let mut out = vec![0.0; m * m];
    out.par_chunks_mut(m).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            *o = spline(data, n, x as f64 * 0.5 - 0.25, y as f64 * 0.5 - 0.25).0;
        }
    });
    out
}

const PAD: usize = 6;
/// Width of the blend across cube edges, in cells on each side.
const SEAM: f64 = 2.0;

const AXES: [[DVec3; 3]; 6] = [
    [DVec3::X, DVec3::Y, DVec3::Z],
    [DVec3::NEG_X, DVec3::Z, DVec3::Y],
    [DVec3::Y, DVec3::Z, DVec3::X],
    [DVec3::NEG_Y, DVec3::X, DVec3::Z],
    [DVec3::Z, DVec3::X, DVec3::Y],
    [DVec3::NEG_Z, DVec3::Y, DVec3::X],
];

const TO_ANGLE: f64 = 4.0 / std::f64::consts::PI;

pub fn face_dir(face: usize, a: f64, b: f64) -> DVec3 {
    let [n, u, v] = AXES[face];
    (n + u * (a / TO_ANGLE).tan() + v * (b / TO_ANGLE).tan()).normalize()
}

/// Position on a face as -1..1 (beyond that when the direction belongs to a neighbour).
#[inline]
pub fn on_face(face: usize, dir: DVec3) -> (f64, f64) {
    let [n, u, v] = AXES[face];
    let w = 1.0 / dir.dot(n);
    ((dir.dot(u) * w).atan() * TO_ANGLE, (dir.dot(v) * w).atan() * TO_ANGLE)
}

#[inline]
pub fn main_face(dir: DVec3) -> usize {
    let a = dir.abs();
    if a.x >= a.y && a.x >= a.z {
        (dir.x < 0.0) as usize
    } else if a.y >= a.z {
        2 + (dir.y < 0.0) as usize
    } else {
        4 + (dir.z < 0.0) as usize
    }
}

/// Six faces of `n * n` cells wrapped around the planet.
pub struct Cube {
    pub n: usize,
    /// Per level: six padded faces after each other.
    levels: Vec<Vec<f32>>,
}

impl Cube {
    /// `data` holds six unpadded faces after each other.
    pub fn new(n: usize, data: &[f32], levels: usize) -> Self {
        let mut out = Vec::new();
        let mut data = data.to_vec();
        let mut m = n;
        for l in 0..levels {
            out.push(pad(&data, m));
            if l + 1 < levels {
                data = Self::averaged(&data, m, 1);
                m /= 2;
            }
        }
        Self { n, levels: out }
    }

    pub fn levels(&self) -> usize {
        self.levels.len()
    }

    /// Six faces averaged down `times` times.
    pub fn averaged(data: &[f32], n: usize, times: u32) -> Vec<f32> {
        let mut data = data.to_vec();
        for t in 0..times {
            let m = n >> t;
            data = data.chunks(m * m).flat_map(|f| halve(f, m)).collect();
        }
        data
    }

    #[inline]
    fn one(&self, face: usize, a: f64, b: f64, level: usize) -> f32 {
        let n = self.n >> level;
        let stride = n + 2 * PAD;
        let scale = n as f64 * 0.5;
        let o = scale - 0.5 + PAD as f64;
        spline(&self.levels[level][face * stride * stride..][..stride * stride], stride, a * scale + o, b * scale + o).0
    }

    /// Smooth value at a direction. Near cube edges it blends the faces that meet there, so both sides agree exactly.
    #[inline]
    pub fn sample(&self, dir: DVec3, level: usize) -> f32 {
        let n = self.n >> level;
        let main = main_face(dir);
        let (a, b) = on_face(main, dir);
        let seam = 2.0 * SEAM / n as f64;
        if a.abs().max(b.abs()) < 1.0 - seam {
            return self.one(main, a, b, level);
        }
        let (mut sum, mut total) = (0.0, 0.0);
        for face in 0..6 {
            if dir.dot(AXES[face][0]) < 0.4 {
                continue;
            }
            let (a, b) = on_face(face, dir);
            let w = |a: f64| super::noise::smoothstep(1.0 + seam, 1.0 - seam, a.abs());
            let w = (w(a) * w(b)) as f32;
            if w > 0.0 {
                sum += w * self.one(face, a, b, level);
                total += w;
            }
        }
        sum / total
    }
}

/// Copies a margin around each face from its neighbours.
fn pad(data: &[f32], n: usize) -> Vec<f32> {
    let s = n + 2 * PAD;
    let mut out = vec![0.0; 6 * s * s];
    out.par_chunks_mut(s).enumerate().for_each(|(row, line)| {
        let (face, y) = (row / s, row % s);
        for (x, o) in line.iter_mut().enumerate() {
            let (cx, cy) = (x as i64 - PAD as i64, y as i64 - PAD as i64);
            let inside = |c: i64| c >= 0 && c < n as i64;
            *o = if inside(cx) && inside(cy) {
                data[face * n * n + cy as usize * n + cx as usize]
            } else {
                let c = |c: i64| (c as f64 + 0.5) * 2.0 / n as f64 - 1.0;
                let dir = face_dir(face, c(cx), c(cy));
                let f = main_face(dir);
                let (a, b) = on_face(f, dir);
                let g = |a: f64| ((a + 1.0) * 0.5 * n as f64 - 0.5).clamp(0.0, n as f64 - 1.0);
                let (gx, gy) = (g(a), g(b));
                let (ix, iy) = ((gx as usize).min(n - 2), (gy as usize).min(n - 2));
                let (tx, ty) = ((gx - ix as f64) as f32, (gy - iy as f64) as f32);
                let at = |x: usize, y: usize| data[f * n * n + y * n + x];
                let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
                l(l(at(ix, iy), at(ix + 1, iy), tx), l(at(ix, iy + 1), at(ix + 1, iy + 1), tx), ty)
            };
        }
    });
    out
}
