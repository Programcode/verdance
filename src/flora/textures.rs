//! Texture layers, drawn in code.

use super::{TextureArray, Textures, layer};
use glam::{Vec2, Vec3, Vec4};
use rayon::prelude::*;

pub const SIZE: usize = 512;

/// One layer before packing, in linear colour.
pub struct Canvas {
    /// rgb, coverage
    pub color: Vec<Vec4>,
    /// Surface height in pixels of `SIZE`.
    pub height: Vec<f32>,
    pub rough: Vec<f32>,
    pub thick: Vec<f32>,
    /// Extra tangent slope, added to the one from `height`.
    pub slope: Vec<Vec2>,
}

impl Canvas {
    pub fn new(c: Vec3) -> Self {
        let n = SIZE * SIZE;
        Canvas {
            color: vec![c.extend(0.0); n],
            height: vec![0.0; n],
            rough: vec![0.7; n],
            thick: vec![1.0; n],
            slope: vec![Vec2::ZERO; n],
        }
    }
}

pub fn build(_seed: u32) -> Textures {
    let layers: Vec<_> = (0..layer::COUNT)
        .into_par_iter()
        .map(|l| {
            let mut c = Canvas::new(Vec3::new(0.05, 0.09, 0.02));
            let solid = l < layer::FIRST_LEAF;
            if solid {
                c.color.fill(Vec4::new(0.08, 0.06, 0.04, 1.0));
            } else {
                for (i, p) in c.color.iter_mut().enumerate() {
                    let q = Vec2::new((i % SIZE) as f32, (i / SIZE) as f32) / SIZE as f32;
                    let w = 0.45 * (q.y * std::f32::consts::PI).sin().sqrt();
                    p.w = ((q.x - 0.5).abs() < w) as u32 as f32;
                    c.thick[i] = 0.4;
                }
            }
            pack(&c, solid)
        })
        .collect();
    let (a, d) = layers.into_iter().unzip();
    Textures {
        albedo: TextureArray {
            size: SIZE as u32,
            layers: a,
        },
        detail: TextureArray {
            size: SIZE as u32,
            layers: d,
        },
    }
}

fn srgb(x: f32) -> u8 {
    let x = x.clamp(0.0, 1.0);
    let y = if x < 0.003_130_8 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    };
    (y * 255.0 + 0.5) as u8
}

type Mips = Vec<Vec<u8>>;

/// Quantizes a canvas and builds both mip chains.
fn pack(c: &Canvas, wrap: bool) -> (Mips, Mips) {
    let n = SIZE;
    let h = |x: i32, y: i32| {
        let f = |v: i32| {
            if wrap {
                v.rem_euclid(n as i32) as usize
            } else {
                v.clamp(0, n as i32 - 1) as usize
            }
        };
        c.height[f(y) * n + f(x)]
    };
    let mut color = c.color.clone();
    if !wrap {
        bleed(&mut color);
    }
    let mut detail: Vec<Vec4> = (0..n * n)
        .map(|i| {
            let (x, y) = ((i % n) as i32, (i / n) as i32);
            let s = Vec2::new(
                h(x + 1, y) - h(x - 1, y),
                h(x, y + 1) - h(x, y - 1),
            ) * 0.5
                - c.slope[i];
            let m = Vec3::new(-s.x, -s.y, 1.0).normalize();
            Vec4::new(m.x, m.y, c.rough[i], c.thick[i])
        })
        .collect();

    let covered = |p: &[Vec4], k: f32| {
        p.iter().filter(|c| c.w * k > 0.5).count() as f32 / p.len() as f32
    };
    let target = covered(&color, 1.0);
    let (mut a, mut d) = (Mips::new(), Mips::new());
    let mut size = n;
    loop {
        // Scale alpha so the same share of the picture passes the test at every size.
        let mut k = 1.0;
        if !wrap && size < n {
            let (mut lo, mut hi) = (0.25, 8.0);
            for _ in 0..14 {
                k = (lo + hi) * 0.5;
                if covered(&color, k) < target {
                    lo = k;
                } else {
                    hi = k;
                }
            }
        }
        a.push(
            color
                .iter()
                .flat_map(|p| {
                    let w = if wrap { 1.0 } else { (p.w * k).min(1.0) };
                    [srgb(p.x), srgb(p.y), srgb(p.z), (w * 255.0 + 0.5) as u8]
                })
                .collect(),
        );
        d.push(
            detail
                .iter()
                .flat_map(|p| {
                    let u = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    [u(p.x * 0.5 + 0.5), u(p.y * 0.5 + 0.5), u(p.z), u(p.w)]
                })
                .collect(),
        );
        if size == 1 {
            return (a, d);
        }
        // Colour is weighted by coverage so the background never leaks in.
        let half = |src: &[Vec4], weigh: bool| -> Vec<Vec4> {
            let m = size / 2;
            (0..m * m)
                .map(|i| {
                    let (x, y) = (i % m * 2, i / m * 2);
                    let q = [
                        src[y * size + x],
                        src[y * size + x + 1],
                        src[(y + 1) * size + x],
                        src[(y + 1) * size + x + 1],
                    ];
                    if weigh {
                        let w: f32 = q.iter().map(|c| c.w + 1e-3).sum();
                        let rgb: Vec3 = q.iter().map(|c| c.truncate() * (c.w + 1e-3)).sum();
                        (rgb / w).extend(q.iter().map(|c| c.w).sum::<f32>() * 0.25)
                    } else {
                        q.iter().sum::<Vec4>() * 0.25
                    }
                })
                .collect()
        };
        color = half(&color, !wrap);
        detail = half(&detail, false);
        size /= 2;
    }
}

/// Spreads leaf colour into the empty pixels around it.
fn bleed(c: &mut [Vec4]) {
    let n = SIZE;
    let mut known: Vec<bool> = c.iter().map(|p| p.w > 0.02).collect();
    if !known.iter().any(|&k| k) {
        return;
    }
    let mut step = 1;
    // Coarse to fine would be smoother; a few growing steps are enough for filtering.
    while step < n {
        let (src, was) = (c.to_vec(), known.clone());
        for y in 0..n {
            for x in 0..n {
                let i = y * n + x;
                if was[i] {
                    continue;
                }
                let (mut sum, mut k) = (Vec3::ZERO, 0.0);
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (u, v) = (x as i32 + dx * step as i32, y as i32 + dy * step as i32);
                    if u >= 0 && v >= 0 && u < n as i32 && v < n as i32 {
                        let j = v as usize * n + u as usize;
                        if was[j] {
                            sum += src[j].truncate();
                            k += 1.0;
                        }
                    }
                }
                if k > 0.0 {
                    c[i] = (sum / k).extend(c[i].w);
                    known[i] = true;
                }
            }
        }
        step *= 2;
    }
}
