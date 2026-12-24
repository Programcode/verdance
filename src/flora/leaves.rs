//! Pictures of leaves and sprays. v = 0 is where the plant holds them.

use super::paint::*;
use super::util::*;
use glam::{Vec2, Vec3};

const TWIG: Vec3 = Vec3::new(0.075, 0.055, 0.03);
const STEM: Vec3 = Vec3::new(0.07, 0.085, 0.025);

/// A little hue and brightness variety between leaves.
fn vary(c: Vec3, rng: &mut Rng, amount: f32) -> Vec3 {
    let warm = rng.signed() * amount;
    let bright = 1.0 + rng.signed() * amount;
    c * bright * Vec3::new(1.0 + warm * 0.8, 1.0, 1.0 - warm * 0.5)
}

fn up(angle: f32) -> Vec2 {
    Vec2::new(angle.sin(), angle.cos())
}

/// Leaves both sides of a twig and one at its end.
#[allow(clippy::too_many_arguments)]
fn sprig(
    c: &mut Canvas,
    p: Paper,
    rng: &mut Rng,
    base: Vec2,
    angle: f32,
    len: f32,
    pairs: usize,
    leaf: Leaf,
) {
    let bend = rng.signed() * 0.25;
    let at = |t: f32| base + up(angle + bend * t) * len * t;
    c.twig(p, at(0.0), at(0.5), 0.0045, 0.003, TWIG);
    c.twig(p, at(0.5), at(1.0), 0.003, 0.002, STEM);
    for i in 0..pairs {
        for side in [-1.0, 1.0] {
            let t = (i as f32 + 0.6 + 0.35 * rng.f() + 0.2 * side) / (pairs as f32 + 0.6);
            let k = rng.range(0.78, 1.12) * mix(0.85, 1.05, (t * 3.1).sin());
            let mut l = leaf;
            l.base = at(t.min(1.0));
            l.angle = angle + bend * t + side * rng.range(0.75, 1.15) * mix(1.15, 0.7, t);
            l.len *= k;
            l.half *= k * rng.range(0.75, 1.05);
            l.curve = -side * rng.range(0.02, 0.16);
            l.color = vary(leaf.color, rng, 0.22);
            l.tilt = Vec2::new(rng.signed(), rng.signed()) * 0.62;
            l.fold = rng.range(0.1, 0.45);
            l.age = (rng.f() * 1.5 - 0.75).max(0.0);
            l.seed = rng.u32() >> 8;
            c.leaf(p, &l);
        }
    }
    let mut l = leaf;
    l.base = at(0.97);
    l.angle = angle + bend;
    l.color = vary(leaf.color * Vec3::new(1.5, 1.35, 1.1), rng, 0.1);
    l.seed = rng.u32() >> 8;
    c.leaf(p, &l);
}

/// Finroot: a branch end with glossy drip-tip leaves.
pub fn spray(seed: u32) -> Canvas {
    let mut c = Canvas::new();
    let mut rng = Rng::new(seed, 0);
    let p = Paper::full(1.0);
    let leaf = Leaf {
        len: 0.165,
        half: 0.034,
        veins: 9.0,
        gloss: 0.27,
        ..Leaf::default()
    };
    let stem = |t: f32| Vec2::new(0.5 + 0.035 * (t * 5.0).sin(), 0.01 + t * 0.62);
    for i in 0..12 {
        let t = i as f32 / 12.0;
        c.twig(p, stem(t), stem(t + 1.0 / 12.0), 0.009 * (1.1 - t), 0.009 * (1.0 - t), TWIG);
    }
    // Lower twigs first, so the tip lies on top.
    for i in 0..9 {
        let t = 0.05 + 0.89 * i as f32 / 8.0;
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let len = mix(0.42, 0.24, t) * rng.range(0.85, 1.1);
        let a = side * mix(1.25, 0.6, t) + rng.signed() * 0.12;
        sprig(&mut c, p, &mut rng, stem(t), a, len, if t < 0.6 { 5 } else { 4 }, leaf);
    }
    sprig(&mut c, p, &mut rng, stem(1.0), 0.05, 0.20, 3, leaf);
    c
}

/// Whole boughs at once, for the middle distance.
pub fn clump(seed: u32) -> Canvas {
    let mut c = Canvas::new();
    let mut rng = Rng::new(seed, 0);
    let p = Paper::full(1.0);
    let leaf = Leaf {
        len: 0.074,
        half: 0.0155,
        veins: 0.0,
        gloss: 0.32,
        ..Leaf::default()
    };
    boughs(&mut c, p, &mut rng, 64, |c, p, rng, at, a, depth| {
        let mut l = leaf;
        l.color *= mix(0.55, 1.25, depth);
        let len = rng.range(0.12, 0.20);
        sprig(c, p, rng, at, a, len, 4, l);
    });
    c
}

/// Scatters sprigs over a rounded, uneven outline, the back ones first and darker.
fn boughs(
    c: &mut Canvas,
    p: Paper,
    rng: &mut Rng,
    count: usize,
    draw: impl Fn(&mut Canvas, Paper, &mut Rng, Vec2, f32, f32),
) {
    let root = Vec2::new(0.5, 0.04);
    let mut spots: Vec<Vec2> = Vec::new();
    let mut tries = 0;
    while spots.len() < count && tries < 4000 {
        tries += 1;
        let q = Vec2::new(rng.range(0.08, 0.92), rng.range(0.08, 0.90));
        let e = (q - Vec2::new(0.5, 0.48)) / Vec2::new(0.42, 0.42);
        // Deep bays between a few long arms, so a card never reads as one big round leaf.
        let way = e.normalize_or_zero();
        let edge = 0.86 + 0.75 * noise3(Vec3::new(way.x * 2.6, way.y * 2.6, 3.0), 5);
        let hole = noise3(q.extend(1.0) * 5.5, 8) > 0.34;
        if e.length() < edge && !hole && spots.iter().all(|s| s.distance(q) > 0.066) {
            spots.push(q);
        }
    }
    for (i, s) in spots.iter().enumerate() {
        if i % 6 == 0 {
            c.twig(p, root, *s, 0.008, 0.002, TWIG * 0.7);
        }
    }
    let n = spots.len();
    for (i, s) in spots.into_iter().enumerate() {
        let d = s - root;
        let a = d.x.atan2(d.y) * 1.25 + rng.signed() * 0.6;
        draw(c, p, rng, s - up(a) * 0.06, a, i as f32 / n as f32);
    }
}

/// A feather of small leaflets.
#[allow(clippy::too_many_arguments)]
fn feather(
    c: &mut Canvas,
    p: Paper,
    rng: &mut Rng,
    base: Vec2,
    angle: f32,
    len: f32,
    pairs: usize,
    leaf: Leaf,
) {
    let bend = rng.signed() * 0.5;
    let at = |t: f32| base + up(angle + bend * t * 0.5) * len * t;
    c.twig(p, at(0.0), at(0.5), 0.003, 0.0022, STEM);
    c.twig(p, at(0.5), at(1.0), 0.0022, 0.001, STEM);
    let tone = vary(leaf.color, rng, 0.2);
    let tilt = Vec2::new(rng.signed(), rng.signed()) * 0.4;
    for i in 0..pairs {
        let t = (i as f32 + 1.0) / (pairs as f32 + 0.5);
        let k = (std::f32::consts::PI * mix(0.18, 0.93, t)).sin().powf(0.6);
        for side in [-1.0, 1.0] {
            let mut l = leaf;
            l.base = at(t);
            l.angle = angle + bend * t + side * mix(1.35, 0.85, t) + rng.signed() * 0.1;
            l.len *= k * rng.range(0.9, 1.1);
            l.half *= k;
            l.color = vary(tone, rng, 0.1);
            l.tilt = tilt + Vec2::new(side * 0.25, rng.signed() * 0.2);
            l.seed = rng.u32() >> 8;
            c.leaf(p, &l);
        }
    }
}

/// Thicket: long narrow leaves along whippy twigs.
pub fn spray_narrow(seed: u32) -> Canvas {
    narrow(seed, Vec3::new(0.080, 0.130, 0.026), Vec3::new(0.13, 0.19, 0.055))
}

/// Beacon tree: the same habit in crimson, with amber ribs.
pub fn spray_ember(seed: u32) -> Canvas {
    narrow(seed, Vec3::new(0.200, 0.014, 0.010), Vec3::new(0.50, 0.13, 0.02))
}

fn narrow(seed: u32, color: Vec3, vein: Vec3) -> Canvas {
    let mut c = Canvas::new();
    let mut rng = Rng::new(seed, 0);
    let p = Paper::full(1.0);
    let stem = |t: f32| Vec2::new(0.5 + 0.06 * (t * 3.6).sin(), 0.01 + t * 0.74);
    for i in 0..12 {
        let t = i as f32 / 12.0;
        c.twig(p, stem(t), stem(t + 1.0 / 12.0), 0.007 * (1.1 - t), 0.007 * (1.0 - t), TWIG);
    }
    for i in 0..34 {
        let t = 0.05 + 0.95 * (i as f32 + rng.f() * 0.6) / 34.0;
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        c.leaf(p, &Leaf {
            base: stem(t),
            angle: side * mix(1.25, 0.35, t) + rng.signed() * 0.3,
            len: mix(0.36, 0.22, t) * rng.range(0.75, 1.1),
            half: 0.0155 * rng.range(0.85, 1.15),
            curve: side * rng.range(0.02, 0.24),
            shape: Shape::Lance,
            color: vary(color, &mut rng, 0.24) * mix(0.8, 1.2, t),
            vein,
            veins: 0.0,
            tilt: Vec2::new(rng.signed(), rng.signed()) * 0.45,
            fold: 0.35,
            gloss: 0.30,
            thick: 0.32,
            age: (rng.f() * 1.5 - 0.9).max(0.0),
            seed: rng.u32() >> 8,
            ..Leaf::default()
        });
    }
    c
}

const LACE: Vec3 = Vec3::new(0.085, 0.145, 0.026);

/// Lacewood: feathery compound leaves.
pub fn spray_fine(seed: u32) -> Canvas {
    let mut c = Canvas::new();
    let mut rng = Rng::new(seed, 0);
    let p = Paper::full(1.0);
    let leaf = Leaf {
        len: 0.062,
        half: 0.0135,
        shape: Shape::Oval,
        color: LACE,
        veins: 0.0,
        gloss: 0.6,
        thick: 0.3,
        ..Leaf::default()
    };
    let stem = |t: f32| Vec2::new(0.5 - 0.05 * (t * 4.0).sin(), 0.01 + t * 0.6);
    for i in 0..10 {
        let t = i as f32 / 10.0;
        c.twig(p, stem(t), stem(t + 0.1), 0.007 * (1.1 - t), 0.007 * (1.0 - t), TWIG);
    }
    for i in 0..13 {
        let t = 0.06 + 0.92 * i as f32 / 12.0;
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let a = side * mix(1.25, 0.45, t) + rng.signed() * 0.15;
        let len = mix(0.42, 0.32, t) * rng.range(0.85, 1.08);
        feather(&mut c, p, &mut rng, stem(t), a, len, 11, leaf);
    }
    c
}

pub fn clump_fine(seed: u32) -> Canvas {
    let mut c = Canvas::new();
    let mut rng = Rng::new(seed, 0);
    let p = Paper::full(1.0);
    let leaf = Leaf {
        len: 0.034,
        half: 0.0085,
        shape: Shape::Oval,
        color: LACE,
        veins: 0.0,
        thick: 0.3,
        ..Leaf::default()
    };
    boughs(&mut c, p, &mut rng, 80, |c, p, rng, at, a, depth| {
        let mut l = leaf;
        l.color *= mix(0.55, 1.2, depth);
        feather(c, p, rng, at, a, 0.2, 9, l);
    });
    c
}

/// Whole fronds, each 0.36 wide for 1 long. Left: tree fern, twice divided. Right: sword fern.
pub fn frond(seed: u32) -> Canvas {
    let mut c = Canvas::new();
    let mut rng = Rng::new(seed, 0);
    let half = |x| Paper {
        at: Vec2::new(x, 0.0),
        size: Vec2::new(0.5, 1.0),
        aspect: 0.36,
    };
    let mid = 0.18;
    let p = half(0.0);
    let pairs = 25;
    for i in 0..pairs {
        let t = 0.07 + 0.92 * (i as f32 / pairs as f32).powf(0.94);
        let reach =
            0.174 * smooth(-0.12, 0.30, t) * (1.0 - t).max(0.0).powf(0.62) * 1.22 + 0.004;
        for side in [-1.0f32, 1.0] {
            let a = side * mix(1.35, 0.7, t * t) + rng.signed() * 0.05;
            let base = Vec2::new(mid, t + 0.006 * side);
            let n = 12;
            let tone = vary(FERN, &mut rng, 0.14);
            let tilt = Vec2::new(side * rng.range(0.1, 0.45), rng.signed() * 0.35);
            for k in 0..n {
                let s = (k as f32 + 0.6) / n as f32;
                let size = reach.min(0.12) * 0.19 * (1.05 - s).powf(0.6) + 0.002;
                for flip in [-1.0, 1.0] {
                    c.leaf(p, &Leaf {
                        base: base + up(a) * reach * s,
                        angle: a + flip * 1.05,
                        len: size,
                        half: size * 0.30,
                        shape: Shape::Oval,
                        color: vary(tone, &mut rng, 0.08) * mix(0.8, 1.2, s),
                        veins: 0.0,
                        fold: 0.2,
                        tilt,
                        gloss: 0.6,
                        thick: 0.34,
                        seed: rng.u32() >> 8,
                        ..Leaf::default()
                    });
                }
            }
            c.twig(p, base, base + up(a) * reach, 0.0012, 0.0005, STEM);
        }
    }
    let p2 = half(0.5);
    for i in 0..30 {
        let t = 0.05 + 0.93 * i as f32 / 30.0;
        let reach = sword_reach(t) * 0.17;
        for side in [-1.0f32, 1.0] {
            c.leaf(p2, &Leaf {
                base: Vec2::new(mid, t + 0.008 * side),
                angle: side * mix(1.45, 0.8, t * t) + rng.signed() * 0.06,
                len: reach,
                half: 0.0125 * mix(1.0, 0.6, t),
                curve: -side * 0.08,
                shape: Shape::Lance,
                color: vary(FERN * 0.93, &mut rng, 0.14),
                veins: 0.0,
                fold: 0.3,
                tilt: Vec2::new(side * 0.25, rng.signed() * 0.35),
                gloss: 0.5,
                thick: 0.4,
                seed: rng.u32() >> 8,
                ..Leaf::default()
            });
        }
    }
    for p in [p, p2] {
        let brown = Vec3::new(0.06, 0.05, 0.02);
        c.twig(p, Vec2::new(mid, 0.0), Vec2::new(mid, 0.5), 0.0055, 0.0035, brown);
        c.twig(p, Vec2::new(mid, 0.5), Vec2::new(mid, 0.99), 0.0035, 0.001, STEM);
    }
    c
}

const FERN: Vec3 = Vec3::new(0.070, 0.135, 0.020);

/// Length of a sword fern blade along the frond, 0..1.
pub fn sword_reach(t: f32) -> f32 {
    smooth(-0.15, 0.25, t) * (1.0 - t).max(0.0).powf(0.55) * 1.12 + 0.03
}

/// Four single pinnae side by side, each 0.25 of the width and 0.2 wide for 1 long.
/// The last two are the simple blades of the sword fern.
pub fn pinna(seed: u32) -> Canvas {
    let mut c = Canvas::new();
    let mut rng = Rng::new(seed, 0);
    for col in 0..4 {
        let p = Paper {
            at: Vec2::new(col as f32 * 0.25, 0.0),
            size: Vec2::new(0.25, 1.0),
            aspect: 0.2,
        };
        if col >= 2 {
            c.leaf(p, &Leaf {
                base: Vec2::new(0.1, 0.0),
                len: 0.99,
                half: 0.088,
                shape: Shape::Lance,
                color: Vec3::new(0.060, 0.130, 0.020),
                veins: 34.0,
                lean: 1.4,
                ragged: 0.30,
                fold: 0.3,
                gloss: 0.5,
                thick: 0.4,
                curve: if col == 2 { 0.02 } else { -0.03 },
                age: 0.2,
                seed: seed + col,
                ..Leaf::default()
            });
            continue;
        }
        let n = 26;
        for k in 0..n {
            let t = 0.03 + 0.95 * k as f32 / n as f32;
            let size = 0.112 * (1.02 - t).powf(0.42) * smooth(-0.25, 0.12, t);
            for flip in [-1.0f32, 1.0] {
                c.leaf(p, &Leaf {
                    base: Vec2::new(0.1, t + 0.008 * flip),
                    angle: flip * mix(1.35, 0.8, t),
                    len: size,
                    half: size.max(0.02) * 0.23,
                    curve: -flip * 0.12,
                    shape: Shape::Oval,
                    color: vary(Vec3::new(0.070, 0.135, 0.020), &mut rng, 0.12) * mix(0.85, 1.2, t),
                    veins: 7.0,
                    lean: 0.8,
                    ragged: 0.6,
                    fold: 0.3,
                    tilt: Vec2::new(flip * 0.25, rng.signed() * 0.2),
                    gloss: 0.58,
                    thick: 0.34,
                    age: if rng.chance(0.1) { 0.7 } else { 0.0 },
                    seed: rng.u32() >> 8,
                    ..Leaf::default()
                });
            }
        }
        c.twig(p, Vec2::new(0.1, 0.0), Vec2::new(0.1, 0.98), 0.0055, 0.0012, STEM);
    }
    c
}

/// Left: elephant leaf, 0.8 wide for 1 long. Right: long paddle leaf, 0.3 wide for 1 long.
pub fn broad(seed: u32) -> Canvas {
    let mut c = Canvas::new();
    let heart = Paper {
        at: Vec2::ZERO,
        size: Vec2::new(0.62, 1.0),
        aspect: 0.8,
    };
    c.leaf(heart, &Leaf {
        base: Vec2::new(0.4, 0.004),
        len: 0.99,
        half: 0.390,
        shape: Shape::Heart,
        color: Vec3::new(0.040, 0.105, 0.022),
        vein: Vec3::new(0.17, 0.24, 0.085),
        veins: 8.0,
        lean: 0.55,
        fold: 0.22,
        gloss: 0.24,
        thick: 0.38,
        ragged: 0.10,
        age: 0.25,
        seed,
        ..Leaf::default()
    });
    let paddle = Paper {
        at: Vec2::new(0.64, 0.0),
        size: Vec2::new(0.36, 1.0),
        aspect: 0.3,
    };
    c.leaf(paddle, &Leaf {
        base: Vec2::new(0.15, 0.004),
        len: 0.99,
        half: 0.142,
        shape: Shape::Lance,
        color: Vec3::new(0.060, 0.135, 0.024),
        vein: Vec3::new(0.16, 0.23, 0.07),
        veins: 26.0,
        lean: 0.75,
        fold: 0.28,
        gloss: 0.26,
        thick: 0.36,
        ragged: 0.12,
        age: 0.3,
        seed: seed + 9,
        ..Leaf::default()
    });
    c
}

/// Left half: four single blades. Right half: a whole tuft for further away.
pub fn grass(seed: u32) -> Canvas {
    let mut c = Canvas::new();
    let mut rng = Rng::new(seed, 0);
    let blade = Leaf {
        shape: Shape::Lance,
        color: Vec3::new(0.075, 0.135, 0.026),
        vein: Vec3::new(0.13, 0.19, 0.06),
        veins: 0.0,
        thick: 0.35,
        gloss: 0.55,
        ..Leaf::default()
    };
    for i in 0..4 {
        let p = Paper {
            at: Vec2::new(i as f32 * 0.125, 0.0),
            size: Vec2::new(0.125, 1.0),
            aspect: 0.05,
        };
        c.leaf(p, &Leaf {
            base: Vec2::new(0.025, -0.02),
            len: 1.01,
            half: 0.022,
            color: vary(blade.color, &mut rng, 0.2),
            age: i as f32 * 0.25,
            seed: seed + i,
            ..blade
        });
    }
    let p = Paper {
        at: Vec2::new(0.5, 0.0),
        size: Vec2::new(0.5, 1.0),
        aspect: 1.0,
    };
    // Few long blades and many short ones, some dead, so a card has a ragged top.
    for i in 0..60 {
        let x = rng.signed();
        let dead = rng.chance(0.14);
        let color = if dead { Vec3::new(0.150, 0.140, 0.070) } else { blade.color };
        c.leaf(p, &Leaf {
            base: Vec2::new(0.5 + x * 0.24, -0.01),
            angle: x * 0.32 + rng.signed() * 0.24,
            len: mix(0.28, 0.98, rng.f().powf(1.5)),
            half: rng.range(0.007, 0.013),
            curve: x * 0.18 + rng.signed() * 0.22,
            color: vary(color, &mut rng, 0.25) * mix(0.55, 1.15, i as f32 / 60.0),
            tilt: Vec2::new(rng.signed(), rng.signed()) * 0.4,
            age: (rng.f() * 1.6 - 0.8).max(0.0),
            seed: rng.u32() >> 8,
            ..blade
        });
    }
    c
}

/// Left half: a leafy strand hanging along v, 0.25 wide for 1 long. Right half: root and moss hair.
pub fn vine(seed: u32) -> Canvas {
    let mut c = Canvas::new();
    let mut rng = Rng::new(seed, 0);
    let p = Paper {
        at: Vec2::ZERO,
        size: Vec2::new(0.5, 1.0),
        aspect: 0.4,
    };
    let stem = |t: f32| Vec2::new(0.2 + 0.03 * (t * std::f32::consts::TAU * 2.0).sin(), t);
    for i in 0..24 {
        c.twig(p, stem(i as f32 / 24.0), stem((i + 1) as f32 / 24.0), 0.005, 0.005, TWIG);
    }
    for i in 0..26 {
        let t = (i as f32 + 0.3) / 26.5;
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let k = rng.range(0.6, 1.1);
        let end = stem(t) + Vec2::new(side * 0.03, 0.012);
        c.twig(p, stem(t), end, 0.002, 0.0015, STEM);
        c.leaf(p, &Leaf {
            base: end,
            angle: side * rng.range(0.5, 1.6),
            len: (0.125 * k).min(0.985 - end.y).max(0.02),
            half: 0.043 * k,
            shape: Shape::Heart,
            color: vary(Vec3::new(0.060, 0.125, 0.022), &mut rng, 0.25),
            veins: 5.0,
            tilt: Vec2::new(rng.signed(), rng.signed()) * 0.5,
            gloss: 0.27,
            age: (rng.f() * 1.4 - 0.8).max(0.0),
            seed: rng.u32() >> 8,
            ..Leaf::default()
        });
    }
    let p = Paper {
        at: Vec2::new(0.5, 0.0),
        size: Vec2::new(0.5, 1.0),
        aspect: 0.5,
    };
    for i in 0..70 {
        let x = rng.range(0.04, 0.46);
        let len = rng.range(0.35, 0.97) * (1.0 - ((x - 0.25) * 3.2).powi(2)).max(0.3);
        let moss = rng.chance(0.65);
        let color = if moss {
            vary(Vec3::new(0.075, 0.10, 0.028), &mut rng, 0.3)
        } else {
            vary(Vec3::new(0.09, 0.065, 0.035), &mut rng, 0.3)
        } * mix(0.55, 1.2, i as f32 / 70.0);
        let (mut a, steps) = (Vec2::new(mix(0.25, x, 0.38), 0.0), 14);
        let drift = rng.signed() * 0.05;
        for s in 0..steps {
            let t = (s + 1) as f32 / steps as f32;
            // Strands leave one knot and spread out as they fall.
            let spread = mix(0.25, x, smooth(-0.35, 0.5, t));
            let b = Vec2::new(spread + drift * t + 0.008 * (t * 9.0 + x * 40.0).sin(), len * t);
            let r = mix(0.0042, 0.0014, t);
            c.twig(p, a, b, r, r * 0.9, color);
            if moss {
                for side in [-1.0, 1.0] {
                    let tip = a + Vec2::new(side * rng.range(0.006, 0.016), rng.range(0.01, 0.03));
                    c.twig(p, a, tip.min(Vec2::new(0.49, 0.99)), r * 0.7, r * 0.4, color * 1.15);
                }
            }
            a = b;
        }
    }
    c
}

/// Skin of a trumpet fungus. u runs around it, v from the foot of the stem to the rim.
pub fn fungus(seed: u32) -> Canvas {
    let mut c = Canvas::new();
    let n = super::textures::SIZE;
    let mut walk = Walk::new();
    for i in 0..n * n {
        walk.step();
        let uv = Vec2::new((i % n) as f32 + 0.5, (i / n) as f32 + 0.5) / n as f32;
        let gill = walk.tile(Vec2::new(uv.x * 46.0, uv.y * 3.0), (46, 3), seed) * 0.5 + 0.5;
        let ridge = smooth(0.35, 0.75, gill) * smooth(0.30, 0.60, uv.y);
        let fleck = walk.fbm(uv, (14, 14), 4, seed + 3);
        let stem = Vec3::new(0.10, 0.12, 0.13) * (1.0 + 0.8 * fleck);
        let cap = Vec3::new(0.035, 0.26, 0.30).lerp(Vec3::new(0.16, 0.62, 0.52), smooth(0.70, 1.0, uv.y));
        let mut rgb = stem.lerp(cap, smooth(0.25, 0.62, uv.y));
        rgb *= mix(0.55, 1.15, ridge) * (1.0 + 0.5 * fleck);
        c.color[i] = rgb.extend(1.0);
        c.height[i] = 0.006 * ridge + 0.004 * fleck;
        c.rough[i] = 0.32 + 0.2 * fleck.abs();
        c.thick[i] = mix(0.8, 0.22, smooth(0.3, 0.8, uv.y));
    }
    c
}

/// Round floating leaf seen from above, with a cut to its stalk in the middle.
pub fn pad(seed: u32) -> Canvas {
    let mut c = Canvas::new();
    let n = super::textures::SIZE;
    let mut walk = Walk::new();
    for i in 0..n * n {
        walk.step();
        let uv = Vec2::new((i % n) as f32 + 0.5, (i / n) as f32 + 0.5) / n as f32;
        let q = (uv - 0.5) * 2.0;
        let (r, a) = (q.length(), q.y.atan2(q.x));
        let wave = walk.noise3(Vec3::new(a.cos() * 3.0, a.sin() * 3.0, 0.0), seed);
        let rim = 0.955 + 0.035 * wave;
        let notch = (a.abs() - 0.10 - 0.05 * wave) * r;
        let gap = (rim - r).min(notch);
        let alpha = (gap * n as f32 * 0.5 + 0.5).clamp(0.0, 1.0);
        // Ribs fork twice on the way out.
        let bent = 0.02 * walk.noise3(q.extend(0.0) * 6.0, seed + 2);
        let rib = |k: f32, from: f32| {
            let d = ((a * k / std::f32::consts::TAU + bent).fract() - 0.5).abs();
            let w = 0.010 * (1.25 - r) / r.max(0.05) * k / std::f32::consts::TAU + 0.02;
            smooth(w * 1.8, w * 0.4, d) * smooth(from, from + 0.06, r)
        };
        let ribs = rib(9.0, 0.02).max(rib(18.0, 0.34)).max(0.7 * rib(36.0, 0.66));
        let blotch = walk.fbm3(q.extend(0.0) * 3.0, 4, seed + 3);
        let fine = walk.noise3(q.extend(1.0) * 60.0, seed + 4);
        let mut rgb = Vec3::new(0.050, 0.105, 0.022) * (1.0 + 0.9 * blotch + 0.15 * fine);
        rgb = rgb.lerp(Vec3::new(0.30, 0.22, 0.030), smooth(0.05, 0.40, blotch + (r - 0.7) * 0.8) * 0.85);
        rgb = rgb.lerp(Vec3::new(0.30, 0.040, 0.015), smooth(0.10, 0.0, rim - r) * 0.8);
        rgb = rgb.lerp(Vec3::new(0.20, 0.17, 0.05), ribs * 0.55);
        rgb = rgb.lerp(Vec3::new(0.07, 0.035, 0.012), smooth(0.38, 0.50, walk.fbm3(q.extend(5.0) * 7.0, 3, seed + 6)) * 0.8);
        c.color[i] = rgb.extend(alpha);
        c.height[i] = -0.006 * ribs + 0.004 * blotch;
        c.rough[i] = 0.20 + 0.10 * fine.abs() + 0.1 * ribs;
        c.thick[i] = 0.45 + 0.4 * ribs;
    }
    c
}

/// Two low herbs, each 0.5 wide for 1 long. Left: round hearts. Right: creeping feathers.
pub fn carpet(seed: u32) -> Canvas {
    let mut c = Canvas::new();
    let mut rng = Rng::new(seed, 0);
    let half = |x| Paper {
        at: Vec2::new(x, 0.0),
        size: Vec2::new(0.5, 1.0),
        aspect: 0.7,
    };
    let p = half(0.0);
    let root = Vec2::new(0.35, 0.0);
    for i in 0..44 {
        let k = 1.0 - i as f32 / 44.0;
        let a = rng.signed() * 0.75;
        let end = root + up(a) * rng.range(0.55, 1.0) * mix(0.18, 0.80, k);
        let len = rng.range(0.12, 0.19);
        c.twig(p, root + (end - root) * 0.3, end, 0.003, 0.0025, STEM);
        c.leaf(p, &Leaf {
            base: end - up(a) * len * HEART_STALK,
            angle: a + rng.signed() * 0.7,
            len,
            half: len * 0.46,
            shape: Shape::Heart,
            color: vary(Vec3::new(0.055, 0.115, 0.024), &mut rng, 0.28),
            veins: 5.0,
            tilt: Vec2::new(rng.signed(), rng.signed()) * 0.5,
            gloss: 0.32,
            age: (rng.f() * 1.4 - 0.8).max(0.0),
            seed: rng.u32() >> 8,
            ..Leaf::default()
        });
    }
    let p = half(0.5);
    let leaf = Leaf {
        len: 0.070,
        half: 0.017,
        shape: Shape::Oval,
        color: Vec3::new(0.075, 0.125, 0.022),
        veins: 0.0,
        ..Leaf::default()
    };
    for i in 0..15 {
        let a = (i as f32 / 14.0 - 0.5) * 1.3 + rng.signed() * 0.15;
        let at = root + up(a * 0.6) * rng.range(0.0, 0.25);
        let len = rng.range(0.5, 0.75);
        feather(&mut c, p, &mut rng, at, a, len, 13, leaf);
    }
    c
}

/// Left: ember crown leaf, 0.2 wide for 1 long. Right: the papery skin of its lantern.
pub fn accent(seed: u32) -> Canvas {
    let mut c = Canvas::new();
    let p = Paper {
        at: Vec2::ZERO,
        size: Vec2::new(0.5, 1.0),
        aspect: 0.2,
    };
    c.leaf(p, &Leaf {
        base: Vec2::new(0.1, -0.03),
        len: 1.02,
        half: 0.092,
        shape: Shape::Lance,
        color: Vec3::new(0.175, 0.012, 0.010),
        vein: Vec3::new(0.42, 0.095, 0.018),
        veins: 22.0,
        lean: 2.6,
        fold: 0.35,
        gloss: 0.24,
        thick: 0.36,
        ragged: 0.08,
        seed,
        ..Leaf::default()
    });
    // Green and dark towards the heart of the rosette, amber at the tip.
    let n = super::textures::SIZE;
    let mut walk = Walk::new();
    for i in 0..n * n {
        walk.step();
        let uv = Vec2::new((i % n) as f32, (i / n) as f32) / n as f32;
        if uv.x < 0.5 {
            let k = 1.0 - smooth(0.02, 0.42, uv.y + 0.05 * walk.noise3(uv.extend(0.0) * 14.0, seed));
            let q = c.color[i];
            let mut rgb = q.truncate();
            let lum = rgb.dot(Vec3::new(0.5, 0.4, 0.1));
            rgb = rgb.lerp(Vec3::new(0.25, 0.62, 0.12) * lum, k * 0.85);
            rgb = rgb.lerp(rgb * Vec3::new(1.5, 2.6, 0.9), smooth(0.82, 1.0, uv.y));
            c.color[i] = rgb.extend(q.w);
        } else {
            let (u, v) = ((uv.x - 0.5) * 2.0, uv.y);
            let rib = ((u * 8.0).fract() - 0.5).abs() * 2.0;
            let line = smooth(0.80, 0.97, rib);
            let net = walk.noise3(Vec3::new(u * 60.0, v * 26.0, 0.0), seed) * 0.5
                + walk.noise3(Vec3::new(u * 140.0, v * 60.0, 0.0), seed + 1) * 0.5;
            let web = smooth(0.12, 0.0, net.abs());
            let mut rgb = Vec3::new(0.62, 0.20, 0.018).lerp(Vec3::new(0.48, 0.065, 0.012), smooth(0.35, 0.0, v));
            rgb = rgb.lerp(Vec3::new(0.20, 0.028, 0.009), line * 0.85 + web * 0.22);
            c.color[i] = rgb.extend(1.0);
            c.height[i] = (1.0 - rib * rib) * 0.012;
            c.thick[i] = 0.12 + 0.5 * line + 0.15 * web;
            c.rough[i] = 0.5;
        }
    }
    c
}
