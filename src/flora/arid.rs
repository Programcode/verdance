//! What grows where it hardly rains: thorn scrub, plants that store water, a tall one here and there, and bare stones.

use super::mesh::*;
use super::plants::{arch, forest_grass, lump, orient};
use super::util::*;
use super::{Built, layer};
use glam::{Vec2, Vec3};
use std::f32::consts::TAU;

fn built(lods: Vec<(Builder, f32)>) -> Built {
    Built { lods, attach: Vec::new(), lamps: Vec::new() }
}

/// A point `t` of the way along a line of evenly spaced points.
fn along(line: &[Vec3], t: f32) -> Vec3 {
    let x = (t * (line.len() - 1) as f32).clamp(0.0, line.len() as f32 - 1.001);
    line[x as usize].lerp(line[x as usize + 1], x.fract())
}

/// Dry, drooping blades in a whorl.
fn whorl(b: &mut Builder, rng: &mut Rng, at: Vec3, len: f32, count: usize, steps: usize, sway: f32) {
    let start = rng.angle();
    for i in 0..count {
        let d = (around(start + i as f32 * 2.3999) + Vec3::Y * rng.range(0.1, 1.1)).normalize();
        let spine = arch(at, d, len * rng.range(0.6, 1.15), rng.range(1.2, 2.3), steps);
        let (tone, phase) = (rng.range(0.7, 1.2), rng.f());
        let red = rng.f();
        let tint = Vec3::new(1.95, mix(1.05, 0.62, red), 0.55) * tone;
        b.ribbon(&spine, d.cross(Vec3::Y), |_| len * 0.085, 0.0, Rect(0.5, 0.0, 0.5, 1.0), 1, |v, t, _| {
            v.layer = layer::GRASS;
            v.tint = tint;
            v.n = (v.n * 0.4 + Vec3::Y).normalize();
            v.sway = (sway + 0.4 * t).min(1.0);
            v.flutter = 0.5 * t;
            v.phase = phase;
            v.ao = mix(0.55, 1.0, t);
        });
    }
}

/// The tall one: a ribbed stem that bends over into a bow and carries upright pipes on it, open at the top. Seen from
/// afar it looks like an instrument somebody left standing there.
pub(super) fn pipe_tree(seed: u32, variant: u32) -> Built {
    let mut rng = Rng::new(seed, 1);
    // Lines of the thick limbs with their radius at both ends, then the pipes: foot, height, radius and lean.
    let mut limbs: Vec<(Vec<Vec3>, f32, f32)> = Vec::new();
    let mut pipes: Vec<(Vec3, f32, f32, Vec3)> = Vec::new();
    let bow = |a: f32, rise: f32, long: f32, bend: f32, rng: &mut Rng| -> Vec<Vec3> {
        let (out, side) = (around(a), around(a + TAU / 4.0));
        let mut line = vec![Vec3::Y * -0.6];
        let mut d = (Vec3::Y - out * 0.22).normalize();
        let steps = 28;
        for i in 0..steps {
            let t = (i as f32 + 0.5) / steps as f32;
            // Up, over the bend, then on along the ground, sagging a little.
            let up = mix(1.45, bend, smooth(0.18, 0.62, t)) + 0.22 * smooth(0.75, 1.0, t);
            let goal = out * up.cos() + Vec3::Y * up.sin() + side * 0.10 * (t * 9.0 + a).sin();
            d = d.lerp(goal, 0.6).normalize();
            line.push(line[i] + d * mix(rise, long, smooth(0.2, 0.5, t)) / steps as f32 * 1.6);
        }
        let _ = rng.f();
        line
    };
    match variant % 3 {
        2 => {
            // A swollen flask with a ring of them round its mouth.
            let high = 2.6;
            limbs.push((vec![Vec3::Y * -0.6, Vec3::Y * 0.1, Vec3::Y * 0.8, Vec3::Y * 1.7, Vec3::Y * high], 0.95, 0.62));
            let start = rng.angle();
            for i in 0..7 {
                let out = around(start + i as f32 * TAU / 7.0 + rng.signed() * 0.2);
                let tall = mix(5.6, 1.6, ((i * 3 % 7) as f32 / 6.0).powf(0.8)) * rng.range(0.9, 1.1);
                pipes.push((Vec3::Y * (high - 0.35) + out * 0.34, tall, rng.range(0.13, 0.19), out * rng.range(0.55, 0.95)));
            }
        }
        k => {
            let a = rng.angle();
            for i in 0..=k {
                let (rise, long) = if i == 0 { (6.4, 5.4) } else { (4.4, 3.6) };
                let line = bow(a + i as f32 * 2.7, rise, long, 0.12, &mut rng);
                let n = if i == 0 { 7 } else { 4 };
                for j in 0..n {
                    let t = mix(0.52, 0.985, j as f32 / (n - 1) as f32);
                    let tall = mix(5.2, 1.1, (j as f32 / (n - 1) as f32).powf(0.75)) * if i == 0 { 1.0 } else { 0.7 };
                    pipes.push((along(&line, t), tall * rng.range(0.88, 1.12), mix(0.19, 0.10, t * t) * rng.range(0.9, 1.1), (rng.dir() * 0.05).with_y(0.0)));
                }
                limbs.push((line, if i == 0 { 0.52 } else { 0.40 }, 0.15));
            }
        }
    }
    let skin = |v: &mut V| {
        // Pale and chalky low down, ochre to rust higher up, and dark in the grooves between the ribs.
        let up = smooth(1.0, 8.0, v.p.y);
        v.tint = Vec3::new(1.75, 1.45, 1.18).lerp(Vec3::new(1.80, 0.92, 0.52), up);
        v.ao = mix(0.5, 1.0, smooth(-0.1, 0.7, v.p.y));
    };
    let lods = (0..3usize)
        .map(|lod| {
            let mut b = Builder::default();
            let mut rng = Rng::new(seed, 7);
            let (sides, steps) = ([12u32, 7, 4][lod], [22, 10, 5][lod]);
            for (line, foot, end) in &limbs {
                let flask = line.len() < 8;
                let path: Vec<Knot> = (0..=steps)
                    .map(|i| {
                        let t = i as f32 / steps as f32;
                        let r = if flask { foot * (0.62 + 0.55 * (t * 3.0).sin()).max(end / foot) } else { mix(*foot, *end, t.powf(0.45)) + foot * 0.5 * (1.0 - t * 5.0).max(0.0).powi(2) };
                        Knot { p: along(line, t), r, sway: 0.0 }
                    })
                    .collect();
                b.tube(&path, sides, layer::BARK_SMOOTH, 1.0, 0.1, skin);
            }
            for (i, &(foot, tall, r, lean)) in pipes.iter().enumerate() {
                let phase = i as f32 * 0.37;
                let n = [12, 6, 3][lod];
                let line: Vec<Vec3> = (0..=n)
                    .map(|k| {
                        let t = k as f32 / n as f32;
                        // Those that start outwards turn upright.
                        foot - Vec3::Y * r + Vec3::Y * tall * t + lean * (1.0 - (1.0 - t).powi(2)) * 1.6
                    })
                    .collect();
                let mut path: Vec<Knot> = (line.iter().enumerate())
                    .map(|(k, &p)| {
                        let t = k as f32 / n as f32;
                        // Knuckles where each year's growth ended.
                        let ring = if lod == 0 && k % 3 == 0 && k > 0 && k < n { 1.14 } else { 1.0 };
                        Knot { p, r: r * ring * mix(1.25, 0.82, smooth(0.0, 0.8, t)), sway: 0.12 * t * t }
                    })
                    .collect();
                // The mouth flares and is dark inside.
                let top = path[n].p;
                if lod < 2 {
                    path.push(Knot { p: top + Vec3::Y * r * 0.9, r: r * 1.1, sway: 0.12 });
                }
                path.push(Knot { p: top + Vec3::Y * r * 1.7, r: r * 1.75, sway: 0.12 });
                b.tube(&path, sides.min(8), layer::BARK_SMOOTH, 0.8, phase, |v| {
                    skin(v);
                    if v.p.y > top.y + r {
                        v.tint = v.tint.min(Vec3::new(1.5, 0.45, 0.22));
                    }
                });
                // The last point closes the end. Pushed down, it makes a throat.
                let throat = b.verts.last_mut().unwrap();
                (throat.p, throat.tint, throat.ao) = (top, Vec3::new(0.10, 0.05, 0.04), 0.3);
                if lod < 2 && i % 2 == 0 {
                    whorl(&mut b, &mut rng, foot + Vec3::Y * r * 0.4, 0.55 + 0.12 * tall, [11, 6][lod], [3, 2][lod], 0.05);
                }
            }
            (b, [30.0, 110.0, 1300.0][lod])
        })
        .collect();
    built(lods)
}

/// Grey thorn scrub: crooked stems that fork at every joint, more thorns than leaves.
pub(super) fn thorn_bush(seed: u32, variant: u32) -> Built {
    // Height, how far it spreads, stems, and how flat they start.
    let (tall, wide, stems, flat) = [(0.75, 0.95, 18, 0.45), (0.42, 1.25, 20, 0.18), (1.15, 0.95, 15, 0.70)][variant as usize % 3];
    let mut rng = Rng::new(seed, 1);
    // Every branch once, so that all levels of detail are the same bush.
    let mut limbs: Vec<(Vec<Vec3>, f32)> = Vec::new();
    for i in 0..stems {
        let a = i as f32 * 2.3999 + rng.signed() * 0.5;
        let up = mix(flat, 1.45, rng.f().powf(1.6));
        let mut d = around(a) * up.cos() * wide + Vec3::Y * up.sin() * tall;
        let len = d.length() * rng.range(0.75, 1.15);
        d = d.normalize();
        let mut line = vec![around(a) * 0.05 - Vec3::Y * 0.04];
        for k in 0..5 {
            // Every joint turns the other way.
            let way = if k % 2 == 0 { 1.0 } else { -1.0 };
            let step = turn(d, perp(d), 0.42 * way * rng.range(0.6, 1.2));
            line.push(line[k] + (turn(step, d, a) - Vec3::Y * 0.04 * k as f32) * len / 5.0);
        }
        for k in 1..5 {
            let out = (line[k + 1] - line[k]).normalize_or(Vec3::Y);
            let side = turn(perp(out), out, rng.angle());
            let twig = (out * 0.5 + side + Vec3::Y * 0.3).normalize() * len * rng.range(0.22, 0.42);
            let bend = line[k] + twig * 0.55 + rng.in_sphere() * len * 0.05;
            limbs.push((vec![line[k], bend, line[k] + twig + Vec3::Y * 0.03 * len], 0.0045 * tall.sqrt()));
        }
        limbs.push((line, 0.013 * tall.sqrt()));
    }
    let lods = (0..3usize)
        .map(|lod| {
            let mut b = Builder::default();
            let mut rng = Rng::new(seed, 5);
            for (i, (line, r)) in limbs.iter().enumerate() {
                let stem = line.len() > 3;
                let tone = rng.range(0.75, 1.15);
                if !(stem || lod == 0) || (lod == 2 && i % 2 == 1) {
                    continue;
                }
                let few: Vec<Vec3> = if lod == 0 { line.clone() } else { line.iter().step_by([1, 1, 5][lod]).copied().collect() };
                let last = few.len() - 1;
                let path: Vec<Knot> = few.iter().enumerate().map(|(k, &p)| Knot { p, r: r * [1.2, 2.0, 3.6][lod] * mix(1.0, 0.35, k as f32 / last as f32), sway: 0.3 * (p.y / tall).clamp(0.0, 1.0) }).collect();
                b.tube(&path, 3, layer::BARK_SMOOTH, 0.4, tone, |v| v.tint = Vec3::new(1.45, 1.18, 1.22) * tone);
                if lod > 0 {
                    continue;
                }
                // A pair of long pale thorns at every joint.
                for k in 1..if stem { line.len() } else { 2 } {
                    let d = (line[k] - line[k - 1]).normalize_or(Vec3::Y);
                    let side = turn(perp(d), d, rng.angle());
                    for s in [1.0, -1.0] {
                        let long = 0.055 * rng.range(0.6, 1.3) * tall.sqrt();
                        let knots = [Knot { p: line[k], r: 0.0032, sway: 0.2 }, Knot { p: line[k] + (side * s + d * 0.4) * long, r: 0.0003, sway: 0.2 }];
                        b.tube(&knots, 3, layer::BARK_SMOOTH, 0.4, 0.3, |v| v.tint = Vec3::new(1.95, 1.75, 1.45));
                    }
                }
            }
            // Leaves the size of a fingernail, grey-green or already red, at the ends of the twigs.
            for (i, (line, _)) in limbs.iter().enumerate() {
                if i % [1, 2, 4][lod] != 0 {
                    continue;
                }
                let tip = line[line.len() - 1];
                let size = tall.sqrt() * [0.12, 0.26, 0.46][lod] * rng.range(0.7, 1.3);
                let d = (tip.normalize_or(Vec3::Y) + rng.dir() * 0.7).normalize();
                let red = rng.chance(0.18);
                let tint = if red { Vec3::new(1.9, 0.55, 0.6) } else { Vec3::new(1.55, 1.02, 1.75) } * rng.range(0.7, 1.15);
                let phase = rng.f();
                b.ribbon(&[tip - d * size * 0.6, tip + d * size * 0.6], turn(perp(d), d, rng.angle()), |_| size * 0.5, 0.0, FULL, 1, |v, t, _| {
                    v.layer = layer::SPRAY_NARROW;
                    v.tint = tint;
                    v.n = (tip.normalize_or(Vec3::Y) + Vec3::Y * 0.5).normalize();
                    v.sway = 0.3;
                    v.flutter = 0.3 * t;
                    v.phase = phase;
                });
            }
            for v in &mut b.verts {
                v.ao *= mix(0.35, 1.0, smooth(0.0, 0.7 * tall, v.p.y + 0.35 * v.p.with_y(0.0).length()));
            }
            (b, [7.0, 24.0, 60.0][lod])
        })
        .collect();
    built(lods)
}

/// Tufts of grass that dried where they stood: straw, some of it grey with age.
pub(super) fn straw(seed: u32, variant: u32) -> Built {
    let mut b = forest_grass(seed, [1, 3, 4, 2][variant as usize % 4]);
    let old = [0.0, 0.55, 0.15, 0.3][variant as usize % 4];
    for (mesh, _) in &mut b.lods {
        for v in &mut mesh.verts {
            // The shader paints it straw, these only shade it.
            v.tint = Vec3::new(1.0, 0.96, 0.88).lerp(Vec3::new(0.72, 0.76, 0.92), old) * 0.62 * v.tint.y.clamp(0.5, 1.2);
        }
    }
    b
}

/// Blue-green skin with a bloom of wax, blushing red towards the end where the sun burns it.
fn flesh(t: f32, tone: f32, red: f32) -> Vec3 {
    let body = Vec3::new(0.86, 1.42, 1.30).lerp(Vec3::new(1.05, 1.75, 1.62), smooth(0.0, 0.6, t));
    (body.lerp(Vec3::new(1.95, 0.52, 0.55), smooth(0.80, 1.0, t) * red)) * tone
}

/// A thick leaf, keeled below and hollowed above, along `spine`.
#[allow(clippy::too_many_arguments)]
fn tongue(b: &mut Builder, spine: &[Vec3], half: f32, thick: f32, cols: u32, tone: f32, red: f32) {
    let first = b.verts.len() as u32;
    let n = spine.len();
    let mut side = (spine[1] - spine[0]).cross(Vec3::Y).normalize_or(Vec3::X);
    for (i, &p) in spine.iter().enumerate() {
        let d = (spine[(i + 1).min(n - 1)] - spine[i.saturating_sub(1)]).normalize_or(Vec3::Y);
        side = (side - d * side.dot(d)).normalize_or(perp(d));
        let up = side.cross(d);
        let t = i as f32 / (n - 1) as f32;
        let w = half * (0.62 + 0.38 * smooth(0.0, 0.45, t)) * (1.0 - t.powf(3.2)).max(0.0).powf(0.7);
        let h = thick * (1.0 - 0.55 * t) * (1.0 - t.powi(6)).max(0.0).sqrt();
        for c in 0..=cols {
            let a = c as f32 / cols as f32 * TAU;
            let (s, k) = a.sin_cos();
            // Full below, nearly flat on top, with a thin edge.
            let y = if s < 0.0 { s.powi(3) * 0.4 + s * 0.6 } else { 0.22 * s };
            b.push(V {
                p: p + side * k * w + up * y * h,
                n: (side * k * h + up * s * w).normalize_or(up),
                uv: Vec2::new(c as f32 / cols as f32, t * 0.6),
                tint: flesh(t, tone * mix(1.0, 1.25, smooth(0.8, 1.0, k.abs())), red),
                layer: layer::BARK_SMOOTH,
                ..V::default()
            });
        }
    }
    b.grid(first, cols, n as u32 - 1, false);
}

/// Low plants that store water: open rosettes of thick tongues, huddles of curled fingers, and split pebbles that turn
/// out to be alive.
pub(super) fn water_keeper(seed: u32, variant: u32) -> Built {
    let lods = (0..3usize)
        .map(|lod| {
            let mut b = Builder::default();
            let mut rng = Rng::new(seed, 1);
            match variant % 4 {
                0 | 1 => {
                    let big = variant % 4 == 1;
                    // One large rosette with its young around it, or a carpet of small ones.
                    let heads = if big { 4 } else { 5 };
                    for h in 0..heads {
                        let a = h as f32 * 2.3999 + rng.signed() * 0.3;
                        let (size, at) = match (big, h) {
                            (true, 0) => (0.62, Vec3::ZERO),
                            (true, _) => (rng.range(0.16, 0.26), around(a) * rng.range(0.55, 0.75)),
                            _ => (rng.range(0.15, 0.30), around(a) * 0.17 * (h as f32).sqrt() * rng.range(0.8, 1.2)),
                        };
                        let n = if big && h == 0 { 21 } else { 10 };
                        let (start, tone, red) = (rng.angle(), rng.range(0.85, 1.12), rng.range(0.5, 1.0));
                        for i in 0..n {
                            let t = (i as f32 + 0.5) / n as f32;
                            let up = mix(1.35, 0.18, t.powf(0.8)) + rng.signed() * 0.08;
                            let long = size * mix(0.45, 1.0, t.powf(0.6)) * rng.range(0.88, 1.1);
                            if lod == 2 && i % 2 == 1 {
                                continue;
                            }
                            let out = around(start + i as f32 * 2.3999);
                            let d = out * up.cos() + Vec3::Y * up.sin();
                            // They bend back up at the end.
                            let spine = arch(at + out * size * 0.06 - Vec3::Y * size * 0.05, d, long, -0.7 * t, [4, 2, 2][lod]);
                            tongue(&mut b, &spine, long * [0.17, 0.17, 0.26][lod], long * 0.17, [6, 4, 3][lod], tone, red);
                        }
                        for v in &mut b.verts {
                            if v.p.distance(at) < size * 0.3 {
                                v.ao = v.ao.min(mix(0.4, 1.0, smooth(0.0, size * 0.3, v.p.distance(at))));
                            }
                        }
                    }
                }
                2 => {
                    // Fingers of all lengths, leaning out, the ends curled in.
                    for i in 0..13 {
                        let q = ((i as f32 + 0.4) / 13.0).sqrt();
                        let a = i as f32 * 2.3999 + rng.signed() * 0.4;
                        let long = mix(0.95, 0.30, q) * rng.range(0.7, 1.15);
                        let out = around(a);
                        let line = {
                            let mut line = vec![out * q * 0.26 - Vec3::Y * 0.05];
                            let mut d = (Vec3::Y + out * q * 0.7).normalize();
                            for k in 0..14 {
                                let t = k as f32 / 14.0;
                                d = turn(d, Vec3::Y.cross(out), -0.02 + 0.42 * smooth(0.55, 1.0, t));
                                line.push(line[k] + d * long / 14.0);
                            }
                            line
                        };
                        let (tone, red) = (rng.range(0.8, 1.15), rng.range(0.6, 1.0));
                        let n = [12, 6, 3][lod];
                        let r = long * 0.075 + 0.018;
                        let path: Vec<Knot> = (0..=n)
                            .map(|k| {
                                let t = k as f32 / n as f32;
                                Knot { p: along(&line, t), r: r * mix(1.0, 0.72, t) * (1.02 - smooth(0.86, 1.0, t)).max(0.12).sqrt(), sway: 0.0 }
                            })
                            .collect();
                        let from = b.verts.len();
                        b.tube(&path, [8, 5, 3][lod], layer::BARK_SMOOTH, 0.6, rng.f(), |_| {});
                        let row = [8, 5, 3][lod] + 1;
                        for (j, v) in b.verts[from..].iter_mut().enumerate() {
                            let t = ((j / row) as f32 / n as f32).min(1.0);
                            v.tint = flesh(t, tone * if j % 2 == 0 { 1.0 } else { 0.78 }, red);
                            v.ao = mix(0.45, 1.0, smooth(0.0, 0.25, v.p.y));
                        }
                    }
                }
                _ => {
                    // Pairs of round halves, half buried, coloured like the gravel. Up to three lie close together.
                    for i in 0..9 {
                        let q = (i as f32 / 9.0).sqrt();
                        let r = rng.range(0.07, 0.13) * mix(1.25, 0.8, q);
                        let at = around(i as f32 * 2.3999) * q * 0.42 + rng.in_sphere().with_y(0.0) * 0.05;
                        let cleft = around(rng.angle());
                        let tone = rng.range(0.85, 1.15);
                        let warm = rng.f();
                        let from = b.verts.len();
                        lump(&mut b, [6, 3, 2][lod], |d| {
                            let x = d.dot(cleft);
                            let split = (-(x / 0.16).powi(2)).exp() * smooth(0.0, 0.5, d.y);
                            at + d * r * Vec3::new(1.0, 0.85, 1.0) * (1.0 - 0.34 * split) * (1.0 + 0.10 * (d.dot(cleft.cross(Vec3::Y)) * 3.0).cos()) + Vec3::Y * r * 0.25
                        });
                        for v in &mut b.verts[from..] {
                            let x = (v.p - at).dot(cleft).abs() / r;
                            let lip = smooth(0.42, 0.10, x) * smooth(0.55, 0.9, (v.p.y - at.y) / r);
                            v.layer = layer::BARK_SMOOTH;
                            v.uv *= 3.0;
                            v.tint = Vec3::new(1.55, 1.35, 1.25).lerp(Vec3::new(1.15, 1.45, 1.25), warm).lerp(Vec3::new(1.95, 0.45, 0.50), lip) * tone;
                            v.ao = mix(0.5, 1.0, smooth(-0.1, 0.6, (v.p.y - at.y) / r));
                        }
                    }
                    b.smooth_solid();
                }
            }
            orient(&mut b);
            (b, [5.0, 15.0, 50.0][lod])
        })
        .collect();
    built(lods)
}

/// Stones without a trace of green: undercut by blown sand, split by the heat, lying in slabs, or strewn small.
pub(super) fn bare_stone(seed: u32, variant: u32) -> Built {
    let mut rng = Rng::new(seed, 1);
    let kind = variant % 5;
    // Middle, size, and the faces each has broken along.
    struct Piece {
        at: Vec3,
        size: Vec3,
        cuts: Vec<(Vec3, f32)>,
        seed: u32,
    }
    let mut pieces = Vec::new();
    let mut piece = |rng: &mut Rng, at: Vec3, size: Vec3, cuts: usize, deep: f32| {
        let cuts = (0..cuts).map(|_| (rng.dir(), rng.range(deep, 0.92))).collect();
        pieces.push(Piece { at, size, cuts, seed: rng.u32() });
    };
    match kind {
        0 => piece(&mut rng, Vec3::Y * 0.52, Vec3::new(1.15, 0.72, 0.95), 5, 0.75),
        1 => {
            // A worn-down shelf: one broad slab, what is left of the next on one side of it, and a piece that fell off.
            piece(&mut rng, Vec3::Y * 0.05, Vec3::new(1.55, 0.26, 1.15), 10, 0.62);
            piece(&mut rng, Vec3::new(-0.55, 0.34, 0.20), Vec3::new(0.80, 0.21, 0.70), 9, 0.62);
            piece(&mut rng, Vec3::new(1.35, 0.03, -0.65), Vec3::new(0.38, 0.17, 0.50), 9, 0.62);
        }
        2 => {
            // Cracked through the middle, one half leaning away.
            piece(&mut rng, Vec3::new(-0.52, 0.34, 0.0), Vec3::new(0.55, 0.80, 0.85), 10, 0.60);
            piece(&mut rng, Vec3::new(0.50, 0.22, 0.08), Vec3::new(0.50, 0.60, 0.80), 10, 0.60);
        }
        k => {
            for i in 0..[13, 8][k as usize - 3] {
                let q = (i as f32 / 13.0).sqrt();
                let r = rng.range(0.05, 0.16) * if i == 0 { 1.6 } else { 1.0 } * [0.8, 1.3][k as usize - 3];
                let at = around(i as f32 * 2.3999 + rng.signed() * 0.6) * q * 0.9 + Vec3::Y * r * 0.18;
                let size = Vec3::new(rng.range(0.8, 1.3), rng.range(0.4, 0.7), rng.range(0.7, 1.1)) * r;
                piece(&mut rng, at, size, 6, 0.65);
            }
        }
    }
    let detail = if kind < 3 { [[11u32, 5, 3], [7, 4, 2], [8, 4, 2]][kind as usize] } else { [3, 2, 1] };
    let lods = (0..3usize)
        .map(|lod| {
            let mut b = Builder::default();
            for (i, s) in pieces.iter().enumerate() {
                if kind >= 3 && lod == 2 && i % 2 == 1 {
                    continue;
                }
                let from = b.verts.len();
                lump(&mut b, detail[lod], |d| {
                    let mut p = d * (1.0 + 0.16 * fbm3(d * 1.5, 3, s.seed));
                    for &(n, k) in &s.cuts {
                        p -= n * (p.dot(n) - k).max(0.0) * 0.92;
                    }
                    p *= 1.0 + 0.05 * fbm3(p * 4.0, 3, s.seed + 2);
                    if kind == 0 {
                        // Sand blows knee high and has worn the foot thin, in bands.
                        let low = smooth(-0.05, -0.65, p.y);
                        let worn = 1.0 - 0.34 * low + 0.03 * (p.y * 17.0).sin();
                        p *= Vec3::new(worn, 1.0, worn);
                    }
                    s.at + p * s.size
                });
                let mut own = Rng::new(s.seed, 3);
                let tone = own.range(0.85, 1.12);
                for v in &mut b.verts[from..] {
                    v.tint = Vec3::new(1.95, 1.34, 0.90) * tone;
                }
            }
            b.smooth_solid();
            orient(&mut b);
            for v in &mut b.verts {
                let bed = fbm3(Vec3::new(v.p.x * 0.4, v.p.y * 5.0, v.p.z * 0.4), 3, seed + 9);
                v.tint *= 1.0 + 0.35 * bed;
                // Sun-baked on top, dusty at the foot.
                v.tint = v.tint.lerp(Vec3::new(1.55, 0.98, 0.66), 0.5 * smooth(0.5, 0.95, v.n.y)).min(Vec3::splat(2.0));
                v.ao = mix(0.45, 1.0, smooth(-0.1, if kind < 3 { 0.45 } else { 0.08 }, v.p.y)) * mix(0.6, 1.0, smooth(-0.8, 0.3, v.n.y));
            }
            (b, [[14.0, 45.0, 140.0], [9.0, 24.0, 60.0]][(kind >= 3) as usize][lod])
        })
        .collect();
    built(lods)
}
