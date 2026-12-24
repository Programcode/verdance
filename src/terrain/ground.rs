//! Close-up ground, drawn in code at startup: small repeating tiles of rock, soil, moss and so on.

use crate::gpu::Gpu;
use glam::{Vec2, Vec3, vec3};
use crate::planet::cache;
use crate::session::timed;
use rayon::prelude::*;

const N: usize = 512;
const LAYERS: u32 = 13;

/// One material before it becomes textures. Heights are metres.
struct Patch {
    height: Vec<f32>,
    color: Vec<Vec3>,
    rough: Vec<f32>,
    /// Metres covered by the whole tile.
    period: f32,
}

pub struct GroundTextures {
    pub color: wgpu::TextureView,
    pub shape: wgpu::TextureView,
}

pub fn create(gpu: &Gpu) -> GroundTextures {
    let painted = painted();
    let mut painted = &painted[..];
    let array = |label, format| {
        gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: LAYERS },
            mip_level_count: N.ilog2() + 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    };
    let color = array("ground colour", wgpu::TextureFormat::Rgba8UnormSrgb);
    let shape = array("ground shape", wgpu::TextureFormat::Rgba8Unorm);
    for layer in 0..LAYERS {
        for level in 0..=N.ilog2() {
            let side = N as u32 >> level;
            for texture in [&color, &shape] {
                let (data, rest) = painted.split_at((side * side * 4) as usize);
                painted = rest;
                gpu.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture,
                        mip_level: level,
                        origin: wgpu::Origin3d { x: 0, y: 0, z: layer },
                        aspect: wgpu::TextureAspect::All,
                    },
                    data,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: None },
                    wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                );
            }
        }
    }
    let view = |t: wgpu::Texture| {
        t.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        })
    };
    GroundTextures { color: view(color), shape: view(shape) }
}

/// All of it, in the order it goes to the graphics card. Painting keeps every core busy for a second or two, so it is
/// kept for the next start.
fn painted() -> Vec<u8> {
    let name = cache::name("ground", 1, &[include_str!("ground.rs"), include_str!("../planet/noise.rs")]);
    let long = LAYERS as usize * 2 * 4 * (0..=N.ilog2()).map(|level| (N >> level).pow(2)).sum::<usize>();
    let sum = |bytes: &[u8]| {
        let mut sum = flate2::Crc::new();
        sum.update(bytes);
        sum.sum().to_le_bytes()
    };
    // Nothing if it is damaged or cut short.
    let whole = |file: &[u8]| file.split_last_chunk::<4>().filter(|(bytes, end)| bytes.len() == long && sum(bytes) == **end).map(|(bytes, _)| bytes.to_vec());
    if let Some((bytes, _)) = timed("reading the ground textures", || cache::find(&name, whole)) {
        return bytes;
    }
    let makers: [fn() -> Patch; LAYERS as usize] = [rock, soil, moss, litter, stones, snow, sand, canopy, roots, afloat, dust, crust, rubble];
    let layers: Vec<_> = timed("painting the ground textures", || makers.par_iter().map(|make| mips(make())).collect());
    let mut bytes = layers.iter().flatten().flat_map(|(color, shape)| [color, shape]).flat_map(|level| bytemuck::cast_slice(level)).copied().collect::<Vec<u8>>();
    bytes.extend(sum(&bytes));
    cache::replace("ground", &name, &bytes);
    bytes
}

type Level = (Vec<[u8; 4]>, Vec<[u8; 4]>);

/// Colour with height in alpha, then normal xy, roughness and occlusion, for every mip.
fn mips(p: Patch) -> Vec<Level> {
    let texel = p.period / N as f32;
    let (lo, hi) = p.height.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
    let soft = blur(&p.height, 10);
    let mut color: Vec<[f32; 4]> = Vec::with_capacity(N * N);
    let mut shape: Vec<[f32; 4]> = Vec::with_capacity(N * N);
    for y in 0..N {
        for x in 0..N {
            let k = y * N + x;
            let h = |x: usize, y: usize| p.height[(y % N) * N + x % N];
            let dx = (h(x + 1, y) - h(x + N - 1, y)) / (2.0 * texel);
            let dy = (h(x, y + 1) - h(x, y + N - 1)) / (2.0 * texel);
            let n = vec3(-dx, -dy, 1.0).normalize();
            let sunk = (soft[k] - p.height[k]) / (hi - lo).max(1e-4);
            color.push([p.color[k].x, p.color[k].y, p.color[k].z, (p.height[k] - lo) / (hi - lo).max(1e-4)]);
            shape.push([n.x, n.y, p.rough[k], (1.0 - 2.2 * sunk.max(0.0)).clamp(0.15, 1.0)]);
        }
    }
    let srgb = |v: f32| if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut out = Vec::new();
    let mut side = N;
    loop {
        out.push((
            color.iter().map(|c| [byte(srgb(c[0])), byte(srgb(c[1])), byte(srgb(c[2])), byte(c[3])]).collect(),
            shape
                .iter()
                .map(|s| [byte(s[0] * 0.5 + 0.5), byte(s[1] * 0.5 + 0.5), byte(s[2]), byte(s[3])])
                .collect(),
        ));
        if side == 1 {
            return out;
        }
        (color, shape) = (halve(&color, side), halve(&shape, side));
        side /= 2;
    }
}

fn halve(image: &[[f32; 4]], side: usize) -> Vec<[f32; 4]> {
    let half = side / 2;
    (0..half * half)
        .map(|k| {
            let i = (k / half * 2) * side + k % half * 2;
            std::array::from_fn(|c| (image[i][c] + image[i + 1][c] + image[i + side][c] + image[i + side + 1][c]) / 4.0)
        })
        .collect()
}

fn blur(image: &[f32], radius: usize) -> Vec<f32> {
    let pass = |src: &[f32], sx: usize, sy: usize| -> Vec<f32> {
        (0..N * N)
            .map(|k| {
                let (x, y) = (k % N, k / N);
                let sum: f32 = (0..=2 * radius)
                    .map(|i| src[(y + (i + N - radius) * sy) % N * N + (x + (i + N - radius) * sx) % N])
                    .sum();
                sum / (2 * radius + 1) as f32
            })
            .collect()
    };
    pass(&pass(image, 1, 0), 0, 1)
}

fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut n = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    n = (n ^ (n >> 15)).wrapping_mul(0x2C1B_3C6D);
    n = (n ^ (n >> 12)).wrapping_mul(0x297A_2D39);
    n ^ (n >> 15)
}

/// An even random number 0..1 for a place.
pub(super) fn chance(x: i32, y: i32, seed: u32) -> f32 {
    unit(hash(x, y, seed))
}

fn unit(n: u32) -> f32 {
    (n >> 8) as f32 / (1 << 24) as f32
}

/// Gradient noise that repeats every `cells`, about -1..1. `p` runs 0..1 over the tile.
fn noise(p: Vec2, cells: i32, seed: u32) -> f32 {
    let p = p * cells as f32;
    let c = p.floor();
    let f = p - c;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let g = |x: i32, y: i32| {
        let a = unit(hash((c.x as i32 + x).rem_euclid(cells), (c.y as i32 + y).rem_euclid(cells), seed)) * 6.2832;
        Vec2::from_angle(a).dot(f - Vec2::new(x as f32, y as f32))
    };
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    mix(mix(g(0, 0), g(1, 0), u.x), mix(g(0, 1), g(1, 1), u.x), u.y) * 1.5
}

fn fbm(p: Vec2, cells: i32, octaves: u32, seed: u32) -> f32 {
    (0..octaves).map(|i| noise(p, cells << i, seed + i * 101) * 0.5f32.powi(i as i32 + 1)).sum()
}

/// Distance to the nearest and second nearest scattered point, in cells, and the nearest one's number.
fn cells(p: Vec2, count: i32, seed: u32) -> (f32, f32, u32) {
    let p = p * count as f32;
    let c = p.floor();
    let (mut near, mut second, mut id) = (9.0f32, 9.0f32, 0);
    for y in -1..=1 {
        for x in -1..=1 {
            let cell = c + Vec2::new(x as f32, y as f32);
            let h = hash((cell.x as i32).rem_euclid(count), (cell.y as i32).rem_euclid(count), seed);
            let point = cell + Vec2::new(unit(h), unit(h.wrapping_mul(0x9E37_79B1))) * 0.9 + 0.05;
            let d = point.distance(p);
            if d < near {
                (second, near, id) = (near, d, h);
            } else {
                second = second.min(d);
            }
        }
    }
    (near, second, id)
}

fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Patch {
    fn new(period: f32, f: impl Fn(Vec2) -> (f32, Vec3, f32)) -> Self {
        let mut p = Self { height: vec![], color: vec![], rough: vec![], period };
        for k in 0..N * N {
            let (h, c, r) = f(Vec2::new((k % N) as f32 + 0.5, (k / N) as f32 + 0.5) / N as f32);
            p.height.push(h);
            p.color.push(c.max(Vec3::splat(0.002)));
            p.rough.push(r);
        }
        p
    }

    /// Lay an object on the pile. `f` takes its own coordinates (-1..1 across `size` metres) and
    /// returns height above its resting level, colour and roughness, or nothing outside its outline.
    fn stamp(&mut self, at: Vec2, size: Vec2, angle: f32, f: impl Fn(Vec2) -> Option<(f32, Vec3, f32)>) {
        let px = N as f32 / self.period;
        let reach = (size.length() * px).ceil() as i32;
        let (cx, cy) = ((at.x * px) as i32, (at.y * px) as i32);
        let base = self.height[(cy.rem_euclid(N as i32) as usize) * N + cx.rem_euclid(N as i32) as usize];
        let turn = Vec2::from_angle(-angle);
        for y in -reach..=reach {
            for x in -reach..=reach {
                let local = turn.rotate(Vec2::new(x as f32, y as f32) / px) / size;
                if local.x.abs() > 1.0 || local.y.abs() > 1.0 {
                    continue;
                }
                let Some((h, c, r)) = f(local) else { continue };
                let k = (cy + y).rem_euclid(N as i32) as usize * N + (cx + x).rem_euclid(N as i32) as usize;
                if base + h > self.height[k] {
                    self.height[k] = base + h;
                    self.color[k] = c;
                    self.rough[k] = r;
                }
            }
        }
    }

    fn scatter(&self, count: u32, seed: u32) -> impl Iterator<Item = (Vec2, [f32; 5], u32)> + use<> {
        let period = self.period;
        (0..count).map(move |i| {
            let r = |k: i32| unit(hash(i as i32, k, seed));
            (Vec2::new(r(0), r(1)) * period, [r(2), r(3), r(4), r(5), r(6)], hash(i as i32, 9, seed))
        })
    }
}

fn rock() -> Patch {
    Patch::new(4.0, |p| {
        let warp = p + Vec2::new(fbm(p, 3, 5, 11), fbm(p, 3, 5, 12)) * 0.16;
        let bulk = fbm(warp, 3, 7, 1);
        // Broken edges: sharp ridges at several sizes, each rougher where the last one stood proud.
        let (mut broken, mut amp, mut carry) = (0.0, 0.5, 1.0f32);
        for i in 0..5 {
            let r = 1.0 - (noise(warp, 4 << i, 20 + i) * 1.7).abs().min(1.0);
            broken += r * r * amp * carry;
            carry = (r * 1.6).min(1.0);
            amp *= 0.52;
        }
        // Long joints in two leaning sets, open here and closed there.
        let joint = |a: i32, b: i32, seed: u32| {
            let across = (p.x * a as f32 + p.y * b as f32) + fbm(p, 4, 4, seed) * 0.8;
            let open = smooth(0.0, 0.3, fbm(p, 4, 3, seed + 1));
            (1.0 - smooth(0.0, 0.05, (across - across.round()).abs())) * open
        };
        let crack = joint(3, 1, 30).max(joint(-1, 4, 33) * 0.8);
        let grain = fbm(p, 64, 3, 5);
        let h = bulk * 0.14 + broken * 0.13 - crack * 0.05 + grain * 0.010;
        let tone = 0.15 + 0.6 * bulk + 0.65 * broken + 0.3 * grain;
        let mut color = vec3(0.120, 0.098, 0.080).lerp(vec3(0.42, 0.335, 0.235), tone.clamp(0.0, 1.0));
        color = color.lerp(vec3(0.32, 0.165, 0.08), 0.45 * smooth(0.02, 0.35, fbm(p, 5, 5, 6)));
        // Pale lichen in rounded patches.
        let lichen = smooth(0.14, 0.2, fbm(warp, 9, 5, 7) + 0.1 * bulk);
        color = color.lerp(vec3(0.33, 0.34, 0.27), 0.35 * lichen);
        (h, color * (1.0 - 0.7 * crack), 0.84 - 0.08 * grain)
    })
}

fn soil() -> Patch {
    let mut p = Patch::new(2.0, |p| {
        let clods = fbm(p, 7, 6, 21);
        let crumbs = fbm(p, 48, 3, 22);
        let h = clods * 0.05 + crumbs * 0.014;
        let color = vec3(0.040, 0.027, 0.017).lerp(vec3(0.115, 0.078, 0.048), (0.45 + clods + crumbs * 0.5).clamp(0.0, 1.0));
        (h, color, 0.93)
    });
    for (at, r, _) in p.scatter(260, 23) {
        let size = 0.006 + 0.022 * r[0].powi(3);
        let tone = vec3(0.17, 0.15, 0.13) * (0.5 + r[1]);
        p.stamp(at, Vec2::new(size, size * (0.6 + 0.4 * r[2])), r[3] * 6.3, |q| {
            let d = q.length_squared();
            (d < 1.0).then(|| ((1.0 - d).sqrt() * size * 0.7, tone, 0.75))
        });
    }
    for (at, r, _) in p.scatter(90, 24) {
        twig(&mut p, at, r);
    }
    p
}

fn twig(p: &mut Patch, at: Vec2, r: [f32; 5]) {
    let long = 0.04 + 0.12 * r[0] * r[0];
    let tone = vec3(0.12, 0.085, 0.055) * (0.5 + r[1]);
    p.stamp(at, Vec2::new(long, 0.02), r[3] * 6.3, |q| {
        let off = (q.y - 0.4 * (q.x * 2.0 + r[2] * 6.0).sin()) / 0.28;
        (off.abs() < 1.0).then(|| (0.008 * (1.0 - off * off).sqrt() + 0.004, tone * (1.0 - 0.3 * off.abs()), 0.85))
    });
}

fn moss() -> Patch {
    let mut p = Patch::new(2.0, |p| {
        let (a, _, id) = cells(p + Vec2::splat(fbm(p, 12, 2, 32) * 0.02), 13, 31);
        let cushion = (1.0 - a * a).max(0.0).sqrt() * (0.5 + 0.5 * unit(id));
        let fuzz = fbm(p, 90, 3, 33);
        let h = cushion * 0.045 + fuzz * 0.012 + fbm(p, 4, 3, 34) * 0.04;
        let color = vec3(0.022, 0.040, 0.008)
            .lerp(vec3(0.095, 0.135, 0.026), (cushion * 0.6 + fuzz * 0.8 + 0.15).clamp(0.0, 1.0))
            .lerp(vec3(0.13, 0.12, 0.03), 0.4 * smooth(0.1, 0.4, fbm(p, 6, 4, 35)));
        (h, color, 0.95)
    });
    // Little upright shoots catch the light.
    for (at, r, _) in p.scatter(5000, 36) {
        let long = 0.010 + 0.018 * r[0];
        let tone = vec3(0.10, 0.15, 0.030) * (0.5 + 0.9 * r[1]);
        p.stamp(at, Vec2::new(long, 0.0045), r[2] * 6.3, |q| {
            (q.y.abs() < 1.0 - q.x.abs()).then(|| (0.006 + 0.010 * (q.x * 0.5 + 0.5), tone * (0.6 + 0.4 * q.x), 0.9))
        });
    }
    p
}

fn litter() -> Patch {
    let mut p = Patch::new(2.0, |p| {
        let h = fbm(p, 5, 4, 41) * 0.03;
        (h - 0.02, vec3(0.030, 0.020, 0.012), 0.95)
    });
    let tones = [
        vec3(0.150, 0.078, 0.030),
        vec3(0.095, 0.052, 0.025),
        vec3(0.200, 0.125, 0.050),
        vec3(0.060, 0.038, 0.022),
        vec3(0.170, 0.060, 0.022),
        vec3(0.120, 0.100, 0.045),
        vec3(0.075, 0.085, 0.030),
    ];
    for (n, (at, r, id)) in p.scatter(3600, 42).enumerate() {
        let long = 0.018 + 0.045 * r[0] * r[0];
        let wide = long * (0.32 + 0.3 * r[1]);
        // The oldest leaves at the bottom of the pile are darkest.
        let age = 0.30 + 0.60 * n as f32 / 3600.0;
        let tone = tones[id as usize % tones.len()].lerp(vec3(0.085, 0.060, 0.038), 0.45 + 0.4 * r[1]) * age * (0.7 + 0.6 * r[4]);
        let curl = (r[3] - 0.3) * 0.02;
        p.stamp(at, Vec2::new(long, wide), r[2] * 6.3, |q| {
            let edge = (1.0 - q.x * q.x).powf(0.8) * (1.0 - 0.25 * q.x);
            let across = q.y / edge.max(0.01);
            if across.abs() > 1.0 {
                return None;
            }
            let rib = 1.0 - smooth(0.0, 0.09, q.y.abs());
            let veins = 1.0 - smooth(0.0, 0.25, ((q.x - q.y.abs() * 0.55) * 7.0).fract().min(0.5) * 2.0);
            let h = 0.004 + curl * across * across + 0.006 * r[1] * q.x * q.x + 0.0012 * rib;
            let c = tone * (1.0 - 0.18 * veins) * (1.0 + 0.5 * rib) * (0.85 + 0.15 * across.abs());
            Some((h, c, 0.62))
        });
    }
    for (at, r, _) in p.scatter(70, 43) {
        twig(&mut p, at, r);
    }
    p
}

fn stones() -> Patch {
    let mut p = Patch::new(2.0, |p| {
        let grit = fbm(p, 60, 3, 51);
        (fbm(p, 6, 3, 52) * 0.02 + grit * 0.006 - 0.04, vec3(0.10, 0.088, 0.07) * (0.8 + grit), 0.9)
    });
    let tones = [vec3(0.22, 0.21, 0.20), vec3(0.13, 0.14, 0.15), vec3(0.28, 0.23, 0.18), vec3(0.17, 0.115, 0.085), vec3(0.30, 0.30, 0.28)];
    for (pass, count) in [(2, 1100), (1, 230), (0, 34)] {
        for (at, r, id) in p.scatter(count, 53 + pass) {
            let size = [0.11, 0.05, 0.02][pass as usize] * (0.6 + 0.8 * r[0]);
            let shape = Vec2::new(size, size * (0.6 + 0.35 * r[1]));
            let tone = tones[id as usize % tones.len()] * (0.7 + 0.5 * r[4]);
            p.stamp(at, shape, r[2] * 6.3, |q| {
                let wobble = 1.0 + 0.10 * noise(q * 0.11 + Vec2::new(r[3], r[4]), 16, id);
                let d = (q.x.abs().powf(2.4) + q.y.abs().powf(2.4)) * wobble;
                if d > 1.0 {
                    return None;
                }
                let speck = noise(q * size * 0.5 + at, 200, id);
                let band = 0.12 * ((q.x * 5.0 + q.y * 3.0 + r[3] * 9.0).sin() * r[1]);
                Some(((1.0 - d).powf(0.55) * size * 0.6 - size * 0.12, tone * (1.0 + 0.25 * speck + band), 0.55))
            });
        }
    }
    p
}

fn snow() -> Patch {
    Patch::new(4.0, |p| {
        let drift = fbm(p, 3, 5, 61);
        let grain = noise(p, 180, 62);
        (drift * 0.09 + grain * 0.003, vec3(0.82, 0.86, 0.92) * (0.97 + 0.06 * drift + 0.03 * grain), 0.6 + 0.2 * grain)
    })
}

fn sand() -> Patch {
    let mut p = Patch::new(2.0, |p| {
        // Soft hollows and washed runs, no rows of ripples.
        let warp = p + Vec2::new(fbm(p, 3, 4, 71), fbm(p, 3, 4, 74)) * 0.22;
        let hollow = fbm(warp, 4, 4, 75);
        let wash = fbm(Vec2::new(warp.x, warp.y), 11, 3, 76);
        let grain = noise(p, 220, 72);
        let tone = 0.45 + 0.35 * grain + 0.7 * hollow + 0.3 * wash;
        let color = vec3(0.20, 0.150, 0.098).lerp(vec3(0.37, 0.295, 0.205), tone.clamp(0.0, 1.0));
        (hollow * 0.030 + wash * 0.008 + grain * 0.0016, color, 0.9)
    });
    // Washed-up grit, twigs and bits of leaf.
    for (at, r, _) in p.scatter(420, 77) {
        let size = 0.004 + 0.012 * r[0].powi(4);
        let tone = vec3(0.16, 0.13, 0.10) * (0.4 + 1.2 * r[1]);
        p.stamp(at, Vec2::new(size, size * (0.5 + 0.5 * r[2])), r[3] * 6.3, |q| {
            let d = q.length_squared();
            (d < 1.0).then(|| ((1.0 - d).sqrt() * size * 0.7, tone, 0.6))
        });
    }
    for (at, r, _) in p.scatter(16, 78) {
        twig(&mut p, at, r);
    }
    p
}

/// Silt that dried in the sun: plates of every size with curled edges, crumbs in the cracks between. 3 m across.
fn crust() -> Patch {
    let mut p = Patch::new(3.0, |p| {
        let warp = p + Vec2::new(fbm(p, 9, 3, 121), fbm(p, 9, 3, 122)) * 0.045;
        let (near, second, id) = cells(warp, 11, 123);
        let (small, next, _) = cells(warp, 27, 124);
        // Only some of the wide plates broke again.
        let again = (unit(id) > 0.45) as u32 as f32;
        let gap = (second - near).min((next - small) * 0.55 + 1.0 - again);
        let open = 0.15 + 1.05 * smooth(-0.15, 0.30, fbm(p, 4, 3, 125));
        let crack = 1.0 - smooth(0.01 * open, 0.085 * open, gap);
        let curl = smooth(0.5, 0.12, gap) * 0.010;
        let grain = fbm(p, 80, 3, 126);
        let h = curl + fbm(p, 5, 4, 127) * 0.022 + grain * 0.003 + unit(id) * 0.006 - crack * 0.024;
        let tone = 0.5 + 0.9 * fbm(p, 6, 4, 128) + 0.35 * grain + 0.25 * (unit(id.wrapping_mul(0x9E37_79B1)) - 0.5);
        let color = vec3(0.135, 0.118, 0.094).lerp(vec3(0.245, 0.222, 0.184), tone.clamp(0.0, 1.0));
        (h, color * (1.0 - 0.72 * crack), 0.93)
    });
    for (at, r, _) in p.scatter(240, 129) {
        let size = 0.004 + 0.013 * r[0].powi(3);
        let tone = vec3(0.17, 0.155, 0.135) * (0.5 + r[1]);
        p.stamp(at, Vec2::new(size, size * (0.5 + 0.5 * r[2])), r[3] * 6.3, |q| {
            let d = q.length_squared();
            (d < 1.0).then(|| ((1.0 - d).sqrt() * size * 0.7, tone, 0.7))
        });
    }
    for (at, r, _) in p.scatter(14, 130) {
        twig(&mut p, at, r);
    }
    p
}

/// The moon from the air. Its craters look the same at every size, so this is laid down at whatever size a pixel needs.
fn rubble() -> Patch {
    let mut p = Patch::new(3.0, |p| {
        let swell = fbm(p, 4, 6, 141);
        let lumps = fbm(p, 21, 4, 142);
        (swell * 0.012 + lumps * 0.004, Vec3::splat(0.5 + 0.10 * swell + 0.05 * lumps), 0.95)
    });
    // Oldest first, so young ones cut into old ones.
    let count = 2600;
    for (n, (at, r, _)) in p.scatter(count, 143).enumerate() {
        let radius = (0.0062 * (0.008 + r[0]).powf(-0.66)).min(0.080);
        let young = n as f32 / count as f32;
        let bright = if r[1] > 0.93 { 0.22 * young } else { 0.02 };
        p.pit(at, radius, 0.10 + 0.32 * young * young, bright);
    }
    p
}

/// The top of the forest from above. 128 m across, crowns 6 to 14 m wide.
fn canopy() -> Patch {
    let mut p = Patch::new(128.0, |p| (fbm(p, 9, 3, 81) * 3.0 - 6.0, vec3(0.008, 0.014, 0.005), 0.95));
    for (at, r, id) in p.scatter(620, 82) {
        let size = 3.2 + 4.2 * r[0] * r[0];
        let tone = vec3(0.034, 0.062, 0.014)
            .lerp(vec3(0.072, 0.084, 0.018), r[1])
            .lerp(vec3(0.020, 0.052, 0.022), 0.7 * r[2] * r[2])
            * (0.7 + 0.5 * r[3]);
        let lift = 3.0 * r[4];
        p.stamp(at, Vec2::splat(size), r[2] * 6.3, |q| {
            let clump = fbm(q * 0.25 + Vec2::splat(0.5), 7, 4, id);
            let d = q.length() * (1.0 + 0.5 * clump);
            (d < 1.0).then(|| {
                let h = (1.0 - d * d).sqrt() * size * 0.75 + clump * 1.8 + lift * 0.4;
                (h, tone * (0.55 + 0.6 * (1.0 - d) + 0.8 * clump).clamp(0.3, 1.5), 0.9)
            })
        });
    }
    p
}

/// Roots crossing the forest floor, forking and diving, with earth and leaf crumbs between. 8 m across.
fn roots() -> Patch {
    let mut p = Patch::new(8.0, |p| {
        let earth = fbm(p, 9, 6, 91);
        let crumbs = fbm(p, 90, 3, 92);
        let color = vec3(0.034, 0.023, 0.014).lerp(vec3(0.088, 0.058, 0.032), (0.4 + earth + crumbs).clamp(0.0, 1.0));
        (earth * 0.07 + crumbs * 0.012 - 0.03, color, 0.9)
    });
    // Each growing tip: place, heading, thickness, steps left.
    let mut tips: Vec<(Vec2, f32, f32, i32)> =
        p.scatter(17, 93).map(|(at, r, _)| (at, r[0] * 6.283, 0.035 + 0.075 * r[1], 260)).collect();
    let mut n = 0;
    while let Some((mut at, mut heading, mut thick, steps)) = tips.pop() {
        let seed = 9_000 + n;
        n += 1;
        for i in 0..steps {
            let r = |k: i32| unit(hash(i, k, seed));
            let along = i as f32 * 0.03;
            heading += 0.022 * (along * 2.7 + seed as f32).sin() + 0.13 * (r(0) - 0.5);
            at += Vec2::from_angle(heading) * 0.03;
            thick *= 0.9935;
            if thick < 0.010 {
                break;
            }
            // Sinks into the earth here and there.
            let rise = thick * (0.35 + 0.75 * (along * 0.9 + seed as f32 * 1.7).sin());
            p.lay_root(at, heading, thick, rise, seed);
            if r(1) < 0.014 && thick > 0.020 && n < 90 {
                let side = if r(2) < 0.5 { 1.0 } else { -1.0 };
                tips.push((at, heading + side * (0.5 + 0.5 * r(3)), thick * 0.72, steps - i));
            }
        }
    }
    p
}

/// Fallen leaves lying on still water, in drifts. 4 m across. Height is coverage here.
fn afloat() -> Patch {
    let mut p = Patch::new(4.0, |_| (0.0, vec3(0.10, 0.075, 0.03), 0.4));
    let tones = [
        vec3(0.42, 0.25, 0.045),
        vec3(0.34, 0.27, 0.06),
        vec3(0.40, 0.13, 0.03),
        vec3(0.16, 0.19, 0.05),
        vec3(0.24, 0.12, 0.045),
    ];
    for (at, r, id) in p.scatter(520, 101) {
        // Leaves gather where others have.
        if fbm(at / 4.0, 3, 3, 102) + 0.35 * r[4] < 0.12 {
            continue;
        }
        let tone = tones[id as usize % tones.len()] * (0.6 + 0.6 * r[3]);
        let long = 0.025 + 0.045 * r[0];
        let wide = long * (0.34 + 0.25 * r[1]);
        p.stamp(at, Vec2::new(long, wide), r[2] * 6.3, |q| {
            if q.y.abs() > (1.0 - q.x * q.x).powf(0.8) {
                return None;
            }
            let rib = 1.0 - smooth(0.0, 0.10, q.y.abs());
            Some((1.0, tone * (0.8 + 0.4 * rib) * (1.0 - 0.3 * q.length_squared()), 0.35))
        });
        // Equal heights: overlapping leaves must not climb.
        p.height.iter_mut().for_each(|h| *h = h.min(1.0));
    }
    p
}

/// Moon dust: fine as flour, pocked by impacts of every size, with crumbs and a few sharp stones. 3 m across.
/// Its colour is how much lighter or darker than the ground it lies on, 0.5 for the same.
fn dust() -> Patch {
    let mut p = Patch::new(3.0, |p| {
        let swell = fbm(p, 3, 4, 111);
        let clumps = fbm(p, 24, 4, 112);
        let grain = fbm(p, 90, 2, 113);
        (swell * 0.05 + clumps * 0.010 + grain * 0.0012, Vec3::splat(0.5 + 0.12 * swell + 0.20 * clumps + 0.05 * grain), 0.95)
    });
    // Oldest first, so young pits cut into old ones and stay sharp.
    let count = 900;
    for (n, (at, r, _)) in p.scatter(count, 114).enumerate() {
        let radius = 0.008 * (0.03 + r[0]).powf(-0.75).min(26.0);
        let young = n as f32 / count as f32;
        p.pit(at, radius, 0.08 + 0.18 * young * young, 0.10 * young * r[1]);
    }
    for (pass, count) in [(1, 900), (0, 60)] {
        for (at, r, id) in p.scatter(count, 115 + pass) {
            let size = [0.030, 0.007][pass as usize] * (0.35 + 0.9 * r[0] * r[0]);
            let tone = Vec3::splat(0.42 + 0.22 * r[1]);
            p.stamp(at, Vec2::new(size, size * (0.6 + 0.4 * r[2])), r[3] * 6.3, |q| {
                // Broken, so flat faces meet at edges.
                let d = (0..5).map(|k| q.dot(Vec2::from_angle(k as f32 * 1.26 + unit(hash(k, 3, id)) * 0.9)) * 1.15).fold(0.0, f32::max);
                let top = 0.55 + 0.35 * q.dot(Vec2::from_angle(r[4] * 6.3));
                (d < 1.0).then(|| (size * top.min((1.0 - d) * 2.2) - size * 0.1, tone, 0.85))
            });
        }
    }
    p
}

impl Patch {
    /// A small impact: a bowl, a raised rim and fresh dust around it. `depth` is over radius.
    fn pit(&mut self, at: Vec2, radius: f32, depth: f32, bright: f32) {
        let px = N as f32 / self.period;
        let reach = (radius * 1.8 * px).ceil() as i32;
        let (cx, cy) = ((at.x * px) as i32, (at.y * px) as i32);
        for y in -reach..=reach {
            for x in -reach..=reach {
                let d = Vec2::new(x as f32, y as f32).length() / px / radius;
                if d > 1.8 {
                    continue;
                }
                let rim = 0.28 * (-((d - 1.0) / 0.35).powi(2)).exp();
                let bowl = if d < 1.0 { (d * d - 1.0) * (1.0 - 0.28) } else { 0.0 };
                let k = (cy + y).rem_euclid(N as i32) as usize * N + (cx + x).rem_euclid(N as i32) as usize;
                self.height[k] += (bowl + rim) * depth * radius;
                self.color[k] += Vec3::splat(bright * (1.0 - smooth(0.6, 1.8, d)));
            }
        }
    }

    /// One short length of root: a ridged half-cylinder at an absolute height.
    fn lay_root(&mut self, at: Vec2, heading: f32, thick: f32, rise: f32, seed: u32) {
        let px = N as f32 / self.period;
        let reach = (thick * px).ceil() as i32 + 1;
        let (cx, cy) = ((at.x * px).floor() as i32, (at.y * px).floor() as i32);
        let across = Vec2::from_angle(heading).perp();
        for y in -reach..=reach {
            for x in -reach..=reach {
                let here = Vec2::new((cx + x) as f32 + 0.5, (cy + y) as f32 + 0.5) / px;
                let off = here - at;
                let d = off.length() / thick;
                if d >= 1.0 {
                    continue;
                }
                let k = (cy + y).rem_euclid(N as i32) as usize * N + (cx + x).rem_euclid(N as i32) as usize;
                let round = (1.0 - d * d).sqrt();
                let ridges = (off.dot(across) / thick * 9.0 + seed as f32).sin();
                let h = rise - thick + round * thick + ridges * 0.05 * thick;
                if h > self.height[k] {
                    let speck = unit(hash(k as i32, 3, seed));
                    let bark = vec3(0.105, 0.072, 0.045) * (0.65 + 0.25 * ridges + 0.35 * speck);
                    // Moss sits along the top of the thick ones.
                    let mossy = smooth(0.55, 0.95, round) * smooth(0.03, 0.07, thick) * (0.5 + 0.5 * speck);
                    self.height[k] = h;
                    self.color[k] = bark.lerp(vec3(0.050, 0.078, 0.016), 0.75 * mossy);
                    self.rough[k] = 0.62 + 0.3 * mossy;
                }
            }
        }
    }
}

/// Write every material as a picture, to look at them without a graphics device.
pub fn save_previews(folder: &std::path::Path) {
    let makers: [(&str, fn() -> Patch); LAYERS as usize] = [
        ("rock", rock),
        ("soil", soil),
        ("moss", moss),
        ("litter", litter),
        ("stones", stones),
        ("snow", snow),
        ("sand", sand),
        ("canopy", canopy),
        ("roots", roots),
        ("afloat", afloat),
        ("dust", dust),
        ("crust", crust),
        ("rubble", rubble),
    ];
    makers.par_iter().for_each(|(name, make)| {
        let (color, shape) = &mips(make())[0];
        let sun = vec3(0.5, 0.35, 0.65).normalize();
        let lit = color.iter().zip(shape).flat_map(|(c, s)| {
            let (x, y) = (s[0] as f32 / 127.5 - 1.0, s[1] as f32 / 127.5 - 1.0);
            let n = vec3(x, y, (1.0 - x * x - y * y).max(0.0).sqrt());
            let light = (n.dot(sun).max(0.0) * 1.2 + 0.25) * s[3] as f32 / 255.0;
            [0, 1, 2].map(|i| ((c[i] as f32 / 255.0).powf(2.2) * light * 2.0).powf(1.0 / 2.2).min(1.0) * 255.0) .map(|v| v as u8)
        });
        let image = image::RgbImage::from_raw(N as u32, N as u32, lit.collect()).unwrap();
        image.save(folder.join(format!("{name}.png"))).unwrap();
    });
}
