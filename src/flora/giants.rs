//! Hero pieces: a root arch to walk under, a fallen giant, and the growths and water plants around them.

use super::mesh::*;
use super::plants::{arch, ember_rosette, fern_rosette, lantern, orient, trumpets};
use super::util::*;
use super::{Built, layer};
use glam::{Vec2, Vec3, Vec4};
use std::f32::consts::TAU;

/// Pushes a skin in and out so nothing looks turned on a lathe, then relights it.
fn roughen(b: &mut Builder, seed: u32, amount: f32, size: f32) {
    // Normals point off the surface, so welded seams move together.
    b.smooth_solid();
    for v in &mut b.verts {
        let q = v.p / size;
        let lump = fbm3(q, 3, seed) + 0.35 * (1.0 - (noise3(q * Vec3::new(2.3, 1.1, 2.3), seed + 9) * 2.5).abs().min(1.0));
        v.p += v.n * lump * amount;
    }
    b.smooth_solid();
}

/// Turns a whole sheet so that most of it faces `out`, and lights it from its faces. Judging each
/// triangle alone would tear holes where the surface folds.
fn face(b: &mut Builder, out: impl Fn(&V) -> Vec3) {
    b.smooth_solid();
    if b.verts.iter().map(|v| v.n.dot(out(v))).sum::<f32>() < 0.0 {
        b.solid.chunks_mut(3).for_each(|t| t.swap(1, 2));
        b.smooth_solid();
    }
}

/// A bracket fungus on a wall that faces `out`: banded and wet on top, softly lit gills below.
pub fn bracket(b: &mut Builder, seed: u32, at: Vec3, out: Vec3, r: f32, segs: u32) {
    let out = out.with_y(0.0).normalize_or(Vec3::Z);
    let side = out.cross(Vec3::Y);
    let phase = seed as f32 * 0.37;
    let rings = if segs > 6 { 4 } else { 2 };
    let edge = |a: f32| r * (1.0 + 0.09 * (a * 5.0 + phase).sin() + 0.05 * (a * 11.0 + phase * 3.0).sin());
    let dir = |c: u32| {
        let a = (c as f32 / segs as f32 - 0.5) * 3.35;
        (a, out * a.cos() + side * a.sin())
    };
    for top in [true, false] {
        let first = b.verts.len() as u32;
        for k in 0..=rings {
            let t = k as f32 / rings as f32;
            for c in 0..=segs {
                let (a, d) = dir(c);
                let dome = if top { 0.20 * (1.0 - t * t) + 0.03 } else { -0.16 * (1.0 - t).powf(1.4) + 0.01 };
                let p = at - out * r * 0.22 + d * edge(a) * t + Vec3::Y * r * dome;
                let band = 0.75 + 0.4 * (t * 19.0 + phase).sin().max(-0.4);
                let look = V { p, ao: if top { 1.0 } else { 0.75 }, phase: phase.fract(), ..V::default() };
                b.push(if top {
                    V {
                        n: (Vec3::Y + d * t * 0.8).normalize(),
                        uv: Vec2::new(t * 0.5, a * 0.3),
                        layer: layer::WOOD,
                        tint: Vec3::new(1.75, 1.35, 0.95).lerp(Vec3::new(1.9, 1.85, 1.6), t.powi(4)) * band,
                        moss: 0.35 * (1.0 - t),
                        ..look
                    }
                } else {
                    V {
                        n: (-Vec3::Y + d * 0.35).normalize(),
                        uv: Vec2::new(c as f32 / segs as f32, 0.35 + 0.6 * t),
                        layer: layer::FUNGUS,
                        glow: 0.10 + 0.28 * t,
                        ..look
                    }
                });
            }
        }
        let start = b.cutout.len();
        b.grid(first, segs, rings, !top);
        if !top {
            b.cutout[start..].chunks_mut(3).for_each(|t| t.swap(1, 2));
        }
    }
}

/// Moss hair in a loose curtain under something.
fn curtain(b: &mut Builder, rng: &mut Rng, top: Vec3, along: Vec3, len: f32) {
    let phase = rng.f();
    let out = Vec3::new(rng.signed(), 0.0, rng.signed()) * 0.08 * len;
    let spine = [top, top - Vec3::Y * len * 0.5 + out, top - Vec3::Y * len + out];
    b.ribbon(&spine, along, |_| len * 0.30, 0.0, Rect(0.5, 0.0, 0.5, 1.0), 1, |v, t, _| {
        v.n = (v.n * 0.6 + Vec3::Y * 0.5).normalize();
        v.layer = layer::VINE;
        v.sway = 0.5 * t;
        v.flutter = 0.7 * t;
        v.phase = phase;
    });
}

/// A few curtains side by side along a branch, the longest near the middle.
pub fn beard(seed: u32, _: u32) -> Built {
    let mut rng = Rng::new(seed, 1);
    let wide = rng.range(0.5, 1.1);
    let plan: Vec<_> = (0..8)
        .map(|i| {
            // Near ones first: the farther levels keep only these.
            let x = (i as f32 * 0.618).fract() * 2.0 - 1.0;
            (Vec3::new(x * wide, 0.0, rng.signed() * 0.12), around(rng.angle()), (1.0 - 0.55 * x * x) * rng.range(0.7, 1.9))
        })
        .collect();
    let lods = [(8, 1.0, 22.0), (4, 1.35, 60.0), (2, 1.9, 160.0)]
        .map(|(n, grow, until)| {
            let mut b = Builder::default();
            for &(at, along, len) in &plan[..n] {
                curtain(&mut b, &mut Rng::new(seed, 2), at, along * grow, len * grow.sqrt());
            }
            (b, until)
        })
        .into();
    Built { lods, attach: Vec::new(), lamps: Vec::new() }
}

/// Variants 0 and 1: a braided root arch. 2 and 3: a fallen giant with its root plate in the air.
pub fn giant(seed: u32, variant: u32) -> Built {
    if variant % 4 < 2 { root_arch(seed) } else { fallen_giant(seed) }
}

fn root_arch(seed: u32) -> Built {
    let mut rng = Rng::new(seed, 1);
    let span = rng.range(15.0, 23.0);
    let rise = span * rng.range(0.36, 0.46);
    let thick = rng.range(0.85, 1.25);
    let lean = rng.range(-0.18, 0.18);
    let skew = rng.range(0.40, 0.60);
    // Centre line: steep at the feet, broad on top, wandering sideways.
    let line = |t: f32| {
        let u = t * 2.0 - 1.0;
        let x = u * span * 0.5 * (1.0 + 0.16 * (1.0 - u * u));
        let top = (1.0 - (u + (0.5 - skew) * 0.8 * (1.0 - u * u)).abs().powf(2.6)).max(-0.3);
        let z = 1.1 * (t * 5.1 + seed as f32).sin() + lean * top * rise;
        Vec3::new(x, top * rise - 1.2 * u.abs().powi(8), z)
    };
    let strands = 4 + rng.below(2);
    let plan: Vec<(f32, f32, f32, f32)> = (0..strands)
        .map(|i| {
            let r = thick * if i == 0 { 0.62 } else { rng.range(0.26, 0.48) };
            (i as f32 / strands as f32 * TAU + rng.signed() * 0.4, rng.range(1.1, 2.0), r, rng.f())
        })
        .collect();
    let mut lods = Vec::new();
    let mut lamps = Vec::new();
    for lod in 0..3usize {
        let mut b = Builder::default();
        let rows = [52usize, 22, 10][lod];
        let sides = [14u32, 8, 5][lod];
        for (i, &(a0, turns, r, phase)) in plan.iter().enumerate() {
            let mut part = Builder::default();
            let path: Vec<Knot> = (-3i32..=rows as i32 + 3)
                .map(|k| {
                    let t = k as f32 / rows as f32;
                    let p = line(t);
                    let d = (line(t + 0.01) - line(t - 0.01)).normalize();
                    let side = d.cross(Vec3::Z).normalize_or(Vec3::Y);
                    let (s, c) = (a0 + turns * t * TAU).sin_cos();
                    // Strands spread apart at the feet and grip the ground.
                    let foot = (t * 2.0 - 1.0).abs().powi(4);
                    let off = if i == 0 { 0.15 } else { thick * (0.62 + 1.1 * foot) };
                    let swell = 1.0 + 0.55 * foot + 0.18 * noise3(Vec3::new(t * 14.0, i as f32 * 3.0, 0.0), seed);
                    Knot { p: p + (side * c + Vec3::Z * s) * off, r: r * swell, sway: 0.0 }
                })
                .collect();
            part.tube(&path, sides, layer::BARK, 2.0, phase, |_| {});
            roughen(&mut part, seed + i as u32, r * 0.22, 0.9);
            b.append(&part);
        }
        // Runner roots around both feet.
        let mut rng = Rng::new(seed, 3);
        for end in [0.0f32, 1.0] {
            for _ in 0..[7, 4, 2][lod] {
                let from = line(end).with_y(0.25);
                let out = if end == 0.0 { std::f32::consts::PI } else { 0.0 };
                let way = out + rng.signed() * 1.9;
                runner(&mut b, &mut rng, seed, from, way, thick * 0.34, [6, 5, 4][lod]);
            }
        }
        for v in &mut b.verts {
            v.moss = moss_on(v, seed, 0.12);
            v.tint = Vec3::splat(0.85);
        }
        // Thin roots that reached the ground, and curtains between them.
        for i in 0..[9, 4, 0][lod] {
            let t = rng.range(0.2, 0.8);
            let top = line(t) - Vec3::Y * thick * 0.5;
            let foot = Vec3::new(top.x + rng.signed() * 1.4, -0.4, top.z + rng.signed() * 1.4);
            let r = rng.range(0.03, 0.10);
            let knots: Vec<Knot> = (0..=8)
                .map(|k| {
                    let t = k as f32 / 8.0;
                    let w = Vec3::new((t * 7.0 + i as f32).sin(), 0.0, (t * 5.0).cos()) * 0.16 * (t * 3.1).sin();
                    Knot { p: top.lerp(foot, t) + w, r: r * (1.0 + 0.8 * (t - 0.5).abs()), sway: 0.1 * (t * 3.1).sin() }
                })
                .collect();
            b.tube(&knots, 5, layer::BARK, 1.0, rng.f(), |v| v.moss = 0.5);
        }
        for _ in 0..[26, 10, 4][lod] {
            let t = rng.range(0.12, 0.88);
            let p = line(t) - Vec3::Y * thick * 0.55 + Vec3::Z * rng.signed() * thick * 0.7;
            let len = rng.range(0.7, 2.6) * [1.0, 1.3, 1.8][lod];
            let along = around(rng.f() * 0.8);
            curtain(&mut b, &mut rng, p, along, len);
        }
        for i in 0..[24, 11, 4][lod] {
            let t = rng.range(0.08, 0.92);
            let p = line(t) + Vec3::Y * thick * 0.72 + Vec3::Z * rng.signed() * thick * 0.6;
            let size = rng.range(0.6, 1.5);
            if i % 7 == 3 {
                ember_rosette(&mut b, rng.u32(), p, size * 0.7, [12, 7, 5][lod], [2, 1, 1][lod]);
            } else {
                fern_rosette(&mut b, rng.u32(), p, size, [10, 6, 4][lod], [4, 2, 1][lod]);
            }
        }
        for _ in 0..[13, 7, 0][lod] {
            let t = if rng.chance(0.5) { rng.range(0.02, 0.24) } else { rng.range(0.76, 0.98) };
            let z = if rng.chance(0.5) { 1.0 } else { -1.0 };
            let p = line(t) + Vec3::Z * z * thick * rng.range(0.75, 1.0) + Vec3::X * rng.signed() * 0.3;
            if p.y > 0.3 {
                bracket(&mut b, rng.u32() >> 16, p, Vec3::Z * z + Vec3::X * rng.signed() * 0.4, rng.range(0.22, 0.62), [12, 6, 4][lod]);
                if lod == 0 {
                    lamps.push((p - Vec3::Y * 0.2 + Vec3::Z * z * 0.3).extend(1.8));
                }
            }
        }
        if lod < 2 {
            for end in [0.0f32, 1.0] {
                for _ in 0..3 {
                    let p = line(end).with_y(0.05) + around(rng.angle()) * rng.range(1.4, 2.6);
                    let tall = rng.range(0.15, 0.4);
                    trumpets(&mut b, rng.u32(), p, tall, 7, lod);
                    if lod == 0 {
                        lamps.push((p + Vec3::Y * tall).extend(2.0));
                    }
                }
            }
        }
        b.occlude(0.6, 0.5, true);
        lods.push((b, [30.0, 90.0, 260.0][lod]));
    }
    lamps.truncate(10);
    Built { lods, attach: Vec::new(), lamps }
}

/// Moss lies where rain falls, thins on the sides, and leaves the underside bare.
fn moss_on(v: &V, seed: u32, more: f32) -> f32 {
    smooth(-0.10, 0.62, v.n.y + 0.55 * fbm3(v.p * 0.7, 4, seed + 5) + more)
}

fn runner(b: &mut Builder, rng: &mut Rng, seed: u32, from: Vec3, angle: f32, r: f32, sides: u32) {
    let (mut p, mut a) = (from, angle);
    let len = rng.range(3.0, 7.5);
    let r = r * rng.range(0.6, 1.1);
    let mut path = Vec::new();
    for i in 0..=11 {
        let k = i as f32 / 11.0;
        let y = from.y * (1.0 - k).powi(2) + 0.45 * r * (k * 9.0 + a).sin() - r * 1.3 * k * k;
        path.push(Knot { p: p.with_y(y), r: r * (1.0 - 0.82 * k), sway: 0.0 });
        a += rng.signed() * 0.45;
        p += around(a) * len / 11.0;
    }
    let mut part = Builder::default();
    part.tube(&path, sides, layer::BARK, 2.0, rng.f(), |_| {});
    roughen(&mut part, seed + 40, r * 0.18, 0.5);
    b.append(&part);
}

/// A torn root: it wanders, forks twice and ends in threads. The shape is the same at every detail level.
#[allow(clippy::too_many_arguments)]
fn torn_root(b: &mut Builder, rng: &mut Rng, mut p: Vec3, mut d: Vec3, r: f32, len: f32, depth: u32, lod: usize) {
    const STEPS: usize = 12;
    let snapped = depth == 0 && rng.chance(0.35);
    let (end, bend) = (if snapped { 0.5 } else { 0.06 }, rng.dir());
    let mut path = Vec::new();
    let mut forks = Vec::new();
    for k in 0..=STEPS {
        let t = k as f32 / STEPS as f32;
        path.push(Knot { p, r: r * mix(1.0, end, t.powf(0.7)), sway: 0.0 });
        if depth < 2 && (k == 4 || k == 9 || (k == 7 && depth == 0)) {
            let away = (d + rng.dir() * 0.95).normalize_or(d);
            forks.push((p, away, r * mix(1.0, end, t) * rng.range(0.4, 0.65), len * rng.range(0.35, 0.7)));
        }
        // Weight pulls the free ends down.
        d = (d + rng.dir() * 0.30 + bend * 0.07 - Vec3::Y * 0.10 * t).normalize();
        p += d * len / STEPS as f32;
    }
    let step = [[1, 1, 2], [2, 3, 4], [4, 4, 6]][lod][depth as usize];
    let path: Vec<Knot> = path.into_iter().step_by(step).collect();
    let sides = [[8, 5, 3], [5, 3, 3], [3, 3, 3]][lod][depth as usize];
    b.tube(&path, sides, layer::BARK, 2.0, rng.f(), |v| v.ao = 0.8);
    for (p, d, r, len) in forks {
        let mut rng = Rng::new(rng.u32(), 5);
        if (depth as usize) < 2 - lod.min(2) || (lod == 2 && depth == 0) {
            torn_root(b, &mut rng, p, d, r, len, depth + 1 + (lod == 2) as u32, lod);
        }
    }
}

/// A long sliver of torn wood, pale towards its point. `across` is the way it is wide.
fn splinter(b: &mut Builder, rng: &mut Rng, at: Vec3, d: Vec3, across: Vec3, len: f32, wide: f32, lod: usize) {
    let mut part = Builder::default();
    let kink = rng.dir() * len * 0.05;
    let (phase, tone) = (rng.f(), rng.range(0.8, 1.25));
    let thin = across.cross(d).normalize_or(Vec3::Y) * 0.45;
    let rings: &[f32] = if lod == 0 { &[0.0, 0.5] } else { &[0.0] };
    for &t in rings {
        for c in 0..=4 {
            let (sn, cs) = (c as f32 / 4.0 * TAU).sin_cos();
            let out = across * cs + thin * sn;
            part.push(V {
                p: at + d * len * t + kink * t + out * wide * (1.0 - 0.45 * t),
                n: out.normalize(),
                uv: Vec2::new(phase + c as f32 * 0.12, t * len),
                layer: layer::WOOD,
                tint: Vec3::new(1.15, 1.0, 0.85) * tone * (1.0 + 0.5 * t),
                ao: mix(0.55, 1.0, t.max(0.3)),
                ..V::default()
            });
        }
    }
    let rows = rings.len() as u32 - 1;
    if rows > 0 {
        part.grid(0, 4, rows, false);
    }
    for c in 0..4 {
        let last = part.verts[(rows * 5 + c) as usize];
        let tip = part.push(V {
            p: at + d * len + kink,
            uv: Vec2::new(phase + c as f32 * 0.12 + 0.06, len),
            tint: Vec3::new(1.95, 1.75, 1.5) * tone.min(1.0),
            ao: 1.0,
            ..last
        });
        part.solid.extend([rows * 5 + c, rows * 5 + c + 1, tip]);
    }
    orient(&mut part);
    b.append(&part);
}

/// What is left of a branch as thick as a tree, snapped off.
fn stub(b: &mut Builder, rng: &mut Rng, at: Vec3, d: Vec3, r: f32, len: f32, lod: usize) {
    let bend = rng.dir() * 0.6;
    let mut p = at - d * r;
    let mut path = Vec::new();
    for t in [0.0f32, 0.25, 0.6, 1.0] {
        path.push(Knot { p, r: r * mix(1.0, 0.72, t) + r * 0.7 * (1.0 - t * 4.0).max(0.0), sway: 0.0 });
        p += (d + bend * t).normalize() * (len + r) * 0.35;
    }
    let (end, d) = (path[3].p, (path[3].p - path[2].p).normalize());
    b.tube(&path, [9, 6, 5][lod], layer::BARK, 2.0, rng.f(), |v| v.ao = 0.9);
    let side = perp(d);
    for i in 0..[9, 6, 3][lod] {
        let out = turn(side, d, i as f32 * 2.3999);
        let (long, wide) = (rng.range(0.4, 1.5) * r * 2.0, r * rng.range(0.2, 0.4));
        splinter(b, rng, end + out * r * 0.45 - d * 0.1, (d + out * 0.12).normalize(), d.cross(out), long, wide, lod.max(1));
    }
}

fn fallen_giant(seed: u32) -> Built {
    let mut rng = Rng::new(seed, 1);
    let len = rng.range(24.0, 32.0);
    let r0 = rng.range(1.7, 2.3);
    let bow = rng.signed() * 1.6;
    let (sink, tip) = (rng.range(0.25, 0.45), rng.range(0.5, 1.4));
    let fins: Vec<(f32, f32, f32)> = (0..8)
        .map(|i| ((i as f32 + rng.signed() * 0.3) / 8.0 * TAU, rng.range(0.2, 1.3), rng.range(2.5, 6.0)))
        .collect();
    let taper = |t: f32| r0 * (1.0 - 0.42 * t);
    let mid = |t: f32| {
        let y = taper(t) * (1.0 - sink) + tip * (1.0 - t).powi(2);
        Vec3::new((t - 0.5) * len, y, bow * (1.0 - (2.0 * t - 1.0).powi(2)))
    };
    // Board roots still swell the foot of the trunk, which spreads into a ragged plate of earth and roots.
    // Cords of bark run the length of the log with sharp furrows between: 0 in a furrow, 1 on a crest.
    let cord = |along: f32, a: f32| {
        let q = Vec3::new(along * 0.16, a.cos() * 1.2, a.sin() * 1.2);
        (a * 5.5 + 1.5 * noise3(q, seed + 31) + along * 0.03).sin().abs()
    };
    // Moss lies in cushions on top and runs down the sides in tongues. Between them the bark is bare.
    let mossy = |along: f32, a: f32| {
        let q = Vec3::new(along * 0.42, a.cos() * 1.1, a.sin() * 1.1);
        let patch = 1.5 * fbm3(q, 3, seed + 33) + 0.5 * noise3(Vec3::new(along * 1.5, a.cos() * 3.0, a.sin() * 3.0), seed + 34);
        smooth(0.34, 0.62, 0.80 * a.sin() + patch - 0.22 * cord(along, a) + 0.10)
    };
    let skin = |t: f32, a: f32| {
        let along = t * len;
        let mut r = taper(t);
        for &(fa, out, reach) in &fins {
            let near = (1.0 - along.max(0.0) / reach).max(0.0).powf(1.8);
            let d = (a - fa + std::f32::consts::PI).rem_euclid(TAU) - std::f32::consts::PI;
            r += out * near * (-(d / 0.34).powi(2)).exp();
        }
        let rim = Vec3::new(a.cos(), a.sin(), 0.5);
        let ragged = 0.75 + 0.9 * fbm3(rim * 1.3, 2, seed + 21) + 0.42 * fbm3(rim * 4.5, 2, seed + 22);
        r += r0 * 1.2 * (ragged / 1.2).tanh() * (1.0 - along.max(0.0) / 2.2).max(0.0).powi(3);
        let q = Vec3::new(along * 0.35, a.cos() * 1.8, a.sin() * 1.8);
        let log = smooth(0.0, 3.5, along);
        let swell = 0.05 * (a * 9.0 + along * 0.5 + 2.0 * noise3(q, seed + 2)).sin();
        r *= 1.0 + 0.10 * fbm3(q, 4, seed) + mix(swell, 0.17 * (cord(along, a).powf(0.7) - 0.75), log);
        r += log * (0.12 + 0.08 * a.sin().max(0.0)) * mossy(along, a);
        mid(t) + Vec3::new(0.0, a.sin(), a.cos()) * r
    };
    // How far the packed earth stands out from the foot, `k` from its edge inwards.
    let bulge = |p: Vec3, k: f32| {
        let q = p.with_x(0.0);
        let clods = 1.0 - (noise3(q * 1.7, seed + 12) * 3.0).abs().min(1.0);
        smooth(0.0, 0.35, k) * (0.45 + 0.8 * fbm3(q * 1.1, 4, seed + 11) + 0.35 * clods)
    };
    let mut lods = Vec::new();
    let mut lamps = Vec::new();
    for lod in 0..3usize {
        let mut b = Builder::default();
        let (cols, rows) = [(88u32, 58u32), (44, 28), (33, 13)][lod];
        // It broke from the top down, so the underside reaches further out.
        let torn = |a: f32| 0.012 * noise3(Vec3::new(a.cos() * 2.5, a.sin() * 2.5, 4.0), seed + 7) - 0.022 * a.sin() - 0.01;
        for i in 0..=rows {
            let t0 = (i as f32 / rows as f32).powf(1.25);
            for c in 0..=cols {
                let a = c as f32 / cols as f32 * TAU;
                let t = t0 + torn(a) * smooth(0.8, 1.0, t0);
                b.push(V {
                    p: skin(t, a),
                    uv: Vec2::new((c as f32 / cols as f32 * 6.0).min(6.0), t * len / 2.0),
                    layer: layer::BARK,
                    ..V::default()
                });
            }
        }
        b.grid(0, cols, rows, false);
        face(&mut b, |v| Vec3::new(0.0, v.p.y - r0, v.p.z - bow * 0.5));
        let shell = b.verts.len();
        // The root end: a wall of packed earth and root stumps, bulging out.
        let mut wall = Builder::default();
        let rings = [9u32, 4, 2][lod];
        for i in 0..=rings {
            let k = i as f32 / rings as f32;
            for c in 0..=cols {
                let rim = b.verts[c as usize].p;
                let m = mid(0.0);
                let p = rim.lerp(m, k);
                wall.push(V {
                    p: p - Vec3::X * bulge(p, k),
                    uv: Vec2::new(p.z, p.y) / 2.0,
                    layer: layer::ROCK,
                    tint: Vec3::new(0.86, 0.55, 0.34),
                    ao: 0.8,
                    ..V::default()
                });
            }
        }
        wall.grid(0, cols, rings, false);
        face(&mut wall, |_| -Vec3::X);
        b.append(&wall);
        // The broken end: a thick wall of torn wood around a rotten hollow that runs deep into the log.
        let mut hollow = Builder::default();
        let steps: &[f32] = [&[0.0, 0.12, 0.25, 0.38, 0.5, 0.7, 0.99, 1.0][..], &[0.0, 0.2, 0.38, 0.55, 0.99, 1.0], &[0.0, 0.38, 0.99, 1.0]][lod];
        for &k in steps {
            for c in 0..=cols {
                let a = c as f32 / cols as f32 * TAU;
                let rim = skin(1.0 + torn(a), a);
                let m = mid(1.0);
                let ray = Vec3::new(0.0, a.sin(), a.cos());
                let across = smooth(0.0, 0.38, k);
                let deep = smooth(0.38, 1.0, k);
                let rot = 0.10 * noise3(ray * 2.2 + Vec3::X * k * 2.0, seed + 35);
                let shrink = (1.0 - (0.40 + rot) * across - 0.14 * deep) * if k == 1.0 { 0.0 } else { 1.0 };
                let chewed = across * (0.35 + 0.5 * noise3(ray * 5.0 + Vec3::X * k * 3.0, seed + 36));
                hollow.push(V {
                    p: m + (rim - m).with_x(0.0) * shrink + Vec3::X * (rim.x - m.x - chewed - 6.0 * deep),
                    uv: Vec2::new(c as f32 / cols as f32 * 8.0, k * 3.0),
                    layer: layer::WOOD,
                    tint: Vec3::new(1.6, 1.4, 1.2).lerp(Vec3::new(0.5, 0.40, 0.33), smooth(0.25, 0.6, k)),
                    ao: mix(0.95, 0.03, smooth(0.25, 0.8, k)),
                    ..V::default()
                });
            }
        }
        hollow.grid(0, cols, steps.len() as u32 - 1, false);
        face(&mut hollow, |v| Vec3::X + (mid(1.0) - v.p).with_x(0.0));
        b.append(&hollow);
        // Splinters of every length stand around it, the longest first and mostly low down.
        for i in 0..[52, 30, 17][lod] {
            let mut rng = Rng::new(seed, 300 + i);
            let long = i < 17;
            let a = if long { 4.4 + rng.signed() * 2.2 } else { rng.angle() };
            let edge = skin(1.0 + torn(a), a);
            let ray = Vec3::new(0.0, a.sin(), a.cos());
            let at = edge - (edge - mid(1.0)).with_x(0.0) * rng.range(0.05, 0.36) - Vec3::X * 0.35;
            let d = (Vec3::X + ray * rng.range(-0.15, 0.22) + rng.dir() * 0.18).normalize();
            let reach = if long { mix(0.6, 2.1, rng.f().powi(2)) } else { rng.range(0.25, 0.9) };
            let wide = if long { rng.range(0.10, 0.24) } else { rng.range(0.06, 0.14) };
            splinter(&mut b, &mut rng, at, d, Vec3::X.cross(ray), reach + 0.35, wide, lod);
        }
        // The torn-up root plate: roots crawl over the earth and reach past its edge.
        for i in (0..30).step_by([1, 1, 2][lod]) {
            let mut rng = Rng::new(seed, 100 + i);
            let a = i as f32 * 2.3999 + rng.signed() * 0.4;
            let ring = ((i as f32 + 0.5) / 30.0).sqrt();
            let ray = Vec3::new(0.0, a.sin(), a.cos());
            let edge = skin(0.0, a) - mid(0.0);
            let p = mid(0.0) + edge.with_x(0.0) * ring * 0.85;
            let p = p - Vec3::X * (bulge(p, 1.0 - ring * 0.85) - 0.05);
            let d = (ray * rng.range(0.7, 1.3) + rng.dir() * 0.35 - Vec3::X * rng.range(0.0, 0.5)).normalize();
            let (r, len) = (rng.range(0.09, 0.30), rng.range(1.6, 4.6));
            torn_root(&mut b, &mut rng, p, d, r, len, 0, lod);
        }
        let mut rng = Rng::new(seed, 3);
        // Stubs of great branches, and one dead limb that still has its twigs.
        for (i, (t, a, r, long)) in [(0.63, 1.15, 0.46, 1.5), (0.80, 2.30, 0.30, 1.1), (0.34, 0.80, 0.36, 0.9)].into_iter().enumerate() {
            let mut rng = Rng::new(seed, 400 + i as u32);
            let a = a + rng.signed() * 0.15;
            let d = (Vec3::new(0.0, a.sin(), a.cos()) + Vec3::X * rng.range(0.5, 1.0)).normalize();
            let long = long * rng.range(0.85, 1.15);
            stub(&mut b, &mut rng, skin(t, a), d, r, long, lod);
        }
        let mut limb = Rng::new(seed, 410);
        torn_root(&mut b, &mut limb, skin(0.47, 1.5) - Vec3::Y * 0.2, Vec3::new(0.55, 1.0, 0.25).normalize(), 0.20, 3.4, 1, lod);
        for (i, v) in b.verts.iter_mut().enumerate() {
            if i < shell {
                let c = i as u32 % (cols + 1);
                let a = c as f32 / cols as f32 * TAU;
                let along = ((v.p.x / len + 0.5) * len).max(0.0);
                let (cord, moss) = (cord(along, a), mossy(along, a));
                let foot = smooth(4.0, 1.0, along);
                v.moss = mix(moss, moss_on(v, seed, -0.25), foot);
                // Bare bark is dark and wet, a little paler on the crests. Moss is young and bright in one place, old in another.
                let age = 0.5 + 0.9 * fbm3(v.p * 0.55, 3, seed + 37);
                let bark = Vec3::new(0.38, 0.32, 0.30).lerp(Vec3::new(0.84, 0.72, 0.68), smooth(0.35, 0.95, cord));
                let green = Vec3::new(0.50, 0.62, 0.50).lerp(Vec3::new(1.15, 1.10, 0.75), age.clamp(0.0, 1.0));
                v.tint = bark.lerp(green, v.moss);
                let furrow = mix(0.32, 1.0, smooth(0.0, 0.55, cord));
                v.ao = mix(furrow, 1.0, 0.5 * v.moss.max(foot)) * mix(0.45, 1.0, smooth(-0.8, 0.55, a.sin()));
            } else if v.layer == layer::BARK {
                v.moss = moss_on(v, seed, 0.10);
                v.tint = Vec3::splat(0.85);
            }
        }
        // Gardens along the back, in a few places where enough earth has gathered.
        for i in 0..[46, 24, 13][lod] {
            let mut rng = Rng::new(seed, 500 + i);
            let nest = [0.82, 0.27, 0.55, 0.13, 0.71][i as usize % 5];
            let (t, a) = (nest + rng.signed() * 0.05, std::f32::consts::FRAC_PI_2 + rng.signed() * 0.7);
            let p = skin(t, a) - Vec3::Y * 0.05;
            let size = rng.range(0.7, 1.8) * [1.0, 1.1, 1.3][lod];
            match i % 9 {
                4 => ember_rosette(&mut b, rng.u32(), p, size * 0.7, [12, 7, 5][lod], [2, 1, 1][lod]),
                _ => fern_rosette(&mut b, rng.u32(), p, size, [10, 6, 4][lod], [4, 2, 1][lod]),
            }
        }
        for _ in 0..[20, 8, 3][lod] {
            let t = rng.range(0.1, 0.95);
            let a = if rng.chance(0.5) { rng.range(-0.1, 0.5) } else { rng.range(2.7, 3.2) };
            let len = rng.range(0.6, 1.6) * [1.0, 1.4, 1.9][lod];
            curtain(&mut b, &mut rng, skin(t, a), Vec3::X, len);
        }
        // Brackets in rows on both flanks.
        for i in 0..[26, 13, 0][lod] {
            let row = (i / 6) as f32;
            let t = 0.16 + 0.19 * row + (i % 6) as f32 * 0.022;
            let a = if i / 6 % 2 == 0 { 0.10 } else { std::f32::consts::PI - 0.10 } + rng.range(-0.25, 0.35);
            let p = skin(t.min(0.97), a);
            bracket(&mut b, rng.u32() >> 16, p, Vec3::new(rng.signed() * 0.3, 0.0, a.cos()), rng.range(0.20, 0.55), [12, 6, 4][lod]);
            if lod == 0 && i % 4 == 1 {
                lamps.push((p + Vec3::Z * a.cos() * 0.3 - Vec3::Y * 0.2).extend(1.8));
            }
        }
        // A few glowing shelves in the shade of the root plate.
        for i in 0..[15, 15, 5][lod] {
            let mut rng = Rng::new(seed, 200 + i);
            let nest = (i % 5) as f32;
            let a = [2.45, 0.35, 3.6, 1.3, 5.6][i as usize % 5] + rng.signed() * 0.16;
            let k = (0.30 + 0.11 * nest + rng.signed() * 0.13).clamp(0.1, 0.8);
            let p = mid(0.0) + (skin(0.0, a) - mid(0.0)).with_x(0.0) * k;
            let p = p - Vec3::X * (bulge(p, 1.0 - k) - 0.06);
            if p.y > 0.2 {
                let r = rng.range(0.16, 0.44);
                bracket(&mut b, rng.u32() >> 16, p, -Vec3::X + Vec3::Z * rng.signed() * 0.5, r, [12, 6, 4][lod]);
                if lod == 0 && i < 4 {
                    lamps.push((p - Vec3::X * 0.5 - Vec3::Y * 0.25).extend(2.7));
                }
            }
        }
        // Trumpets glow inside the hollow.
        if lod < 2 {
            for k in 0..4 {
                let p = Vec3::new(0.5 * len - 1.0 - k as f32 * 1.1, 0.0, mid(1.0).z + rng.signed() * 0.6);
                let floor = mid(1.0).y - taper(1.0) * 0.50;
                let tall = rng.range(0.18, 0.42);
                trumpets(&mut b, rng.u32(), p.with_y(floor), tall, 6, lod);
                if lod == 0 {
                    lamps.push(p.with_y(floor + tall).extend(2.6));
                }
            }
        }
        b.occlude(0.7, 0.5, true);
        lods.push((b, [46.0, 110.0, 280.0][lod]));
    }
    lamps.sort_by(|a: &Vec4, b| b.w.total_cmp(&a.w));
    lamps.truncate(10);
    Built { lods, attach: Vec::new(), lamps }
}

/// Origin on the water. 0 and 1: floating pads, some with a flower. 2 and 3: reeds rising from the shallows.
pub fn water_plant(seed: u32, variant: u32) -> Built {
    let mut lods = Vec::new();
    let mut lamps = Vec::new();
    let reeds = variant % 4 >= 2;
    for lod in 0..3usize {
        let mut b = Builder::default();
        let mut rng = Rng::new(seed, 1);
        if reeds {
            for i in 0..[26, 13, 6][lod] {
                let at = around(i as f32 * 2.3999) * (i as f32 / 26.0 * [1.0, 2.0, 4.3][lod]).sqrt() * 0.55;
                let d = (Vec3::Y + rng.dir() * 0.16).normalize();
                let len = rng.range(1.3, 2.5);
                let spine = arch(at - Vec3::Y * 0.7, d, len + 0.7, rng.range(0.1, 0.8), [5, 3, 1][lod]);
                let (phase, tone) = (rng.f(), rng.range(0.7, 1.2));
                let col = rng.below(4) as f32 * 0.125;
                b.ribbon(&spine, around(rng.angle()), |_| 0.030 * [1.0, 1.4, 2.2][lod], 0.0, Rect(col, 0.0, 0.125, 1.0), 1, |v, t, _| {
                    v.layer = layer::GRASS;
                    v.tint = Vec3::new(0.85, 0.95, 1.0) * tone * mix(0.6, 1.2, t);
                    v.n = (v.n + Vec3::Y * 0.4).normalize();
                    v.sway = 0.5 * t * t;
                    v.flutter = 0.4 * t;
                    v.phase = phase;
                });
                if i % 4 == 0 && lod < 2 {
                    // Seed heads glow like coals.
                    let p = *spine.last().unwrap();
                    lantern(&mut b, p + Vec3::Y * 0.02, 0.028, [7, 4, 3][lod], [4, 3, 2][lod], 0.5, phase);
                }
            }
        } else {
            let count = 6 + (variant as usize % 2) * 4;
            for i in 0..count {
                let r = rng.range(0.28, 0.85) * if i == 0 { 1.25 } else { 1.0 };
                let at = around(i as f32 * 2.3999 + rng.signed() * 0.4) * (i as f32).sqrt() * 0.95;
                let turn = rng.angle();
                let rim = if rng.chance(0.4) { 0.16 } else { 0.03 };
                let (phase, tone) = (rng.f(), rng.range(0.75, 1.2));
                let (rings, cols) = [(4, 20), (2, 12), (1, 1)][lod];
                let hub = b.verts.len() as u32;
                if lod == 2 {
                    // From afar a flat card will do: the round edge is in the picture.
                    for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0f32)] {
                        b.push(V {
                            p: at + (around(turn) * x + around(turn + TAU * 0.25) * z) * r + Vec3::Y * (0.012 + 0.012 * (i % 3) as f32),
                            uv: Vec2::new(0.5 + 0.498 * x, 0.5 + 0.498 * z),
                            tint: Vec3::splat(tone),
                            flutter: 0.04,
                            phase,
                            layer: layer::PAD,
                            ..V::default()
                        });
                    }
                    b.grid(hub, 1, 1, true);
                } else {
                    for k in 0..=rings {
                        let t = k as f32 / rings as f32;
                        for c in 0..=cols {
                            let a = c as f32 / cols as f32 * TAU;
                            let up = rim * smooth(0.72, 1.0, t) + 0.018 * t * (a * 3.0 + phase * 9.0).sin();
                            b.push(V {
                                p: at + around(a + turn) * r * t + Vec3::Y * (0.012 + r * up + 0.012 * (i % 3) as f32),
                                n: (Vec3::Y - around(a + turn) * rim * 3.0 * smooth(0.7, 1.0, t)).normalize(),
                                uv: Vec2::new(0.5 + 0.498 * t * a.cos(), 0.5 + 0.498 * t * a.sin()),
                                tint: Vec3::splat(tone),
                                flutter: 0.04,
                                phase,
                                layer: layer::PAD,
                                ..V::default()
                            });
                        }
                    }
                    b.grid(hub, cols, rings, true);
                }
                if i % 5 == 2 {
                    let p = at + around(turn) * r * 0.9;
                    bloom(&mut b, rng.u32(), p, rng.range(0.14, 0.24), lod);
                    if lod == 0 {
                        lamps.push((p + Vec3::Y * 0.15).extend(1.6));
                    }
                }
            }
        }
        lods.push((b, [9.0, 28.0, 90.0][lod]));
    }
    Built { lods, attach: Vec::new(), lamps }
}

/// Ember petals around a lit heart.
fn bloom(b: &mut Builder, seed: u32, at: Vec3, r: f32, lod: usize) {
    let mut rng = Rng::new(seed, 5);
    let n = [15, 9, 5][lod];
    for i in 0..n {
        let t = i as f32 / n as f32;
        let up = mix(1.25, 0.30, t);
        let a = i as f32 * 2.3999;
        let d = around(a) * up.cos() + Vec3::Y * up.sin();
        let spine = arch(at, d, r * mix(0.8, 1.25, t), -0.5, [3, 2, 1][lod]);
        let across = d.cross(Vec3::Y).normalize_or(Vec3::X);
        let phase = rng.f();
        b.ribbon(&spine, across, |_| r * 0.24, 0.3, Rect(0.0, 0.30, 0.5, 0.70), 1, |v, k, _| {
            v.layer = layer::ACCENT;
            v.tint = Vec3::new(1.5, 1.2, 1.1);
            v.glow = 0.35 * (1.0 - k);
            v.phase = phase;
        });
    }
    lantern(b, at + Vec3::Y * r * 0.62, r * 0.17, [8, 5, 3][lod], [4, 2, 1][lod], 0.0, 0.0);
}
