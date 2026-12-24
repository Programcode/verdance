//! The species list.

use super::mesh::*;
use super::util::*;
use super::*;
use glam::Vec3;

/// Species data, builder and number of variants.
pub(super) fn species() -> Vec<(Species, Make, u32)> {
    let base = |name, kind| Species {
        name,
        kind,
        variants: Vec::new(),
        height: 0.0,
        radius: 0.0,
        trunk_radius: 0.0,
        scale: [0.8, 1.2],
        max_slope: 1.0,
        moisture: [0.0, 1.0],
        density: 100.0,
        clumping: 0.3,
        patch: 20.0,
        align: 0.0,
        light: [0.0; 3],
    };
    vec![
        (
            Species {
                trunk_radius: 1.6,
                scale: [0.85, 1.1],
                max_slope: 0.7,
                density: 18.0,
                clumping: 0.15,
                patch: 90.0,
                ..base("finroot", Kind::Canopy)
            },
            tree::finroot,
            7,
        ),
        (
            Species {
                trunk_radius: 0.35,
                max_slope: 0.9,
                density: 90.0,
                clumping: 0.35,
                patch: 45.0,
                ..base("lacewood", Kind::Midstorey)
            },
            tree::lacewood,
            3,
        ),
        (
            Species {
                trunk_radius: 0.22,
                max_slope: 0.9,
                moisture: [0.45, 1.0],
                density: 70.0,
                clumping: 0.6,
                patch: 30.0,
                ..base("tree fern", Kind::TreeFern)
            },
            tree_fern,
            3,
        ),
        (
            Species {
                max_slope: 1.4,
                moisture: [0.3, 1.0],
                density: 2600.0,
                clumping: 0.5,
                patch: 9.0,
                align: 0.4,
                ..base("sword fern", Kind::Fern)
            },
            sword_fern,
            4,
        ),
        (
            Species {
                max_slope: 1.0,
                moisture: [0.4, 1.0],
                density: 1300.0,
                clumping: 0.65,
                patch: 12.0,
                align: 0.2,
                ..base("elephant leaf", Kind::Broadleaf)
            },
            elephant_leaf,
            4,
        ),
        (
            Species {
                max_slope: 1.0,
                moisture: [0.2, 1.0],
                density: 260.0,
                clumping: 0.6,
                patch: 22.0,
                ..base("thicket", Kind::Shrub)
            },
            thicket,
            4,
        ),
        (
            Species {
                density: 0.0,
                ..base("hanging vine", Kind::Vine)
            },
            hanging_vine,
            4,
        ),
        (
            Species {
                max_slope: 2.0,
                moisture: [0.4, 1.0],
                density: 2200.0,
                clumping: 0.6,
                patch: 6.0,
                align: 1.0,
                ..base("moss clump", Kind::Moss)
            },
            moss_clump,
            3,
        ),
        (
            Species {
                max_slope: 1.2,
                density: 9000.0,
                clumping: 0.5,
                patch: 14.0,
                align: 0.5,
                ..base("forest grass", Kind::Grass)
            },
            forest_grass,
            5,
        ),
        (
            Species {
                max_slope: 1.4,
                moisture: [0.2, 1.0],
                density: 6000.0,
                clumping: 0.3,
                patch: 8.0,
                align: 1.0,
                ..base("carpet", Kind::Carpet)
            },
            carpet,
            6,
        ),
        (
            Species {
                trunk_radius: 0.5,
                max_slope: 0.5,
                density: 14.0,
                clumping: 0.2,
                patch: 40.0,
                align: 1.0,
                ..base("fallen log", Kind::Log)
            },
            fallen_log,
            3,
        ),
        (
            Species {
                trunk_radius: 0.9,
                scale: [0.4, 1.8],
                max_slope: 2.0,
                density: 45.0,
                clumping: 0.6,
                patch: 35.0,
                align: 0.7,
                ..base("mossy boulder", Kind::Boulder)
            },
            mossy_boulder,
            4,
        ),
        (
            Species {
                max_slope: 1.0,
                moisture: [0.35, 1.0],
                density: 160.0,
                clumping: 0.85,
                patch: 16.0,
                align: 0.2,
                light: [0.30, 0.11, 0.014],
                ..base("ember crown", Kind::Accent)
            },
            ember_crown,
            3,
        ),
        (
            Species {
                max_slope: 3.0,
                moisture: [0.3, 1.0],
                density: 120.0,
                clumping: 0.9,
                patch: 9.0,
                align: 0.5,
                light: [0.010, 0.085, 0.075],
                ..base("ghost trumpet", Kind::Fungus)
            },
            ghost_trumpet,
            4,
        ),
        (
            Species {
                trunk_radius: 0.4,
                scale: [0.9, 1.15],
                max_slope: 0.7,
                density: 0.4,
                clumping: 0.0,
                patch: 200.0,
                light: [0.85, 0.31, 0.04],
                ..base("beacon tree", Kind::Beacon)
            },
            tree::beacon,
            2,
        ),
        (
            Species {
                trunk_radius: 1.6,
                scale: [0.9, 1.1],
                max_slope: 0.45,
                density: 0.5,
                clumping: 0.0,
                patch: 150.0,
                light: [0.012, 0.095, 0.085],
                ..base("root giant", Kind::Giant)
            },
            giants::giant,
            4,
        ),
        (
            Species {
                max_slope: 9.0,
                moisture: [0.0, 1.0],
                density: 700.0,
                clumping: 0.8,
                patch: 14.0,
                light: [0.14, 0.04, 0.007],
                ..base("water plant", Kind::Water)
            },
            giants::water_plant,
            4,
        ),
        (Species { density: 0.0, ..base("moss beard", Kind::Beard) }, giants::beard, 3),
        // Where it hardly rains. New ones go to the end: the seed of each comes from its place in this list.
        (Species { trunk_radius: 0.5, max_slope: 0.6, density: 0.0, ..base("pipe tree", Kind::Pipes) }, arid::pipe_tree, 3),
        (Species { max_slope: 0.9, density: 0.0, ..base("thorn bush", Kind::Thorn) }, arid::thorn_bush, 3),
        (Species { max_slope: 0.9, density: 0.0, ..base("water keeper", Kind::Keeper) }, arid::water_keeper, 4),
        (Species { trunk_radius: 0.7, max_slope: 1.6, density: 0.0, ..base("bare stone", Kind::Stone) }, arid::bare_stone, 5),
        (Species { max_slope: 1.2, density: 0.0, ..base("straw", Kind::Straw) }, arid::straw, 4),
    ]
}

/// Centre line of a leaf that leaves `base` along `dir` and bends down by `droop` radians.
pub fn arch(base: Vec3, dir: Vec3, len: f32, droop: f32, n: usize) -> Vec<Vec3> {
    let side = dir.cross(Vec3::Y).normalize_or(Vec3::X);
    let mut out = vec![base];
    let mut p = base;
    for i in 0..n {
        let t = (i as f32 + 0.5) / n as f32;
        // Bends more towards the tip, and never past straight down.
        let d = turn(dir, side, -droop * t.powf(1.3));
        p += d * len / n as f32;
        out.push(p);
    }
    out
}

/// Directions for the leaves of a rosette: outer ones lie flatter.
fn rosette(rng: &mut Rng, n: usize, inner: f32, outer: f32) -> Vec<(Vec3, f32)> {
    let start = rng.angle();
    (0..n)
        .map(|i| {
            let t = (i as f32 + 0.5) / n as f32;
            let a = start + i as f32 * 2.3999 + rng.signed() * 0.25;
            let up = mix(inner, outer, t.powf(0.8)) + rng.signed() * 0.12;
            (around(a) * up.cos() + Vec3::Y * up.sin(), t)
        })
        .collect()
}

const TREE_FROND: Rect = Rect(0.0, 0.0, 0.5, 1.0);
const SWORD_FROND: Rect = Rect(0.5, 0.0, 0.5, 1.0);

/// A frond as a textured strip with a shallow V across it.
#[allow(clippy::too_many_arguments)]
fn flat_frond(b: &mut Builder, spine: &[Vec3], half: f32, rect: Rect, cols: u32, tint: Vec3, sway: f32, phase: f32) {
    let across = (spine[1] - spine[0]).cross(Vec3::Y).normalize_or(Vec3::X);
    b.ribbon(spine, across, |_| half, -0.22, rect, cols, |v, t, _| {
        v.layer = layer::FROND;
        v.tint = tint * mix(0.8, 1.12, t);
        v.sway = sway + 0.35 * t * t;
        v.flutter = t * 0.7;
        v.phase = phase;
        v.n = (v.n + Vec3::Y * 0.4).normalize();
    });
}

/// A frond whose pinnae are separate little leaves.
#[allow(clippy::too_many_arguments)]
fn full_frond(
    b: &mut Builder,
    rng: &mut Rng,
    spine: &[Vec3],
    pairs: usize,
    half: f32,
    sword: bool,
    tint: Vec3,
    sway: f32,
    phase: f32,
) {
    let n = spine.len() - 1;
    let len: f32 = spine.windows(2).map(|w| w[0].distance(w[1])).sum();
    let at = |t: f32| {
        let x = (t * n as f32).min(n as f32 - 1e-3);
        let i = x as usize;
        let a = spine[i.saturating_sub(1)];
        let c = spine[(i + 2).min(n)];
        (spine[i].lerp(spine[i + 1], x - i as f32), (c - a).normalize())
    };
    let knots: Vec<Knot> = (spine.iter().enumerate())
        .map(|(i, &p)| {
            let t = i as f32 / n as f32;
            Knot { p, r: len * mix(0.0055, 0.0012, t), sway: sway + 0.35 * t * t }
        })
        .collect();
    b.tube(&knots, 3, layer::BARK_FERN, 0.7, phase, |v| v.tint = Vec3::new(1.1, 1.3, 0.8));
    for i in 0..pairs {
        let t = 0.10 + 0.89 * (i as f32 + 0.5) / pairs as f32;
        let reach = half
            * if sword {
                leaves::sword_reach(t)
            } else {
                smooth(-0.12, 0.30, t) * (1.0 - t).powf(0.62) * 1.22 + 0.03
            };
        for side in [-1.0f32, 1.0] {
            let (p, d) = at((t + 0.25 * side / pairs as f32).clamp(0.0, 1.0));
            let across = d.cross(Vec3::Y).normalize_or(Vec3::X) * side;
            let up = across.cross(d) * side;
            let lean = mix(0.12, 0.85, t * t) + rng.signed() * 0.06;
            let dir = (across + d * lean + up * rng.range(-0.02, 0.22)).normalize();
            let col = rng.below(2) as f32 * 0.25 + if sword { 0.5 } else { 0.0 };
            let wide = if sword { len * 0.0155 } else { reach * 0.135 + 0.01 };
            let segs = if sword { 1 } else { 2 };
            let q = arch(p, dir, reach, 0.55 + 0.3 * rng.f(), segs);
            let tone = tint * rng.range(0.88, 1.12) * mix(0.8, 1.15, t);
            b.ribbon(&q, d * side, |_| wide, 0.0, Rect(col, 0.0, 0.25, 1.0), 1, |v, k, _| {
                v.layer = layer::PINNA;
                v.tint = tone * mix(0.85, 1.1, k);
                v.sway = sway + 0.35 * t * t;
                v.flutter = 0.25 + 0.6 * k;
                v.phase = phase + 0.13 * k;
                v.n = (v.n * side + up * 0.6 + Vec3::Y * 0.35).normalize_or(up);
            });
        }
    }
}

/// Small ferns that sit on other things.
pub fn fern_rosette(b: &mut Builder, seed: u32, at: Vec3, size: f32, n: usize, segs: usize) {
    let mut rng = Rng::new(seed, 40);
    for (d, t) in rosette(&mut rng, n, 1.2, 0.25) {
        let len = size * rng.range(0.7, 1.1) * mix(0.8, 1.0, t);
        let spine = arch(at, d, len, rng.range(1.0, 1.7), segs.max(1));
        let tint = Vec3::splat(rng.range(0.75, 1.2));
        flat_frond(b, &spine, len * 0.17, SWORD_FROND, 1, tint, 0.1, rng.f());
    }
}

/// Crimson leaves of the ember crown.
pub fn ember_rosette(b: &mut Builder, seed: u32, at: Vec3, size: f32, n: usize, cols: usize) {
    let mut rng = Rng::new(seed, 41);
    for (d, t) in rosette(&mut rng, n, 1.35, 0.35) {
        let len = size * rng.range(0.8, 1.1) * mix(0.75, 1.0, t);
        let spine = arch(at, d, len, rng.range(0.5, 1.3), if cols > 1 { 5 } else { 2 });
        let across = d.cross(Vec3::Y).normalize_or(Vec3::X);
        // Older outer leaves turn dark, the heart glows.
        let tint = Vec3::new(1.35, 1.25, 1.0).lerp(Vec3::new(0.6, 0.55, 0.7), t) * rng.range(0.85, 1.15);
        let phase = rng.f();
        b.ribbon(
            &spine,
            across,
            |_| len * 0.105,
            -0.35,
            Rect(0.0, 0.0, 0.5, 1.0),
            cols.max(1) as u32,
            |v, k, _| {
                v.layer = layer::ACCENT;
                v.tint = tint;
                v.sway = 0.25 * k * k;
                v.flutter = 0.5 * k;
                v.phase = phase;
            },
        );
    }
}

fn sword_fern(seed: u32, _variant: u32) -> Built {
    let mut rng = Rng::new(seed, 1);
    let size = rng.range(0.75, 1.25);
    let n = 10 + rng.below(4);
    let fronds: Vec<_> = rosette(&mut rng, n, 1.35, 0.45)
        .into_iter()
        .map(|(d, t)| {
            let len = size * rng.range(0.8, 1.1) * mix(0.75, 1.0, t);
            (d, len, rng.range(1.0, 1.75), rng.range(0.85, 1.12), rng.f())
        })
        .collect();
    let mut lods = Vec::new();
    for lod in 0..3 {
        let mut b = Builder::default();
        let mut rng = Rng::new(seed, 2);
        for (i, &(d, len, droop, tone, phase)) in fronds.iter().enumerate() {
            let base = d.with_y(0.0) * 0.05 - Vec3::Y * 0.02;
            let tint = Vec3::splat(tone);
            match lod {
                0 => {
                    let spine = arch(base, d, len, droop, 6);
                    full_frond(&mut b, &mut rng, &spine, 21, len * 0.165, true, tint, 0.05, phase);
                }
                1 => {
                    let spine = arch(base, d, len, droop, 9);
                    flat_frond(&mut b, &spine, len * 0.18, SWORD_FROND, 2, tint, 0.05, phase);
                }
                _ if i % 4 != 3 => {
                    let spine = arch(base, d, len, droop, 2);
                    flat_frond(&mut b, &spine, len * 0.21, SWORD_FROND, 1, tint, 0.05, phase);
                }
                _ => {}
            }
        }
        b.occlude(0.12, 0.35, true);
        lods.push((b, [7.0, 22.0, 60.0][lod]));
    }
    Built { lods, attach: Vec::new(), lamps: Vec::new() }
}

/// Spiral of a young frond that has not opened yet.
fn crozier(b: &mut Builder, base: Vec3, dir: Vec3, len: f32, r: f32, side: Vec3, look: impl Fn(&mut V)) {
    let mut path = Vec::new();
    let (mut p, mut d) = (base, dir);
    let n = 22;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        path.push(Knot { p, r: r * mix(1.0, 0.45, t), sway: 0.3 * t * t });
        let curl = smooth(0.35, 1.0, t).powf(1.3) * 1.15;
        d = turn(d, side, -curl);
        p += d * len / n as f32 * mix(1.25, 0.45, t);
    }
    b.tube(&path, 5, layer::BARK_FERN, 0.7, 0.4, look);
}

fn tree_fern(seed: u32, _variant: u32) -> Built {
    let mut rng = Rng::new(seed, 1);
    let height = rng.range(2.6, 6.2);
    let reach = rng.range(2.0, 2.9);
    let (lean, twist) = (around(rng.angle()) * rng.range(0.1, 0.8), rng.angle());
    let axis = |t: f32| lean * t * t + around(twist + 2.5 * t) * 0.14 * (t * 4.0).sin() + Vec3::Y * height * t;
    let top = axis(1.0);
    let n = 17 + rng.below(6);
    let fronds: Vec<_> = rosette(&mut rng, n, 1.15, 0.12)
        .into_iter()
        .map(|(d, t)| {
            let len = reach * rng.range(0.85, 1.1) * mix(0.8, 1.0, t);
            (d, len, rng.range(0.9, 1.45), Vec3::splat(rng.range(0.85, 1.1)).lerp(Vec3::new(1.4, 1.3, 1.0), (1.0 - t) * 0.5), rng.f())
        })
        .collect();
    let mut lods = Vec::new();
    for lod in 0..3 {
        let mut b = Builder::default();
        let mut rng = Rng::new(seed, 2);
        let rows = [14, 6, 3][lod];
        let trunk: Vec<Knot> = (0..=rows)
            .map(|i| {
                let t = i as f32 / rows as f32;
                let p = axis(t) - Vec3::Y * 0.6 * (1.0 - t);
                Knot { p, r: 0.115 + 0.10 * (1.0 - t).powi(3) + 0.03 * smooth(0.8, 1.0, t), sway: 0.25 * t * t }
            })
            .collect();
        b.tube(&trunk, [12, 6, 4][lod], layer::BARK_FERN, 0.7, 0.0, |v| {
            let m = smooth(0.8, 0.0, v.p.y / height + 0.4 * noise3(v.p * 2.0, seed));
            v.moss = 0.75 * m;
        });
        for &(d, len, droop, tint, phase) in &fronds {
            let base = top + d.with_y(0.0) * 0.08;
            match lod {
                0 => {
                    let spine = arch(base, d, len, droop, 8);
                    full_frond(&mut b, &mut rng, &spine, 21, len * 0.19, false, tint, 0.28, phase);
                }
                1 => {
                    let spine = arch(base, d, len, droop, 6);
                    flat_frond(&mut b, &spine, len * 0.2, TREE_FROND, 2, tint, 0.28, phase);
                }
                _ => {
                    let spine = arch(base, d, len, droop, 3);
                    flat_frond(&mut b, &spine, len * 0.21, TREE_FROND, 1, tint, 0.28, phase);
                }
            }
        }
        // Old fronds hang as a brown skirt.
        for i in 0..[11, 7, 3][lod] {
            let a = i as f32 * 2.4 + 0.7;
            let d = (around(a) * 0.55 + Vec3::Y * 0.1).normalize();
            let len = reach * rng.range(0.45, 0.75);
            let spine = arch(top - Vec3::Y * 0.12, d, len, 2.3, 4);
            let tint = Vec3::new(1.55, 0.85, 0.75) * rng.range(0.5, 0.8);
            flat_frond(&mut b, &spine, len * 0.12, TREE_FROND, 1, tint, 0.2, rng.f());
        }
        if lod == 0 {
            for i in 0..4 {
                let a = i as f32 * 1.9 + twist;
                let d = (around(a) * 0.28 + Vec3::Y).normalize();
                crozier(&mut b, top, d, rng.range(0.7, 1.2), 0.028, perp(around(a)), |v| {
                    v.tint = Vec3::new(1.7, 1.5, 0.8);
                });
            }
        }
        b.occlude(0.3, 0.35, true);
        lods.push((b, [14.0, 45.0, 120.0][lod]));
    }
    Built { lods, attach: Vec::new(), lamps: Vec::new() }
}

/// Even variants: elephant leaves on long stalks. Odd: tall paddles that arch over.
fn elephant_leaf(seed: u32, variant: u32) -> Built {
    let mut rng = Rng::new(seed, 1);
    let paddle = variant % 2 == 0;
    let n = if paddle { 9 + rng.below(4) } else { 9 + rng.below(5) };
    let size = if paddle { rng.range(1.2, 1.9) } else { rng.range(0.55, 0.95) };
    let plan: Vec<_> = rosette(&mut rng, n, 1.45, if paddle { 0.95 } else { 0.80 })
        .into_iter()
        .map(|(d, t)| {
            let k = rng.range(0.65, 1.1) * mix(0.75, 1.0, t);
            (d, k, t, rng.range(0.8, 1.15), rng.f(), rng.signed())
        })
        .collect();
    let mut lods = Vec::new();
    for lod in 0..3usize {
        let mut b = Builder::default();
        let (rows, cols) = [(7, 4), (4, 4), (1, 1)][lod];
        for &(d, k, t, tone, phase, twist) in &plan {
            let tint = Vec3::splat(tone).lerp(Vec3::new(1.35, 1.25, 1.0), (1.0 - t) * 0.4);
            let stalk = size * k * if paddle { 0.55 } else { 1.7 };
            let path = arch(d.with_y(0.0) * 0.05 - Vec3::Y * 0.03, d, stalk, 0.45, [4, 2, 1][lod]);
            let end = *path.last().unwrap();
            let knots: Vec<Knot> = (path.iter().enumerate())
                .map(|(i, &p)| Knot {
                    p,
                    r: size * mix(0.022, 0.011, i as f32 / path.len() as f32),
                    sway: 0.22 * (i as f32 / path.len() as f32).powi(2),
                })
                .collect();
            if lod < 2 {
                b.tube(&knots, [5, 3][lod], layer::BARK_SMOOTH, 1.0, phase, |v| {
                    v.tint = Vec3::new(0.55, 0.95, 0.35);
                });
            }
            let out = around(d.z.atan2(d.x));
            let len = size * k * if paddle { 1.15 } else { 1.0 };
            let (dir, droop, half, rect) = if paddle {
                let d = (path[path.len() - 1] - path[path.len() - 2]).normalize();
                (d, 1.25, len * 0.15, Rect(0.64, 0.0, 0.36, 1.0))
            } else {
                ((out + Vec3::Y * mix(-0.05, -0.75, t)).normalize(), 0.75, len * 0.4, Rect(0.0, 0.0, 0.62, 1.0))
            };
            // The stalk meets a heart leaf inside its outline.
            let back = if paddle { 0.0 } else { paint::HEART_STALK * len };
            let mut spine = arch(end - dir * back, dir, len, droop, rows);
            if back > 0.0 {
                let fix = end - spine[0] - dir * back;
                spine.iter_mut().for_each(|p| *p += fix);
            }
            let across = turn(dir.cross(Vec3::Y).normalize_or(perp(dir)), dir, twist * 0.4);
            b.ribbon(&spine, across, |_| half, if paddle { -0.3 } else { 0.2 }, rect, cols, |v, k, s| {
                v.layer = layer::BROAD;
                v.tint = tint;
                v.sway = 0.22 + 0.2 * k;
                v.flutter = 0.3 + 0.5 * k.max(s.abs());
                v.phase = phase;
                // Soft waves along the rim.
                v.p += Vec3::Y * half * 0.13 * s * s * (k * 14.0 + phase * 6.0).sin();
            });
        }
        b.occlude(0.22, 0.45, true);
        lods.push((b, [10.0, 30.0, 80.0][lod]));
    }
    Built { lods, attach: Vec::new(), lamps: Vec::new() }
}

/// Whippy stems from one root, leafy from the knee up.
fn thicket(seed: u32, _variant: u32) -> Built {
    let mut rng = Rng::new(seed, 1);
    let height = rng.range(1.6, 3.9);
    let count = 6 + rng.below(4);
    let stems: Vec<_> = rosette(&mut rng, count, 1.45, 0.85)
        .into_iter()
        .map(|(d, t)| {
            let len = height * rng.range(0.8, 1.1) * mix(1.05, 0.75, t);
            (arch(d.with_y(0.0) * 0.12 - Vec3::Y * 0.1, d, len, rng.range(0.3, 0.95), 7), len, rng.f())
        })
        .collect();
    let lods = (0..3usize)
        .map(|lod| {
            let mut b = Builder::default();
            let mut rng = Rng::new(seed, 2);
            for (i, (path, len, phase)) in stems.iter().enumerate() {
                let sway = |t: f32| 0.35 * t * t;
                let knots: Vec<Knot> = (path.iter().enumerate().step_by([1, 2, 7][lod]))
                    .map(|(k, &p)| {
                        let t = k as f32 / 7.0;
                        Knot { p, r: len * mix(0.0085, 0.002, t), sway: sway(t) }
                    })
                    .collect();
                if lod < 2 || i % 2 == 0 {
                    b.tube(&knots, [5, 3, 3][lod], layer::BARK_SMOOTH, 1.0, *phase, |v| {
                        v.moss = 0.6 * smooth(0.8, 0.0, v.p.y);
                    });
                }
                for _ in 0..[26, 9, 3][lod] {
                    let t = mix(0.22, 1.0, rng.f().powf(0.7));
                    let x = (t * 7.0).min(6.999);
                    let k = x as usize;
                    let at = path[k].lerp(path[k + 1], x - k as f32);
                    let along = (path[k + 1] - path[k]).normalize();
                    let d = (along * 0.55 + around(rng.angle()) * 0.9 + rng.dir() * 0.35).normalize();
                    let s = height.sqrt() * rng.range(0.26, 0.42) * [1.0, 1.5, 2.4][lod];
                    let across = turn(d.cross(Vec3::Y).normalize_or(Vec3::X), d, rng.signed() * 0.9);
                    let spine = arch(at, d, s, 0.7, [2, 1, 1][lod]);
                    let ph = rng.f();
                    let tint = Vec3::splat(rng.range(0.8, 1.15)).lerp(Vec3::new(1.4, 1.35, 1.0), t * t * 0.5);
                    b.ribbon(&spine, across, |_| s * 0.5, 0.0, FULL, 1, |v, k, _| {
                        v.layer = layer::SPRAY_NARROW;
                        v.n = (v.n * 0.6 + d * 0.4 + Vec3::Y * 0.5).normalize();
                        v.tint = tint;
                        v.sway = sway(t) + 0.15 * k;
                        v.flutter = 0.3 + 0.6 * k;
                        v.phase = ph;
                    });
                }
            }
            b.occlude(0.35, 0.35, true);
            (b, [11.0, 34.0, 95.0][lod])
        })
        .collect();
    Built { lods, attach: Vec::new(), lamps: Vec::new() }
}

/// Four kinds by variant: bare liana, leafy vine, root bundle, moss-hung liana.
fn hanging_vine(seed: u32, variant: u32) -> Built {
    let mut rng = Rng::new(seed, 1);
    let kind = variant % 4;
    let len = [rng.range(14.0, 24.0), rng.range(7.0, 13.0), rng.range(9.0, 17.0), rng.range(9.0, 15.0)][kind as usize];
    let strands = [2, 2, 7, 1][kind as usize];
    let plan: Vec<_> = (0..strands)
        .map(|i| {
            let k = if i == 0 { 1.0 } else { rng.range(0.45, 0.95) };
            (around(rng.angle()) * if i == 0 { 0.0 } else { rng.range(0.1, 0.45) }, len * k, rng.f(), rng.range(0.6, 1.0))
        })
        .collect();
    let mut lods = Vec::new();
    for lod in 0..3usize {
        let mut b = Builder::default();
        let mut rng = Rng::new(seed, 2);
        let rows = [22, 9, 4][lod];
        for &(off, len, phase, fat) in plan.iter().take([9, 5, 2][lod]) {
            let r = fat * [0.045, 0.02, 0.018, 0.035][kind as usize] * [1.0, 1.25, 1.8][lod];
            let at = |t: f32| {
                let w = 0.10 + 0.22 * t;
                off * (1.0 - 0.5 * t)
                    + Vec3::new((t * 6.0 + phase * 6.3).sin() * w, -t * len, (t * 4.7 + phase * 9.0).cos() * w)
                    - Vec3::new((phase * 6.3).sin() * 0.1, 0.0, (phase * 9.0).cos() * 0.1)
            };
            let path: Vec<Knot> = (0..=rows)
                .map(|i| {
                    let t = i as f32 / rows as f32;
                    Knot { p: at(t), r: r * mix(1.0, 0.55, t), sway: t }
                })
                .collect();
            b.tube(&path, [5, 3, 3][lod], layer::BARK_SMOOTH, 0.5, phase, |v| {
                v.tint = Vec3::new(0.75, 0.68, 0.55);
                v.moss = 0.6 * smooth(0.0, 0.5, noise3(v.p * 1.2, seed));
            });
            let (rect, half, step) = match kind {
                1 => (Rect(0.0, 0.0, 0.5, 1.0), 0.22, 1.0),
                3 => (Rect(0.5, 0.0, 0.5, 1.0), 0.15, 0.42),
                _ => continue,
            };
            let cards = (len / step) as usize;
            for i in 0..cards {
                let (y, a, k) = (i as f32 * step / len, rng.angle(), rng.range(0.7, 1.15));
                if i % [1, 2, 4][lod] != 0 {
                    continue;
                }
                let grow = [1.0, 1.5, 2.3][lod];
                let l = if kind == 3 { 0.85 } else { 1.15 } * k * grow;
                let spine = [at(y), at((y + l * 0.5 / len).min(1.0)), at((y + l / len).min(1.0))];
                b.ribbon(&spine[..], around(a), |_| half * k * grow, 0.0, rect, 1, |v, t, _| {
                    v.layer = layer::VINE;
                    v.n = (v.n * 0.6 + Vec3::Y * 0.5).normalize();
                    v.sway = (y + t * l / len).min(1.0);
                    v.flutter = 0.6;
                    v.phase = phase + i as f32 * 0.17;
                    v.tint = Vec3::splat(0.8 + 0.3 * k);
                });
            }
        }
        lods.push((b, [18.0, 60.0, 160.0][lod]));
    }
    Built { lods, attach: Vec::new(), lamps: Vec::new() }
}

/// A low cushion with sprouts on it.
fn moss_clump(seed: u32, _variant: u32) -> Built {
    let mut rng = Rng::new(seed, 1);
    let (r, h) = (rng.range(0.22, 0.55), rng.range(0.10, 0.2));
    let shape = |a: f32, t: f32| {
        let d = around(a);
        let k = 1.0 + 0.35 * noise3(d * 1.6, seed) + 0.12 * noise3(d * 5.0, seed + 1);
        let bump = 1.0 + 0.3 * noise3(d * t * 4.0, seed + 2);
        d * r * k * t + Vec3::Y * (h * bump * (1.0 - t * t).max(0.0).sqrt() - 0.03 * t)
    };
    let lods = (0..3usize)
        .map(|lod| {
            let (cols, rows) = [(16, 5), (9, 3), (5, 1)][lod];
            let mut b = Builder::default();
            let first = b.verts.len() as u32;
            for i in 0..=rows {
                let t = (i as f32 / rows as f32).powf(0.75);
                for c in 0..=cols {
                    let p = shape(c as f32 / cols as f32 * std::f32::consts::TAU, t);
                    b.push(V {
                        p,
                        uv: glam::Vec2::new(p.x, p.z) / 0.8,
                        ao: mix(1.0, 0.45, t.powi(3)),
                        layer: layer::MOSS,
                        ..V::default()
                    });
                }
            }
            b.grid(first, cols, rows, false);
            b.smooth_solid();
            if b.verts[0].n.y < 0.0 {
                b.solid.chunks_mut(3).for_each(|t| t.swap(1, 2));
                b.smooth_solid();
            }
            let mut rng = Rng::new(seed, 3);
            for _ in 0..[16, 5, 0][lod] {
                let (a, t) = (rng.angle(), rng.f().sqrt() * 0.9);
                let p = shape(a, t);
                let d = (around(a) * t * 0.8 + Vec3::Y).normalize();
                let l = rng.range(0.05, 0.12);
                let phase = rng.f();
                b.ribbon(&[p - d * 0.01, p + d * l], around(rng.angle()), |_| l * 0.45, 0.0, Rect(0.5, 0.0, 0.5, 1.0), 1, |v, t, _| {
                    v.layer = layer::GRASS;
                    v.n = (Vec3::Y + d).normalize();
                    v.flutter = 0.3 * t;
                    v.phase = phase;
                    v.ao = mix(0.5, 1.0, t);
                });
            }
            (b, [6.0, 18.0, 40.0][lod])
        })
        .collect();
    Built { lods, attach: Vec::new(), lamps: Vec::new() }
}

/// Low turf, a plain tuft, tall drooping sedge, half dried grass that lies over, and a thin young tuft.
pub fn forest_grass(seed: u32, variant: u32) -> Built {
    struct Look {
        size: (f32, f32),
        /// Radius of its foot, metres.
        foot: f32,
        blades: u32,
        up: (f32, f32),
        droop: (f32, f32),
        wide: f32,
        /// Share of dead blades.
        dead: f32,
        /// How far it all lies over to one side.
        lie: f32,
    }
    let look = [
        Look { size: (0.20, 0.27), foot: 0.34, blades: 24, up: (0.45, 1.3), droop: (0.4, 1.4), wide: 1.5, dead: 0.08, lie: 0.0 },
        Look { size: (0.40, 0.50), foot: 0.17, blades: 22, up: (0.8, 1.45), droop: (0.5, 1.6), wide: 1.0, dead: 0.12, lie: 0.1 },
        Look { size: (0.75, 0.90), foot: 0.12, blades: 20, up: (0.85, 1.4), droop: (1.3, 2.5), wide: 1.0, dead: 0.10, lie: 0.15 },
        Look { size: (0.42, 0.55), foot: 0.24, blades: 22, up: (0.5, 1.3), droop: (0.6, 1.9), wide: 0.9, dead: 0.65, lie: 0.5 },
        Look { size: (0.30, 0.42), foot: 0.22, blades: 14, up: (0.6, 1.45), droop: (0.3, 1.2), wide: 1.1, dead: 0.0, lie: 0.25 },
    ];
    let look = &look[variant as usize % look.len()];
    let mut rng = Rng::new(seed, 1);
    let size = rng.range(look.size.0, look.size.1);
    let lie = around(rng.angle()) * look.lie;
    let dry = Vec3::new(1.42, 0.98, 1.9);
    let lods = (0..3usize)
        .map(|lod| {
            let mut b = Builder::default();
            if lod == 0 {
                let mut rng = Rng::new(seed, 2);
                for _ in 0..look.blades {
                    let a = rng.angle();
                    let base = around(a) * rng.f().sqrt() * look.foot - Vec3::Y * 0.02;
                    let up = rng.range(look.up.0, look.up.1);
                    let d = (around(a + rng.signed() * 0.7) * up.cos() + Vec3::Y * up.sin() + lie).normalize();
                    let len = size * rng.range(0.45, 1.2);
                    let spine = arch(base, d, len, rng.range(look.droop.0, look.droop.1), 2);
                    let col = rng.below(4) as f32 * 0.125;
                    let (phase, tone) = (rng.f(), rng.range(0.7, 1.25));
                    let color = if rng.chance(look.dead) { dry * tone * 0.8 } else { Vec3::splat(tone) };
                    let across = turn(d.cross(Vec3::Y).normalize_or(Vec3::X), d, rng.signed() * 0.9);
                    b.ribbon(&spine, across, |_| (len * 0.022 + 0.003) * look.wide, 0.0, Rect(col, 0.0, 0.125, 1.0), 1, |v, t, _| {
                        v.layer = layer::GRASS;
                        v.tint = color * mix(0.75, 1.15, t);
                        v.n = (v.n * 0.5 + Vec3::Y).normalize();
                        v.sway = 0.5 * t * t;
                        v.flutter = 0.6 * t;
                        v.phase = phase;
                        v.ao = mix(0.35, 1.0, t);
                    });
                }
            }
            {
                // Cards of uneven size that lean apart, so the outline is never one round fan. Up
                // close they fill in behind the single blades.
                let mut rng = Rng::new(seed, 3);
                let start = rng.angle();
                for i in 0..[3, 5, 3][lod] {
                    let a = start + i as f32 * 2.3999;
                    let base = around(a) * look.foot * rng.range(0.1, 0.65) - Vec3::Y * 0.02;
                    let tall = size * rng.range(0.65, 1.05) * [0.9, 1.0, 1.1][lod];
                    let d = (around(a + rng.signed()) * rng.range(0.1, 0.65) * look.up.0.cos() + Vec3::Y + lie).normalize();
                    // The whole fan, or one lopsided half of it.
                    let half = i >= 3;
                    let mut rect = [Rect(0.5, 0.0, 0.5, 1.0), Rect(0.5, 0.0, 0.25, 1.0), Rect(0.75, 0.0, 0.25, 1.0)][if half { 1 + rng.below(2) } else { 0 }];
                    if rng.chance(0.5) {
                        rect = Rect(rect.0 + rect.2, rect.1, -rect.2, rect.3);
                    }
                    let wide = (tall * 0.55).max(look.foot) * if half { 0.55 } else { 1.0 };
                    let spine = arch(base, d, tall, look.droop.0 * 0.6, [2, 2, 1][lod]);
                    let phase = rng.f();
                    let color = Vec3::splat(rng.range(0.8, 1.15)).lerp(dry * 0.8, look.dead);
                    b.ribbon(&spine, around(a + 1.2 + rng.signed() * 0.9), |_| wide, 0.0, rect, 1, |v, t, _| {
                        v.layer = layer::GRASS;
                        v.tint = color;
                        v.n = (v.n * 0.2 + Vec3::Y).normalize();
                        v.sway = 0.5 * t * t;
                        v.flutter = 0.5 * t;
                        v.phase = phase;
                        v.ao = mix(0.4, 1.0, t);
                    });
                }
            }
            (b, [6.0, 20.0, 45.0][lod])
        })
        .collect();
    Built { lods, attach: Vec::new(), lamps: Vec::new() }
}

/// Low herbs lying outwards over the soil.
fn carpet(seed: u32, variant: u32) -> Built {
    let mut rng = Rng::new(seed, 1);
    // 0 to 3 creep along the ground, 4 and 5 stand up to the knee.
    let stands = variant % 6 >= 4;
    let size = rng.range(0.42, 0.55);
    let lods = (0..3usize)
        .map(|lod| {
            let mut b = Builder::default();
            let mut rng = Rng::new(seed, 2);
            let n = if stands { [9, 6, 3] } else { [15, 10, 4] }[lod];
            for i in 0..n {
                let a = i as f32 * 2.3999 + rng.signed() * 0.3;
                let ring = (i as f32 / n as f32).sqrt();
                let base = around(a) * (ring * 0.75 - 0.45) * size;
                let up = if stands { mix(1.45, 0.85, ring) } else { mix(1.0, 0.28, ring) } + rng.signed() * 0.12;
                let d = around(a) * up.cos() + Vec3::Y * up.sin();
                let len = size * rng.range(0.75, 1.05) * [1.0, 1.1, 1.65][lod];
                let spine = arch(base - Vec3::Y * 0.03, d, len, up + 0.25, [2, 1, 1][lod]);
                let across = turn(d.cross(Vec3::Y).normalize_or(Vec3::X), d, rng.signed() * 0.25);
                // Each clump leans to one of the two herbs.
                let feather = rng.chance([0.15, 0.4, 0.65, 0.9, 0.0, 1.0][variant as usize % 6]);
                let rect = Rect(if feather { 0.5 } else { 0.0 }, 0.0, 0.5, 1.0);
                let (phase, tone) = (rng.f(), rng.range(0.8, 1.2));
                b.ribbon(&spine, across, |_| len * 0.38, 0.0, rect, 1, |v, t, _| {
                    v.layer = layer::CARPET;
                    v.n = (v.n * 0.5 + Vec3::Y).normalize();
                    v.tint = Vec3::splat(tone);
                    v.sway = 0.1 * t;
                    v.flutter = 0.5 * t;
                    v.phase = phase;
                    v.ao = mix(0.45, 1.0, t.max(ring * 0.7));
                });
            }
            (b, [6.0, 18.0, 45.0][lod])
        })
        .collect();
    Built { lods, attach: Vec::new(), lamps: Vec::new() }
}

fn fallen_log(seed: u32, _variant: u32) -> Built {
    let mut rng = Rng::new(seed, 1);
    let len = rng.range(5.0, 11.0);
    let r = rng.range(0.32, 0.62);
    let bow = rng.signed() * 0.05;
    let hollow = rng.range(0.55, 0.8);
    let mid = |t: f32| Vec3::new((t - 0.5) * len, r * 0.72 + 0.1 * (t * 9.0).sin() * r, bow * len * (1.0 - (2.0 * t - 1.0).powi(2)));
    let girth = |t: f32| r * mix(1.12, 0.82, t);
    let skin = |t: f32, a: f32| {
        let (s, c) = a.sin_cos();
        let q = Vec3::new(t * len * 0.8, c * 1.4, s * 1.4);
        let bump = 0.16 * noise3(q, seed) + 0.07 * noise3(q * 3.1, seed + 1);
        let sag = if s < -0.2 { 0.86 } else { 1.0 };
        mid(t) + Vec3::new(0.0, s * sag, c) * girth(t) * (1.0 + bump)
    };
    // Both ends are torn, not sawn.
    let torn = |end: f32, a: f32| {
        let n = noise3(Vec3::new(a.cos() * 2.2, a.sin() * 2.2, end * 9.0), seed + 5);
        (n + 0.4 * noise3(Vec3::new(a.cos() * 7.0, a.sin() * 7.0, end), seed + 6)) * 0.06
    };
    let mut lods = Vec::new();
    for lod in 0..3usize {
        let (cols, rows) = [(22u32, 22u32), (11, 8), (6, 3)][lod];
        let mut b = Builder::default();
        let tau = std::f32::consts::TAU;
        for i in 0..=rows {
            let t0 = i as f32 / rows as f32;
            for c in 0..=cols {
                let a = c as f32 / cols as f32 * tau;
                let edge = 1.0 - smooth(0.0, 0.18, t0.min(1.0 - t0));
                let t = t0 + torn(t0.round(), a) * edge;
                let p = skin(t, a);
                let up = a.sin();
                b.push(V {
                    p,
                    uv: glam::Vec2::new(c as f32 / cols as f32 * 2.0, t * len / 2.0),
                    layer: layer::BARK,
                    moss: smooth(-0.15, 0.65, up + 0.6 * noise3(p * 1.4, seed + 7)),
                    ao: mix(0.25, 1.0, smooth(-0.9, 0.2, up)),
                    tint: Vec3::new(0.95, 0.85, 0.75),
                    ..V::default()
                });
            }
        }
        b.grid(0, cols, rows, false);
        b.smooth_solid();
        // Hollow, rotten ends.
        for end in [0.0f32, 1.0] {
            let first = b.verts.len() as u32;
            let inward = 1.0 - 2.0 * end;
            let rings = [4, 2, 1][lod];
            for i in 0..=rings {
                let k = i as f32 / rings as f32;
                for c in 0..=cols {
                    let a = c as f32 / cols as f32 * tau;
                    let t = end + torn(end, a);
                    let rim = skin(t, a);
                    let m = mid(t);
                    let shrink = mix(1.0, hollow * 0.6, smooth(0.0, 0.5, k)) * mix(1.0, 0.2, smooth(0.5, 1.0, k));
                    let depth = inward * girth(end) * 1.6 * smooth(0.25, 1.0, k);
                    let p = m + (rim - m) * shrink + Vec3::X * depth;
                    let ray = Vec3::new(0.0, -a.sin(), -a.cos());
                    b.push(V {
                        p,
                        n: (Vec3::X * -inward * mix(1.0, 0.25, k) + ray * k).normalize(),
                        uv: glam::Vec2::new(c as f32 / cols as f32 * 3.0, k * 0.9),
                        layer: layer::WOOD,
                        ao: mix(0.9, 0.08, k),
                        moss: 0.5 * smooth(0.2, 0.8, a.sin()) * (1.0 - k),
                        ..V::default()
                    });
                }
            }
            let start = b.solid.len();
            b.grid(first, cols, rings as u32, false);
            if end == 1.0 {
                b.solid[start..].chunks_mut(3).for_each(|t| t.swap(1, 2));
            }
        }
        orient(&mut b);
        let mut rng = Rng::new(seed, 3);
        // Stubs of broken branches.
        for i in 0..3 {
            let (t, a, l) = (rng.range(0.15, 0.9), rng.range(0.1, 2.9), rng.range(0.3, 1.1));
            if lod == 2 || (lod == 1 && i > 1) {
                continue;
            }
            let p = mid(t);
            let d = (Vec3::new(rng.signed() * 0.6, a.sin(), a.cos())).normalize();
            let g = girth(t);
            let path: Vec<Knot> = (0..4)
                .map(|k| Knot { p: p + d * (g * 0.7 + l * k as f32 / 3.0), r: g * mix(0.3, 0.13, k as f32 / 3.0), sway: 0.0 })
                .collect();
            b.tube(&path, 7, layer::BARK, 2.0, rng.f(), |v| v.moss = smooth(-0.1, 0.6, v.n.y));
        }
        if lod < 2 {
            // Shelf fungus, amber like the lanterns.
            for _ in 0..[13, 5][lod] {
                let (t, side) = (rng.range(0.08, 0.92), if rng.chance(0.5) { 1.0 } else { 0.0 });
                let a = side * std::f32::consts::PI + rng.range(-0.2, 0.7) * (1.0 - 2.0 * side);
                shelf(&mut b, skin(t, a), Vec3::new(0.0, a.sin() * 0.3, a.cos()).normalize(), rng.range(0.07, 0.17), &mut rng, lod == 0);
            }
            for _ in 0..[6, 3][lod] {
                let (t, a) = (rng.range(0.05, 0.95), rng.range(0.9, 2.2));
                let p = skin(t, a) - Vec3::Y * 0.03;
                let s = rng.range(0.35, 0.75);
                fern_rosette(&mut b, rng.u32(), p, s, [8, 4][lod], [3, 1][lod]);
            }
        }
        lods.push((b, [14.0, 45.0, 120.0][lod]));
    }
    Built { lods, attach: Vec::new(), lamps: Vec::new() }
}

/// Turns solid triangles so they face the way their normals point.
pub fn orient(b: &mut Builder) {
    for t in b.solid.chunks_mut(3) {
        let [p, q, r] = [t[0], t[1], t[2]].map(|i| b.verts[i as usize].p);
        let n: Vec3 = t.iter().map(|&i| b.verts[i as usize].n).sum();
        if (q - p).cross(r - p).dot(n) < 0.0 {
            t.swap(1, 2);
        }
    }
}

/// Half a disc growing out of wood.
fn shelf(b: &mut Builder, at: Vec3, out: Vec3, r: f32, rng: &mut Rng, fine: bool) {
    let out = out.with_y(0.0).normalize_or(Vec3::Z);
    let side = out.cross(Vec3::Y);
    let n = if fine { 7 } else { 4 };
    let tone = rng.range(0.8, 1.2);
    let start = b.solid.len();
    for (sign, y) in [(1.0, 0.0), (-1.0, -0.22)] {
        let hub = b.push(V {
            p: at - out * r * 0.3 + Vec3::Y * r * (0.12 + y),
            n: Vec3::Y * sign,
            layer: layer::WOOD,
            tint: Vec3::new(1.6, 1.0, 0.5) * tone,
            ao: 0.6,
            ..V::default()
        });
        for i in 0..=n {
            let a = (i as f32 / n as f32 - 0.5) * 3.3;
            let d = out * a.cos() + side * a.sin();
            b.push(V {
                p: at + d * r + Vec3::Y * r * 0.05,
                n: (Vec3::Y * sign + d * 0.5).normalize(),
                uv: glam::Vec2::new(i as f32 / n as f32, 0.3),
                layer: layer::WOOD,
                tint: Vec3::new(2.0, 1.75, 1.2) * tone,
                ao: if sign > 0.0 { 1.0 } else { 0.4 },
                ..V::default()
            });
            if i > 0 {
                b.solid.extend_from_slice(&[hub, hub + i, hub + i + 1]);
            }
        }
    }
    let mut part = Builder { verts: std::mem::take(&mut b.verts), solid: b.solid.split_off(start), cutout: Vec::new() };
    orient(&mut part);
    b.verts = part.verts;
    b.solid.extend(part.solid);
}

/// A ball of `n` x `n` squares for each side of a cube, pushed into shape: `shape` says where each direction ends up.
pub fn lump(b: &mut Builder, n: u32, shape: impl Fn(Vec3) -> Vec3) {
    for face in 0..6 {
        let (u, v) = (perp([Vec3::X, Vec3::Y, Vec3::Z][face / 2]), face % 2);
        let axis = [Vec3::X, Vec3::Y, Vec3::Z][face / 2] * (1.0 - 2.0 * v as f32);
        let w = axis.cross(u);
        let at = |i: u32, j: u32| {
            let f = |k: u32| ((k as f32 / n as f32 * 2.0 - 1.0) * 0.785).tan();
            shape((axis + u * f(i) + w * f(j)).normalize())
        };
        for i in 0..n {
            for j in 0..n {
                let q = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
                for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                    let g = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or(Vec3::Y).abs();
                    for p in t {
                        let uv = if g.y > g.x && g.y > g.z {
                            glam::Vec2::new(p.x, p.z)
                        } else if g.x > g.z {
                            glam::Vec2::new(p.z, p.y)
                        } else {
                            glam::Vec2::new(p.x, p.y)
                        };
                        let k = b.push(V { p, uv: uv / 2.0, layer: layer::ROCK, ..V::default() });
                        b.solid.push(k);
                    }
                }
            }
        }
    }
}

fn mossy_boulder(seed: u32, _variant: u32) -> Built {
    let mut rng = Rng::new(seed, 1);
    let size = Vec3::new(rng.range(0.8, 1.5), rng.range(0.55, 1.05), rng.range(0.8, 1.4));
    let cuts: Vec<(Vec3, f32)> = (0..11).map(|_| (rng.dir(), rng.range(0.62, 0.9))).collect();
    let shape = |d: Vec3| {
        let mut p = d * (1.0 + 0.22 * fbm3(d * 1.6, 3, seed));
        for &(n, k) in &cuts {
            p -= n * (p.dot(n) - k).max(0.0) * 0.9;
        }
        // Ledges and pits.
        let ledge = (p.y * 5.0 + fbm3(p * 2.0, 2, seed + 3) * 2.0).sin() * 0.022;
        p *= 1.0 + ledge + 0.055 * fbm3(p * 5.0, 4, seed + 2);
        p * size + Vec3::Y * size.y * 0.42
    };
    let lods = [13u32, 6, 3]
        .into_iter()
        .enumerate()
        .map(|(lod, n)| {
            let mut b = Builder::default();
            lump(&mut b, n, shape);
            b.smooth_solid();
            orient(&mut b);
            for v in &mut b.verts {
                let wet = fbm3(v.p * 1.1, 4, seed + 6);
                v.moss = smooth(0.15, 0.75, v.n.y + 0.75 * wet + 0.15).min(1.0);
                v.ao = mix(0.35, 1.0, smooth(-0.1, 0.55, v.p.y)) * mix(0.55, 1.0, smooth(-0.8, 0.3, v.n.y));
                v.tint = Vec3::splat(0.95);
            }
            let mut rng = Rng::new(seed, 4);
            if lod < 2 {
                for _ in 0..[5, 2][lod] {
                    let d = (rng.dir() + Vec3::Y * 0.8).normalize();
                    fern_rosette(&mut b, rng.u32(), shape(d) - Vec3::Y * 0.03, rng.range(0.3, 0.6), [7, 4][lod], [3, 1][lod]);
                }
            }
            (b, [16.0, 50.0, 140.0][lod])
        })
        .collect();
    Built { lods, attach: Vec::new(), lamps: Vec::new() }
}

/// A crimson rosette with a crook that carries amber lanterns.
fn ember_crown(seed: u32, _variant: u32) -> Built {
    let mut rng = Rng::new(seed, 1);
    let size = rng.range(0.7, 1.15);
    let mut lamps = Vec::new();
    let crooks: Vec<_> = (0..1 + rng.below(3)).map(|i| (rng.angle() + i as f32 * 2.1, rng.range(1.3, 2.3) * size)).collect();
    let lods = (0..3usize)
        .map(|lod| {
            let mut b = Builder::default();
            ember_rosette(&mut b, seed, Vec3::ZERO, size, [18, 13, 9][lod], [4, 2, 1][lod]);
            let mut rng = Rng::new(seed, 5);
            for &(a, h) in &crooks {
                // Straight at first, then curling in on itself like a young fern.
                let side = around(a + std::f32::consts::FRAC_PI_2);
                let mut line = vec![around(a) * 0.05 * h];
                let mut d = (Vec3::Y + around(a) * 0.10).normalize();
                for i in 0..32 {
                    let t = (i as f32 + 0.5) / 32.0;
                    d = turn(d, side, 0.008 + 0.34 * smooth(0.36, 1.0, t).powf(1.3));
                    line.push(line[i] + d * h * 1.25 / 32.0);
                }
                let at = |t: f32| {
                    let x = (t * 32.0).min(31.99);
                    line[x as usize].lerp(line[x as usize + 1], x.fract())
                };
                let rows = [20, 8, 4][lod];
                let path: Vec<Knot> = (0..=rows)
                    .map(|i| {
                        let t = i as f32 / rows as f32;
                        Knot { p: at(t), r: h * mix(0.0125, 0.004, t), sway: 0.6 * t * t }
                    })
                    .collect();
                b.tube(&path, [6, 4, 3][lod], layer::BARK_SMOOTH, 0.5, 0.2, |v| v.tint = Vec3::new(0.40, 0.13, 0.09));
                for i in 0..4 {
                    let t = [0.90, 0.78, 0.69, 0.61][i];
                    let r = h.min(1.7) * rng.range(0.028, 0.044) * (1.0 - 0.09 * i as f32);
                    let drop = h * rng.range(0.05, 0.10);
                    let phase = rng.f();
                    if lod == 2 && i % 2 == 1 {
                        continue;
                    }
                    let top = at(t) - Vec3::Y * drop;
                    if lod < 2 {
                        let k = |p, r| Knot { p, r, sway: 0.6 * t * t };
                        b.tube(&[k(at(t), r * 0.09), k(top, r * 0.09)], 3, layer::BARK_SMOOTH, 0.5, phase, |v| {
                            v.tint = Vec3::new(0.40, 0.13, 0.09);
                        });
                    }
                    if lod == 0 && i == 1 {
                        lamps.push((top - Vec3::Y * r * 1.5).extend(2.2 * size));
                    }
                    lantern(&mut b, top, r, [10, 6, 4][lod], [7, 4, 2][lod], 0.6 * t * t, phase);
                }
            }
            for v in &mut b.verts {
                if v.p.y < 0.35 * size && v.layer == layer::ACCENT {
                    v.ao *= mix(0.35, 1.0, smooth(0.0, 0.35 * size, v.p.y + 0.3 * v.p.with_y(0.0).length()));
                }
            }
            (b, [9.0, 28.0, 90.0][lod])
        })
        .collect();
    Built { lods, attach: Vec::new(), lamps }
}

/// Pale trumpets in a huddle, tallest in the middle.
pub fn trumpets(b: &mut Builder, seed: u32, base: Vec3, tall: f32, count: usize, lod: usize) {
    let mut rng = Rng::new(seed, 1);
    let (cols, rows) = [(12u32, 8u32), (7, 4), (4, 2)][lod];
    for i in 0..count {
        let q = ((i as f32 + 0.3) / count as f32).sqrt();
        let a = i as f32 * 2.3999 + rng.signed() * 0.5;
        let h = tall * mix(1.1, 0.35, q) * rng.range(0.75, 1.2);
        let at = around(a) * q * tall * 0.9;
        let up = (around(a) * q * 0.75 + Vec3::Y).normalize();
        let phase = rng.f();
        if lod == 2 && i % 2 == 1 {
            continue;
        }
        let first = b.verts.len() as u32;
        let side = perp(up);
        let other = up.cross(side);
        for r in 0..=rows {
            let t = r as f32 / rows as f32;
            // Thin stem, then a flare that rolls over at the rim.
            let flare = smooth(0.45, 1.0, t);
            let rad = h * (0.05 + 0.05 * (1.0 - t).powi(4) + 0.36 * flare.powf(1.6));
            let y = h * (t - 0.12 * smooth(0.86, 1.0, t)) - 0.02;
            for c in 0..=cols {
                let a = c as f32 / cols as f32 * std::f32::consts::TAU;
                let d = side * a.cos() + other * a.sin();
                let frill = 1.0 + 0.10 * flare * (a * 5.0 + phase * 20.0).sin();
                let lean = at.normalize_or_zero() * h * 0.18 * t * t;
                b.push(V {
                    p: base + at + up * y + d * rad * frill + lean,
                    n: (d * (1.0 - 0.6 * flare) - up * flare).normalize(),
                    uv: glam::Vec2::new(c as f32 / cols as f32, t * 0.98 + 0.01),
                    glow: 0.03 + 0.80 * smooth(0.35, 0.95, t),
                    flutter: 0.05 * t,
                    phase,
                    layer: layer::FUNGUS,
                    ..V::default()
                });
            }
        }
        b.grid(first, cols, rows, true);
    }
}

fn ghost_trumpet(seed: u32, variant: u32) -> Built {
    let tall = [0.22, 0.34, 0.14, 0.50][variant as usize % 4];
    let count = [11, 8, 17, 5][variant as usize % 4];
    let lods = (0..3usize)
        .map(|lod| {
            let mut b = Builder::default();
            trumpets(&mut b, seed, Vec3::ZERO, tall, count, lod);
            (b, [5.0, 16.0, 50.0][lod])
        })
        .collect();
    let lamps = vec![Vec3::new(0.0, tall * 0.8, 0.0).extend(1.2 + 2.0 * tall)];
    Built { lods, attach: Vec::new(), lamps }
}

/// Ribbed paper bell, open at the bottom.
pub fn lantern(b: &mut Builder, top: Vec3, r: f32, cols: u32, rows: u32, sway: f32, phase: f32) {
    let first = b.verts.len() as u32;
    for i in 0..=rows {
        let t = i as f32 / rows as f32;
        let w = r * ((t * 0.90 + 0.02) * std::f32::consts::PI).sin().max(0.02).powf(0.7) * mix(0.85, 1.12, t);
        for c in 0..=cols {
            let a = c as f32 / cols as f32 * std::f32::consts::TAU;
            let d = around(a);
            b.push(V {
                p: top + d * w - Vec3::Y * t * r * 2.9,
                n: (d + Vec3::Y * (0.8 - 1.7 * t)).normalize(),
                uv: Rect(0.52, 0.02, 0.46, 0.96).at(c as f32 / cols as f32, t),
                tint: Vec3::splat(mix(0.85, 1.25, t)),
                glow: mix(0.55, 1.0, t),
                sway,
                flutter: 0.5 * t,
                phase,
                layer: layer::ACCENT,
                ..V::default()
            });
        }
    }
    b.grid(first, cols, rows, true);
}
