//! Texture layers, drawn in code.

use super::paint::Canvas;
use super::{TextureArray, Textures, ground, layer, leaves};
use glam::{Vec2, Vec3, Vec4};
use rayon::prelude::*;

/// Pixels along each side of a layer.
pub const SIZE: usize = 1024;

pub fn build(seed: u32) -> Textures {
    let layers: Vec<_> = (0..layer::COUNT)
        .into_par_iter()
        .map(|l| {
            let s = seed.wrapping_mul(131).wrapping_add(l * 977);
            let solid = l < layer::FIRST_LEAF;
            let canvas = match l {
                layer::BARK => ground::bark(s),
                layer::BARK_SMOOTH => ground::bark_smooth(s),
                layer::BARK_FERN => ground::bark_fern(s),
                layer::MOSS => ground::moss(s),
                layer::ROCK => ground::rock(s),
                layer::WOOD => ground::wood(s),
                layer::SPRAY => leaves::spray(s),
                layer::CLUMP => leaves::clump(s),
                layer::SPRAY_FINE => leaves::spray_fine(s),
                layer::CLUMP_FINE => leaves::clump_fine(s),
                layer::FROND => leaves::frond(s),
                layer::PINNA => leaves::pinna(s),
                layer::BROAD => leaves::broad(s),
                layer::GRASS => leaves::grass(s),
                layer::VINE => leaves::vine(s),
                layer::ACCENT => leaves::accent(s),
                layer::SPRAY_NARROW => leaves::spray_narrow(s),
                layer::CARPET => leaves::carpet(s),
                layer::SPRAY_EMBER => leaves::spray_ember(s),
                layer::FUNGUS => leaves::fungus(s),
                _ => leaves::pad(s),
            };
            pack(canvas, solid)
        })
        .collect();
    let (a, d) = layers.into_iter().unzip();
    Textures {
        albedo: TextureArray {
            size: SIZE as u32,
            layers: a,
        },
        detail: TextureArray {
            size: SIZE as u32 / 2,
            layers: d,
        },
    }
}

/// Linear 0..1 to sRGB bytes, by table.
struct Srgb(Vec<u8>);

impl Srgb {
    fn new() -> Self {
        let f = |x: f32| {
            if x < 0.003_130_8 {
                x * 12.92
            } else {
                1.055 * x.powf(1.0 / 2.4) - 0.055
            }
        };
        // Indexed by square root, which keeps dark tones apart.
        Srgb((0..2048).map(|i| (f((i as f32 / 2047.0).powi(2)) * 255.0 + 0.5) as u8).collect())
    }
    fn get(&self, x: f32) -> u8 {
        self.0[(x.clamp(0.0, 1.0).sqrt() * 2047.0 + 0.5) as usize]
    }
}

type Mips = Vec<Vec<u8>>;

/// Quantizes a canvas and builds both mip chains. The one with the bumps starts at half the size,
/// which looks the same for a quarter of the memory.
fn pack(c: Canvas, wrap: bool) -> (Mips, Mips) {
    let n = SIZE;
    let srgb = Srgb::new();
    let Canvas { mut color, height, rough, mut thick, slope } = c;
    if !wrap {
        bleed(&mut color);
    }
    // Normal and roughness together.
    let mut bumps = Vec::with_capacity(n * n);
    let beside = |i: usize| if wrap { ((i + n - 1) % n, (i + 1) % n) } else { (i.saturating_sub(1), (i + 1).min(n - 1)) };
    for y in 0..n {
        let (above, below) = beside(y);
        let row = |y: usize| &height[y * n..][..n];
        let (above, here, below) = (row(above), row(y), row(below));
        for x in 0..n {
            let (left, right) = beside(x);
            let i = y * n + x;
            let s = Vec2::new(here[right] - here[left], below[x] - above[x]) * 0.5 * n as f32 + slope[i];
            bumps.push(Vec3::new(-s.x, -s.y, 1.0).normalize().extend(rough[i]));
        }
    }

    let target = color.iter().filter(|c| c.w > 0.5).count() as f32 / color.len() as f32;
    let (mut a, mut d) = (Mips::new(), Mips::new());
    let mut size = n;
    loop {
        // Scale alpha so the same share of the picture passes the test at every size.
        let mut k = 1.0;
        if !wrap && size < n {
            let mut alpha: Vec<f32> = color.iter().map(|c| c.w).collect();
            let want = (target * alpha.len() as f32).round() as usize;
            if want > 0 && want < alpha.len() {
                let (_, cut, _) = alpha.select_nth_unstable_by(want, |a, b| b.total_cmp(a));
                k = (0.5 / cut.max(0.06)).clamp(0.5, 8.0);
            }
        }
        let mut bytes = vec![0u8; size * size * 4];
        for (out, p) in bytes.chunks_exact_mut(4).zip(&color) {
            let w = if wrap { 1.0 } else { (p.w * k).min(1.0) };
            out.copy_from_slice(&[srgb.get(p.x), srgb.get(p.y), srgb.get(p.z), (w * 255.0 + 0.5) as u8]);
        }
        a.push(bytes);
        // Where averaged normals disagree the surface is rough, not smooth: far leaves must not glint.
        if size < n {
            let mut bytes = vec![0u8; size * size * 4];
            for ((out, p), thick) in bytes.chunks_exact_mut(4).zip(&bumps).zip(&thick) {
                let u = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                let n = p.truncate();
                let len = n.length().max(0.2);
                let rough = (p.w * p.w + 1.6 * (1.0 - len)).sqrt();
                let n = n / len;
                out.copy_from_slice(&[u(n.x * 0.5 + 0.5), u(n.y * 0.5 + 0.5), u(rough), u(*thick)]);
            }
            d.push(bytes);
        }
        if size == 1 {
            return (a, d);
        }
        // Colour is weighted by coverage so the background never leaks in.
        halve(&mut color, size, |q| {
            if wrap {
                return (q[0] + q[1] + q[2] + q[3]) * 0.25;
            }
            let w: f32 = q.iter().map(|c| c.w + 1e-3).sum();
            let rgb: Vec3 = q.iter().map(|c| c.truncate() * (c.w + 1e-3)).sum();
            (rgb / w).extend(q.iter().map(|c| c.w).sum::<f32>() * 0.25)
        });
        halve(&mut bumps, size, |q| (q[0] + q[1] + q[2] + q[3]) * 0.25);
        halve(&mut thick, size, |q| (q[0] + q[1] + q[2] + q[3]) * 0.25);
        size /= 2;
    }
}

/// Turns a picture `size` pixels wide into one half as wide, in place.
fn halve<T: Copy>(v: &mut Vec<T>, size: usize, mean: impl Fn([T; 4]) -> T) {
    let m = size / 2;
    for i in 0..m * m {
        let j = i / m * 2 * size + i % m * 2;
        v[i] = mean([v[j], v[j + 1], v[j + size], v[j + size + 1]]);
    }
    v.truncate(m * m);
}

/// Spreads leaf colour into the empty pixels around it, from ever coarser averages.
fn bleed(c: &mut [Vec4]) {
    let mut levels: Vec<Vec<Vec4>> = vec![c.iter().map(|p| (p.truncate() * p.w).extend(p.w)).collect()];
    let mut size = SIZE;
    while size > 1 {
        let (src, m) = (levels.last().unwrap(), size / 2);
        let next = (0..m * m)
            .map(|i| {
                let j = i / m * 2 * size + i % m * 2;
                src[j] + src[j + 1] + src[j + size] + src[j + size + 1]
            })
            .collect();
        levels.push(next);
        size = m;
    }
    for (i, p) in c.iter_mut().enumerate() {
        if p.w > 0.5 {
            continue;
        }
        let (x, y) = (i % SIZE, i / SIZE);
        let near = (levels.iter().enumerate())
            .map(|(l, v)| v[(y >> l) * (SIZE >> l) + (x >> l)])
            .find(|v| v.w > 0.3);
        if let Some(v) = near {
            let rgb = v.truncate() / v.w;
            *p = rgb.lerp(p.truncate(), p.w).extend(p.w);
        }
    }
}
