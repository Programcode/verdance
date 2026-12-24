//! What the ship looks like: a suspension bridge that ends in space at both sides. Two towers and their cables carry
//! 1.8 km of lattice. Cargo drums hang along it, and in the middle the house where people live, with the open bay.

use std::f32::consts::{PI, TAU};

use glam::{Vec2, Vec3, vec2, vec3};

use super::build::{Beat, Build, Dice, Lamp, Paint, Size, Skin, ring};
use super::hull::{Deck, Solid};
use super::lift;
use super::moving::{self, Mover};

const HULL: Paint = Paint::new([0.125, 0.125, 0.12], 0.55, 0.0, Skin::Plates);
const DARK: Paint = Paint::new([0.042, 0.043, 0.046], 0.6, 0.0, Skin::Plates);
const CREAM: Paint = Paint::new([0.36, 0.33, 0.27], 0.5, 0.0, Skin::Plates);
const RUST: Paint = Paint::new([0.33, 0.075, 0.018], 0.55, 0.0, Skin::Plates);
const CABINS: Paint = Paint::new([0.085, 0.085, 0.085], 0.5, 0.0, Skin::Cabins);
const STEEL: Paint = Paint::new([0.15, 0.145, 0.135], 0.45, 0.4, Skin::Plain);
const CABLE: Paint = Paint::new([0.10, 0.10, 0.10], 0.5, 0.3, Skin::Plain);

const WALL: Paint = Paint::new([0.46, 0.43, 0.365], 0.5, 0.0, Skin::Panels);
const LOWER: Paint = Paint::new([0.105, 0.115, 0.12], 0.45, 0.0, Skin::Panels);
const CEILING: Paint = Paint::new([0.13, 0.13, 0.13], 0.6, 0.0, Skin::Panels);
const FLOOR: Paint = Paint::new([0.085, 0.082, 0.078], 0.30, 0.0, Skin::Tread);
const RIB: Paint = Paint::new([0.075, 0.08, 0.085], 0.42, 0.2, Skin::Plain);
const FRAME: Paint = Paint::new([0.46, 0.13, 0.035], 0.42, 0.0, Skin::Plain);
const PIPE: Paint = Paint::new([0.30, 0.28, 0.24], 0.35, 0.6, Skin::Plain);
const BRASS: Paint = Paint::new([0.62, 0.40, 0.15], 0.28, 0.9, Skin::Plain);
const CLOTH: Paint = Paint::new([0.33, 0.085, 0.03], 0.85, 0.0, Skin::Plain);
const STRIPE: Paint = Paint::new([0.75, 0.42, 0.05], 0.5, 0.0, Skin::Plain);

const WARM: [f32; 3] = [1.0, 0.58, 0.25];
const PALE: [f32; 3] = [1.0, 0.86, 0.66];
const RED: Paint = Paint::lamp([1.0, 0.07, 0.02], 16.0).beating(Beat::Beacon);

/// Dark glass, so that sunlight does not make it look lit when it is not.
const WAVE: Paint = Paint::lamp([0.24, 0.12, 0.045], 31.0).beating(Beat::Wave);

/// Middle of the lattice, half its width and half its height.
const LINE: f32 = 60.0;
const WIDE: f32 = 14.0;
const TALL: f32 = 11.0;
/// From the middle to either end, and to the towers.
const REACH: f32 = 900.0;
const TOWER: f32 = 430.0;
/// One field of the lattice.
const FIELD: f32 = 30.0;

/// The side of the house towards the planet. The bay and the gallery open in it.
const SIDE: f32 = 64.0;
/// The bay, inside.
const BAY_LOW: Vec3 = vec3(-6.0, 0.0, -30.0);
const BAY_HIGH: Vec3 = vec3(61.0, 26.0, 30.0);
/// Its mouth in the side: z and top.
const MOUTH: f32 = 27.0;
const LINTEL: f32 = 23.5;
/// The way from the bay to the gallery. Doors are a little narrower and lower.
const HALL_LOW: Vec3 = vec3(43.5, 0.0, -62.0);
const HALL_HIGH: Vec3 = vec3(47.1, 3.1, -31.5);
const DOOR: [f32; 2] = [44.0, 46.6];
const DOOR_TOP: f32 = 2.6;
const GALLERY_LOW: Vec3 = vec3(36.0, 0.0, -87.0);
const GALLERY_HIGH: Vec3 = vec3(62.0, 15.5, -63.5);
/// The tall window: z, y, z, y.
const WINDOW: [f32; 4] = [-85.0, 0.55, -65.5, 14.4];

/// Where the lift and the car open into the hall.
const LINE_DOORS: [[f32; 2]; 2] = [[-44.2, -41.8], [-51.8, -49.4]];
/// Their shafts, from the pit to the collar on the roof.
const SHAFTS: [[Vec3; 2]; 2] = [[vec3(40.2, -1.4, -44.6), vec3(43.4, 49.2, -41.4)], [vec3(47.2, -1.4, -52.2), vec3(50.4, 45.4, -49.0)]];
/// The lamp in the hall that is about to give up, and its light.
pub const FAILING: Vec3 = vec3(46.5, 1.9, -41.1);
pub const FAILING_LIGHT: f32 = 17.0;

/// Where to set down, where to stand at the window, and what is on the way between them. x and z.
pub const PAD: [f64; 2] = [32.0, 0.0];
pub const WAY: [[f64; 2]; 5] = [[45.3, -20.0], [45.3, -33.0], [45.3, -60.0], [47.5, -71.0], [57.0, -76.0]];
/// From the window back to the lift in the hall. Then from the cabin over the platform to its far corner, measured from
/// the middle of the cabin.
pub const BACK: [[f64; 2]; 5] = [[49.4, -76.0], [46.6, -70.0], [45.3, -60.0], [45.3, -43.2], [41.9, -43.0]];
pub const OUT: [[f64; 2]; 3] = [[3.0, 0.2], [9.0, 2.6], [15.0, 6.2]];
/// In front of the mouth, looking in.
pub const GATE: [f64; 3] = [560.0, 22.0, 0.0];

pub fn build() -> Build {
    let mut b = Build::new();
    lattice(&mut b);
    for z in [-TOWER, TOWER] {
        tower(&mut b, z);
    }
    boom(&mut b);
    cables(&mut b);
    drums(&mut b);
    ends(&mut b);
    house(&mut b);
    bay(&mut b);
    hall(&mut b);
    gallery(&mut b);
    for line in [lift::LIFT, lift::CAR] {
        lift_way(&mut b, line);
        cabin(&mut b, line);
    }
    platform(&mut b);
    helm(&mut b);
    solids(&mut b);
    b
}

fn lattice(b: &mut Build) {
    let n = (2.0 * REACH / FIELD) as i32;
    let at = |x: f32, y: f32, z: f32| vec3(x * WIDE, LINE + y * TALL, z);
    b.size = Size::Hull;
    for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        b.beam(at(x, y, -REACH), at(x, y, REACH), 2.2, 2.2, Vec3::Y, STEEL);
    }
    // The trunk that people and pipes go through.
    let trunk = |z: f32| ring(vec3(0.0, LINE - 2.0, z), vec2(6.5, 5.5), 8, 0.35);
    b.loft(&[trunk(-REACH), trunk(REACH)], true, |_, i| if i == 0 || i == 3 || i == 7 || i == 4 { CABINS } else { HULL });
    for i in 0..n {
        let z = -REACH + i as f32 * FIELD;
        for s in [-1.0f32, 1.0] {
            b.beam(at(s, -1.0, z), at(s, 1.0, z), 1.3, 1.3, Vec3::Z, STEEL);
            let (p, q) = if i % 2 == 0 { (-1.0, 1.0) } else { (1.0, -1.0) };
            b.beam(at(s, p, z), at(s, q, z + FIELD), 1.0, 1.0, Vec3::X, STEEL);
            b.beam(at(-1.0, s, z), at(1.0, s, z), 1.3, 1.3, Vec3::Y, STEEL);
        }
        b.size = Size::Large;
        let (p, q) = if i % 2 == 0 { (-1.0, 1.0) } else { (1.0, -1.0) };
        for s in [-1.0f32, 1.0] {
            b.beam(at(p, s, z), at(q, s, z + FIELD), 0.7, 0.7, Vec3::Y, STEEL);
            // Gussets where the bars meet.
            for y in [-1.0f32, 1.0] {
                let m = at(s, y, z) + vec3(s * 1.2, -y * 1.2, 0.0);
                b.block(m - vec3(0.15, 2.2, 2.6), m + vec3(0.15, 2.2, 2.6), DARK);
            }
        }
        // Hoops round the trunk, a string of lamps along the top.
        b.loft(&[ring(vec3(0.0, LINE - 2.0, z - 0.6), vec2(7.2, 6.2), 8, 0.35), ring(vec3(0.0, LINE - 2.0, z + 0.6), vec2(7.2, 6.2), 8, 0.35)], true, |_, _| DARK);
        if i % 2 == 0 {
            b.size = Size::Hull;
            for s in [-1.0f32, 1.0] {
                let p = at(s, 1.0, z) + vec3(0.0, 4.6, 0.0);
                b.block(p - Vec3::splat(0.35), p + Vec3::splat(0.35), Paint::lamp(WARM, 22.0));
                b.size = Size::Large;
                b.pipe(&[p - Vec3::Y * 4.0, p], 0.14, 5, STEEL);
                b.size = Size::Hull;
            }
        }
        // The road along the top: grating, kerbs and rails.
        b.size = Size::Large;
        b.block(at(-0.92, 1.0, z + 0.3) + Vec3::Y * 1.1, at(0.92, 1.0, z + FIELD - 0.3) + Vec3::Y * 1.5, DARK);
        b.size = Size::Small;
        for s in [-1.0f32, 1.0] {
            let rail = at(s * 0.93, 1.0, z) + Vec3::Y * 1.5;
            for h in [0.6, 1.1] {
                b.beam(rail + Vec3::Y * h, rail + vec3(0.0, h, FIELD), 0.07, 0.07, Vec3::Y, PIPE);
            }
            for k in 0..10 {
                let p = rail + Vec3::Z * k as f32 * 3.0;
                b.beam(p, p + Vec3::Y * 1.1, 0.07, 0.07, Vec3::Z, PIPE);
            }
            // Pipes under the road.
            b.beam(at(s * 0.7, 0.86, z), at(s * 0.7, 0.86, z + FIELD), 0.8, 0.8, Vec3::Y, PIPE);
            b.beam(at(s * 0.55, 0.86, z), at(s * 0.55, 0.86, z + FIELD), 0.45, 0.45, Vec3::Y, CREAM);
        }
    }
}

/// The tower near the bow is lower, so that the ship leans forward.
fn stature(z: f32) -> f32 {
    if z < 0.0 { 0.74 } else { 1.0 }
}

/// Half the distance between the legs at a height over the line, for a tower of full height.
fn spread(h: f32) -> f32 {
    34.0 - 14.0 * ((h + 44.0) / 304.0)
}

fn tower(b: &mut Build, z: f32) {
    let k0 = stature(z);
    let foot = |s: f32, h: f32, grow: f32| {
        let t = (h + 44.0) / 304.0;
        let (x, w, d) = (s * spread(h), 8.5 - 3.6 * t + grow, 12.5 - 4.5 * t + grow);
        let c = 2.0;
        let y = LINE + h * k0;
        vec![
            vec3(x - w + c, y, z - d), vec3(x + w - c, y, z - d), vec3(x + w, y, z - d + c), vec3(x + w, y, z + d - c),
            vec3(x + w - c, y, z + d), vec3(x - w + c, y, z + d), vec3(x - w, y, z + d - c), vec3(x - w, y, z - d + c),
        ]
    };
    for s in [-1.0f32, 1.0] {
        b.size = Size::Hull;
        b.loft(&[foot(s, -52.0, -4.0), foot(s, -44.0, 0.0), foot(s, 262.0, 0.0), foot(s, 268.0, -2.0)], true, |_, i| {
            if i % 4 == 0 && s * z > 0.0 { CABINS } else { HULL }
        });
        b.size = Size::Large;
        for k in 0..10 {
            let h = -30.0 + k as f32 * 30.0;
            b.loft(&[foot(s, h, 0.45), foot(s, h + 2.2, 0.45)], true, |_, _| if k % 3 == 0 { RUST } else { DARK });
        }
        // A lift shaft up the outside, and the ladder beside it.
        let rail = |h: f32| vec3(s * (spread(h) + 9.2 - 3.6 * (h + 44.0) / 304.0), LINE + h * k0, z - 2.0);
        b.beam(rail(-40.0), rail(258.0), 3.0, 1.6, Vec3::Z, STEEL);
        for k in 0..5 {
            let p = rail(-20.0 + k as f32 * 62.0);
            b.block(p - vec3(1.6, 2.2, 1.9), p + vec3(1.6, 2.2, 1.9), CREAM);
        }
        b.size = Size::Small;
        for k in 0..150 {
            let p = rail(-40.0 + k as f32 * 2.0) + vec3(0.0, 0.0, 4.0);
            b.beam(p, p + Vec3::Z * 1.0, 0.1, 0.1, Vec3::Y, PIPE);
        }
    }
    for (k, h) in [-22.0f32, 58.0, 128.0, 196.0, 250.0].into_iter().enumerate() {
        let w = spread(h);
        let y = LINE + h * k0;
        b.size = Size::Hull;
        b.beam(vec3(-w, y, z), vec3(w, y, z), 9.0, 10.0, Vec3::Y, if k == 4 { RUST } else { HULL });
        b.size = Size::Large;
        // A gallery on top of each crossing, with its lamps.
        b.block(vec3(-w + 5.0, y + 5.0, z - 7.0), vec3(w - 5.0, y + 5.6, z + 7.0), DARK);
        for s in [-1.0f32, 1.0] {
            b.beam(vec3(-w + 5.0, y + 6.8, z + s * 6.8), vec3(w - 5.0, y + 6.8, z + s * 6.8), 0.12, 0.12, Vec3::Y, PIPE);
            b.block(vec3(-3.0, y - 1.5, z + s * 4.4), vec3(3.0, y + 1.0, z + s * 5.2), Paint::lamp(WARM, if k % 2 == 0 { 5.0 } else { 0.0 }));
        }
        if k > 0 && k < 4 {
            // Crossed bars between the crossings.
            let below = [-22.0f32, 58.0, 128.0, 196.0][k - 1];
            let v = spread(below);
            for s in [-1.0f32, 1.0] {
                b.beam(vec3(-s * v, LINE + below * k0, z), vec3(s * w, y, z), 1.6, 1.6, Vec3::Z, STEEL);
            }
        }
    }
    b.size = Size::Hull;
    for s in [-1.0f32, 1.0] {
        let top = vec3(s * spread(262.0), LINE + 268.0 * k0, z);
        b.pipe(&[top, top + Vec3::Y * 26.0], 0.6, 5, STEEL);
        b.block(top + vec3(-0.9, 26.0, -0.9), top + vec3(0.9, 27.8, 0.9), RED);
    }
}

/// Height of the main cables along the ship.
fn hang(z: f32) -> f32 {
    let a = z.abs();
    let top = 262.0 * stature(z);
    if a < TOWER {
        LINE + 26.0 + (top - 26.0) * (a / TOWER).powi(2)
    } else {
        let t = (a - TOWER) / (REACH - TOWER);
        LINE + top * (1.0 - t).powf(1.35) + TALL * t
    }
}

/// Middle of a main cable: `s` is the side, -1 or 1.
pub fn cable(s: f32, z: f32) -> Vec3 {
    vec3(s * (WIDE + 5.8 * ((hang(z) - LINE) / 262.0).clamp(0.0, 1.0)), hang(z), z)
}

fn cables(b: &mut Build) {
    let n = (2.0 * REACH / FIELD) as i32;
    for s in [-1.0f32, 1.0] {
        let points: Vec<Vec3> = (0..=96).map(|i| cable(s, -REACH + i as f32 * REACH / 48.0)).collect();
        b.size = Size::Hull;
        b.pipe(&points, 1.5, 8, CABLE);
        for i in 1..n {
            let z = -REACH + i as f32 * FIELD;
            b.size = Size::Hull;
            let (low, high) = (vec3(s * WIDE, LINE + TALL, z), cable(s, z));
            b.pipe(&[low, high], 0.32, 4, CABLE);
            // A lamp on every clamp. Together they make a wave of light that runs to the bow.
            b.block(high + vec3(-0.8, 1.8, -0.8), high + vec3(0.8, 3.2, 0.8), WAVE);
            b.size = Size::Large;
            b.block(high - vec3(2.0, 1.8, 1.4), high + vec3(2.0, 1.8, 1.4), STEEL);
            b.block(low - vec3(1.4, 0.5, 1.4), low + vec3(1.4, 3.0, 1.4), STEEL);
        }
    }
}

fn drums(b: &mut Build) {
    let paints = [HULL, RUST, CREAM, HULL, DARK, CREAM, RUST];
    let mut k = 0;
    for side in [-1.0f32, 1.0] {
        for i in 0..7 {
            let z = side * (278.0 + i as f32 * 84.0);
            k += 1;
            // One place on the line stands empty.
            let empty = side > 0.0 && i == 4 || side < 0.0 && i == 6;
            let y = LINE - 48.0;
            b.size = Size::Hull;
            if side < 0.0 && i == 0 {
                garden(b, vec3(0.0, y, z));
            } else if !empty && ((z.abs() - TOWER).abs() > 48.0) {
                let paint = paints[k % 7];
                b.tapered(
                    &[(-38.0, 9.0), (-36.0, 17.0), (-30.0, 26.0), (-27.0, 28.0), (27.0, 28.0), (30.0, 26.0), (36.0, 17.0), (38.0, 9.0)]
                        .map(|(d, r)| (vec3(0.0, y, z + d), r)),
                    28,
                    paint,
                );
                b.wall(vec3(-28.0, y - 28.0, z - 38.0), vec3(28.0, y + 28.0, z + 38.0));
                b.size = Size::Large;
                for d in [-26.0f32, -13.0, 0.0, 13.0, 26.0] {
                    b.tapered(&[(vec3(0.0, y, z + d - 0.8), 28.7), (vec3(0.0, y, z + d + 0.8), 28.7)], 28, DARK);
                }
                b.block(vec3(-1.2, y + 27.0, z - 27.0), vec3(1.2, y + 29.6, z + 27.0), STEEL);
                b.pipe(&[vec3(28.8, y, z - 24.0), vec3(28.8, y, z + 24.0)], 0.5, 6, PIPE);
                b.pipe(&[vec3(20.8, y + 20.8, z - 24.0), vec3(20.8, y + 20.8, z + 24.0)], 0.35, 6, PIPE);
                b.pipe(&[vec3(0.0, y, z + side * 37.0), vec3(0.0, y, z + side * 41.0)], 4.0, 12, STEEL);
            }
            // The cradle it hangs in.
            b.size = Size::Large;
            for d in [-20.0f32, 20.0] {
                let arc = |a: f32| vec3(a.sin() * 29.6, y + a.cos() * 29.6, z + d);
                b.pipe(&(-7..=7).map(|j| arc(j as f32 * 0.2)).collect::<Vec<_>>(), 0.9, 6, STEEL);
                for s in [-1.0f32, 1.0] {
                    b.beam(vec3(s * WIDE, LINE - TALL, z + d), arc(s * 1.4), 1.0, 1.0, Vec3::Z, STEEL);
                }
            }
        }
    }
}

/// One drum is all glass, with a lit garden in it.
fn garden(b: &mut Build, m: Vec3) {
    const SIDES: usize = 18;
    let mut dice = Dice(5);
    b.size = Size::Hull;
    b.wall(m - vec3(28.0, 28.0, 38.0), m + vec3(28.0, 28.0, 38.0));
    let at = |i: usize, r: f32, z: f32| {
        let a = i as f32 / SIDES as f32 * TAU;
        m + vec3(a.cos() * r, a.sin() * r, z)
    };
    let hoops = [(-38.0f32, 12.0f32), (-30.0, 24.0), (-20.0, 27.0), (-10.0, 27.6), (0.0, 27.8), (10.0, 27.6), (20.0, 27.0), (30.0, 24.0), (38.0, 12.0)];
    for (k, w) in hoops.windows(2).enumerate() {
        for i in 0..SIDES {
            // Soil side below, leaves above, and lamps shining through them.
            let up = ((i as f32 + 0.5) / SIDES as f32 * TAU).sin();
            let glow = if up < -0.75 { 0.25 } else { 0.5 + 1.1 * dice.roll() };
            let green = [0.30 + 0.25 * dice.roll(), 0.95, 0.34 + 0.12 * dice.roll()];
            let pane = Paint { rough: 0.12, ..Paint::lamp(green.map(|c| c * 0.55), glow) };
            b.face(&[at(i, w[0].1, w[0].0), at(i + 1, w[0].1, w[0].0), at(i + 1, w[1].1, w[1].0), at(i, w[1].1, w[1].0)], pane);
        }
        let ring: Vec<Vec3> = (0..=SIDES).map(|i| at(i, w[0].1 + 0.1, w[0].0)).collect();
        b.pipe(&ring, if k % 2 == 0 { 0.7 } else { 0.35 }, 5, STEEL);
    }
    for i in 0..SIDES {
        b.pipe(&hoops.map(|(z, r)| at(i, r + 0.1, z)), if i % 3 == 0 { 0.6 } else { 0.3 }, 5, STEEL);
    }
    for s in [-1.0f32, 1.0] {
        b.tapered(&[(m + Vec3::Z * s * 37.0, 12.6), (m + Vec3::Z * s * 41.0, 10.0)], 18, HULL);
    }
}

/// Engines at one end and a prow with the helm at the other, so that nobody has to ask which way it goes.
fn ends(b: &mut Build) {
    let line = LINE - 6.0;
    // Stern: three round fuel tanks, a shield, and the engine block the cables end in.
    b.size = Size::Hull;
    for (x, y) in [(-34.0f32, -20.0f32), (34.0, -20.0), (0.0, 38.0)] {
        let r = 27.0f32;
        let m = vec3(x, line + y, REACH - 6.0);
        let ball: Vec<(Vec3, f32)> = (0..=10).map(|i| i as f32 / 10.0 * PI).map(|a| (m - Vec3::Z * a.cos() * r, (a.sin() * r).max(0.4))).collect();
        b.tapered(&ball, 24, CREAM);
        b.size = Size::Large;
        b.tapered(&[(m - Vec3::Z * 1.0, r + 0.7), (m + Vec3::Z * 1.0, r + 0.7)], 24, DARK);
        b.size = Size::Hull;
    }
    let block = |z: f32, k: f32| ring(vec3(0.0, line, REACH + z), vec2(74.0, 60.0) * k, 8, 0.5);
    b.loft(&[block(20.0, 0.98), block(24.0, 1.06), block(30.0, 1.06), block(34.0, 0.98)], true, |_, _| DARK);
    b.loft(&[block(34.0, 0.86), block(74.0, 0.86), block(96.0, 0.62)], true, |_, i| if i % 4 == 1 { RUST } else { HULL });
    b.wall(vec3(-79.0, line - 64.0, REACH - 34.0), vec3(79.0, line + 66.0, REACH + 100.0));
    b.size = Size::Large;
    for k in 0..5 {
        let z = 38.0 + k as f32 * 8.0;
        b.loft(&[block(z, 0.88), block(z + 2.0, 0.88)], true, |_, _| STEEL);
    }
    // One great bell and four round it. They are only kept warm: a dull red deep in each throat.
    for (x, y, r) in [(0.0f32, 0.0f32, 27.0f32), (-45.0, -27.0, 14.0), (45.0, -27.0, 14.0), (-45.0, 27.0, 14.0), (45.0, 27.0, 14.0)] {
        let from = if r > 20.0 { 90.0 } else { 70.0 };
        let at = |z: f32| vec3(x, line + y, REACH + from + z * r);
        let shape = [(0.0f32, 0.42f32), (0.30, 0.34), (0.62, 0.52), (1.15, 0.80), (1.75, 0.98), (2.2, 1.05)];
        b.size = Size::Hull;
        // Outside, and the inside seen from behind.
        let rings = |grow: f32| -> Vec<Vec<Vec3>> {
            let one = |(z, k): &(f32, f32)| {
                (0..24).map(|i| i as f32 / 24.0 * TAU).map(|a| at(*z) + vec3(a.cos(), a.sin(), 0.0) * (k * r + grow)).collect()
            };
            shape.iter().map(one).collect()
        };
        b.loft(&rings(0.0), false, |_, _| DARK);
        let throat = |k: usize| match k {
            0 => Paint::lamp([1.0, 0.16, 0.03], 2.4).beating(Beat::Drive),
            1 => Paint::lamp([0.8, 0.13, 0.03], 0.7).beating(Beat::Drive),
            _ => Paint { skin: Skin::Plain, ..DARK },
        };
        inner(b, &rings(-0.8), throat);
        b.wall(at(0.0) - vec3(r, r, 0.0), at(2.2) + vec3(r, r, 0.0));
        b.size = Size::Large;
        for (z, k) in [(0.62f32, 0.54f32), (1.15, 0.82), (1.75, 1.0), (2.16, 1.06)] {
            // Open hoops, so the bell stays open too.
            let hoop = |z: f32, grow: f32| ring(at(z), Vec2::splat(k * r + grow), 24, 0.0);
            b.loft(&[hoop(z, -0.2), hoop(z, 0.6), hoop(z + 0.05, 0.6), hoop(z + 0.05, -0.2)], false, |_, _| STEEL);
        }
        for i in 0..6 {
            let a = i as f32 / 6.0 * TAU + 0.3;
            let out = vec3(a.cos(), a.sin(), 0.0);
            b.pipe(&[at(0.0) + out * r * 0.75, at(0.62) + out * r * 0.55, at(1.15) + out * r * 0.83], r * 0.03, 6, PIPE);
        }
    }
    // Fins that shed heat, swept back over the stern.
    for s in [-1.0f32, 1.0] {
        let fin = |k: f32| {
            let y = LINE + 4.0 + k;
            [vec3(s * 60.0, y, REACH + 10.0), vec3(s * 60.0, y, REACH + 66.0), vec3(s * 190.0, y + 14.0, REACH + 104.0), vec3(s * 190.0, y + 14.0, REACH + 72.0)]
        };
        b.size = Size::Hull;
        b.solid(&[fin(-0.7), fin(0.7)], DARK);
        b.wall(vec3(s * 60.0, LINE, REACH + 8.0), vec3(s * 190.0, LINE + 22.0, REACH + 106.0));
        b.size = Size::Large;
        for k in 0..14 {
            let t = (k as f32 + 0.5) / 14.0;
            let (x, y) = (s * (60.0 + 130.0 * t), LINE + 4.0 + 14.0 * t);
            b.block(vec3(x - 0.5, y - 1.9, REACH + 12.0 + 62.0 * t), vec3(x + 0.5, y + 1.9, REACH + 64.0 + 38.0 * t), STEEL);
        }
    }

    // Bow: a long prow with a sharp keel, and the helm on top, its windows lit all the way round.
    let bow = |z: f32, w: f32, top: f32, low: f32| {
        let y = LINE;
        vec![
            vec3(w, y - 2.0, -REACH + z), vec3(w * 0.8, y + top, -REACH + z), vec3(-w * 0.8, y + top, -REACH + z), vec3(-w, y - 2.0, -REACH + z),
            vec3(-w * 0.35, y - low, -REACH + z), vec3(w * 0.35, y - low, -REACH + z),
        ]
    };
    let hull = [bow(-172.0, 1.6, 0.5, 5.0), bow(-120.0, 13.0, 7.0, 19.0), bow(-50.0, 26.0, 15.0, 34.0), bow(30.0, 31.0, 19.0, 38.0), bow(54.0, 20.0, 13.0, 20.0)];
    b.size = Size::Hull;
    b.loft(&hull, true, |k, i| match i {
        1 => CREAM,
        0 | 2 if k == 2 => CABINS,
        3 | 5 => HULL,
        4 => DARK,
        _ => if k == 0 { RUST } else { HULL },
    });
    b.wall(vec3(-31.0, LINE - 38.0, -REACH - 60.0), vec3(31.0, LINE + 19.0, -REACH + 54.0));
    b.wall(vec3(-20.0, LINE - 28.0, -REACH - 120.0), vec3(20.0, LINE + 12.0, -REACH - 60.0));
    b.wall(vec3(-10.0, LINE - 19.0, -REACH - 172.0), vec3(10.0, LINE + 7.0, -REACH - 120.0));
    // The helm itself is a room, see `helm`. This is what carries it, and its roof.
    let floor = HELM_FLOOR - LINE;
    b.loft(&[helm_ring(floor - 11.0, 1.3, 0.0), helm_ring(floor - 0.05, 1.0, 0.0)], true, |_, _| HULL);
    b.loft(&[helm_ring(floor + HELM_TALL, 1.22, -1.0), helm_ring(floor + HELM_TALL + 2.0, 1.18, -1.0), helm_ring(floor + HELM_TALL + 3.4, 0.9, 0.0)], true, |_, _| CREAM);
    b.nets.push(Solid { low: vec3(-16.0, LINE + 15.0, -REACH - 28.0).as_dvec3(), high: vec3(20.5, LINE + 33.0, -REACH + 26.0).as_dvec3() });
    // Low lamps down both edges of the foredeck. From the wheel they run together at the bow.
    b.size = Size::Large;
    let stations = [(-172.0f32, 1.6f32, 0.5f32), (-120.0, 13.0, 7.0), (-50.0, 26.0, 15.0)];
    for k in 0..13 {
        let d = -56.0 - k as f32 * 9.2;
        let i = if d < -120.0 { 0 } else { 1 };
        let (p, q) = (stations[i], stations[i + 1]);
        let t = (d - p.0) / (q.0 - p.0);
        let (w, top) = (p.1 + (q.1 - p.1) * t, p.2 + (q.2 - p.2) * t);
        for s in [-1.0f32, 1.0] {
            let m = vec3(s * w * 0.74, LINE + top, -REACH + d);
            b.block(m - vec3(0.12, 0.3, 0.12), m + vec3(0.12, 0.45, 0.12), DARK);
            b.block(m + vec3(-0.2, 0.45, -0.2), m + vec3(0.2, 0.75, 0.2), Paint::lamp(WARM, 16.0));
        }
    }
    b.size = Size::Hull;
    b.pipe(&[vec3(0.0, LINE + 33.0, -REACH), vec3(0.0, LINE + 96.0, -REACH + 16.0)], 0.7, 6, STEEL);
    b.block(vec3(-0.9, LINE + 95.0, -REACH + 15.0), vec3(0.9, LINE + 96.8, -REACH + 17.0), RED);
    for s in [-1.0f32, 1.0] {
        // Head lamps under the prow, and an anchor-like brace on each cheek.
        b.block(vec3(s * 15.0 - 1.6, LINE - 9.0, -REACH - 119.0), vec3(s * 15.0 + 1.6, LINE - 7.4, -REACH - 116.0), Paint::lamp(PALE, 18.0));
        b.beam(vec3(s * 14.0, LINE + 2.0, -REACH - 118.0), vec3(s * 30.0, LINE + 2.0, -REACH - 30.0), 1.6, 3.0, Vec3::Y, RUST);
    }
}

/// The inside of an open shape: the same skin, facing the other way.
fn inner(b: &mut Build, rings: &[Vec<Vec3>], paint: impl Fn(usize) -> Paint) {
    for (k, w) in rings.windows(2).enumerate() {
        for i in 0..w[0].len() {
            let j = (i + 1) % w[0].len();
            b.face(&[w[0][i], w[1][i], w[1][j], w[0][j]], paint(k));
        }
    }
}

/// A boom for small craft to tie up to, with one that comes and goes and two more
/// at rest. They are what the eye measures by.
fn boom(b: &mut Build) {
    let (z, y) = (-141.0f32, 6.0f32);
    let (from, to) = (SIDE - 1.0, SIDE + 104.0);
    b.size = Size::Hull;
    for (dy, dz) in [(-2.6f32, -2.6f32), (-2.6, 2.6), (2.6, 0.0)] {
        b.beam(vec3(from, y + dy, z + dz), vec3(to, y + dy * 0.8, z + dz * 0.8), 0.7, 0.7, Vec3::Y, STEEL);
    }
    b.wall(vec3(from, y - 3.0, z - 3.0), vec3(to + 8.0, y + 3.0, z + 3.0));
    b.size = Size::Large;
    for k in 0..15 {
        let x = from + k as f32 * 7.0;
        let p = [vec3(x, y - 2.5, z - 2.5), vec3(x, y - 2.5, z + 2.5), vec3(x, y + 2.5, z)];
        for i in 0..3 {
            b.beam(p[i], p[(i + 1) % 3], 0.35, 0.35, Vec3::X, STEEL);
            b.beam(p[i], p[(i + 1) % 3] + Vec3::X * 7.0, 0.3, 0.3, Vec3::X, STEEL);
        }
        if k % 3 == 1 {
            b.block(vec3(x - 0.3, y + 2.9, z - 0.3), vec3(x + 0.3, y + 3.5, z + 0.3), Paint::lamp(WARM, 20.0));
        }
    }
    // The way through the middle, and the collar at the end.
    b.size = Size::Hull;
    b.tapered(&[(vec3(from, y, z), 1.5), (vec3(to, y, z), 1.5)], 12, CREAM);
    b.tapered(&[(vec3(to - 2.0, y, z), 2.4), (vec3(to, y, z), 4.2), (vec3(to + 5.0, y, z), 4.2), (vec3(to + 7.0, y, z), 2.8)], 16, RUST);
    b.block(vec3(to + 1.0, y + 4.2, z - 0.5), vec3(to + 2.0, y + 5.2, z + 0.5), RED);
    b.mover = Mover::Tender;
    craft(b, moving::DOCK.as_vec3(), vec3(0.0, 0.0, -1.0), CREAM);
    b.mover = Mover::Still;
    b.size = Size::Large;
    b.tapered(&[(vec3(to + 3.0, y - 4.0, z), 1.6), (vec3(to + 3.0, y - 7.0, z), 1.6)], 12, DARK);
    craft(b, vec3(128.0, 72.0, 236.0), vec3(-0.35, -0.12, -1.0), RUST);
    b.wall(vec3(116.0, 64.0, 222.0), vec3(140.0, 80.0, 250.0));
    craft(b, vec3(-74.0, 148.0, -262.0), vec3(0.2, -0.1, 1.0), CREAM);
    b.wall(vec3(-86.0, 140.0, -276.0), vec3(-62.0, 156.0, -248.0));
}

/// A tender some 18 m long: a cabin, a tank and two little engines.
fn craft(b: &mut Build, m: Vec3, way: Vec3, paint: Paint) {
    let way = way.normalize();
    let side = way.cross(Vec3::Y).normalize();
    let up = side.cross(way);
    let at = |x: f32, y: f32, z: f32| m + side * x + up * y + way * z;
    b.size = Size::Hull;
    let hull = [(-7.0f32, 1.8f32), (-6.0, 2.6), (3.0, 2.8), (6.5, 2.2), (9.0, 0.9)];
    let rings: Vec<Vec<Vec3>> = hull.iter().map(|(z, r)| {
        (0..8).map(|i| (i as f32 + 0.5) / 8.0 * TAU).map(|a| at(a.cos() * r * 1.15, a.sin() * r, *z)).collect()
    }).collect();
    b.loft(&rings, true, |_, _| Paint { skin: Skin::Plain, ..paint });
    b.beam(at(0.0, 1.75, 5.1), at(0.0, 1.35, 7.3), 2.6, 1.0, up, Paint::lamp(WARM, 5.0));
    b.size = Size::Large;
    for s in [-1.0f32, 1.0] {
        b.tapered(&[(at(s * 3.7, 0.0, -8.6), 1.15), (at(s * 3.7, 0.0, -7.4), 0.7), (at(s * 3.7, 0.0, -6.6), 1.0), (at(s * 3.7, 0.0, -1.0), 1.0), (at(s * 3.7, 0.0, 0.2), 0.4)], 12, DARK);
        b.beam(at(s * 2.4, 0.0, -4.0), at(s * 3.6, 0.0, -4.0), 1.6, 0.5, up, STEEL);
        b.block(at(s * 3.7, 1.3, -2.0) - Vec3::splat(0.22), at(s * 3.7, 1.3, -2.0) + Vec3::splat(0.22), if s > 0.0 { Paint::lamp([0.1, 1.0, 0.3], 16.0) } else { RED });
    }
}

/// The outline of the house at one place along the ship. The side towards the planet is upright.
fn section(z: f32, k: f32) -> Vec<Vec3> {
    vec![
        vec3(SIDE * k, -9.0 * k, z), vec3(SIDE * k, 34.0, z), vec3(SIDE * k - 24.0, LINE - TALL - 1.0, z), vec3(-40.0 * k, LINE - TALL - 1.0, z),
        vec3(-60.0 * k, 26.0, z), vec3(-60.0 * k, -20.0 * k, z), vec3(-38.0 * k, -58.0 * k, z), vec3(22.0 * k, -66.0 * k, z), vec3(52.0 * k, -34.0 * k, z),
    ]
}

fn house(b: &mut Build) {
    b.size = Size::Hull;
    let paint = |i: usize| match i {
        5 => CREAM,
        3 | 8 => DARK,
        4 => CABINS,
        _ => HULL,
    };
    // Two halves with the upright side left open. That side is a sheet of its own, with holes in it.
    let (bow, stern) = (-190.0f32, 190.0f32);
    b.loft(&[section(bow - 46.0, 0.62), section(bow, 1.0)], true, |_, i| if i == 0 { CABINS } else { paint(i) });
    b.loft(&[section(stern, 1.0), section(stern + 34.0, 0.7)], true, |_, i| paint(i));
    let (p, q) = (section(bow, 1.0), section(stern, 1.0));
    for i in 1..9 {
        let j = (i + 1) % 9;
        if i == 1 {
            // The lift and the car come out here.
            let (up, wide) = (p[j] - p[i], p[i].x - p[j].x);
            let at = |x: f32| (p[i].x - x) / wide * up.length();
            let holes = SHAFTS.map(|[low, high]| [at(high.x), low.z - bow, at(low.x), high.z - bow]);
            b.sheet(p[i], up, q[i] - p[i], &holes, 400.0, paint(i));
            continue;
        }
        b.face(&[p[i], p[j], q[j], q[i]], paint(i));
    }
    let mouth = [-MOUTH - bow, 9.0, MOUTH - bow, 9.0 + LINTEL];
    let window = [WINDOW[0] - bow, 9.0 + WINDOW[1], WINDOW[2] - bow, 9.0 + WINDOW[3]];
    let ends = |z0: f32, z1: f32| [z0 - bow, 0.0, z1 - bow, 43.0];
    let side = vec3(SIDE, -9.0, bow);
    let (along, up) = (Vec3::Z * (stern - bow), Vec3::Y * 43.0);
    // Facing out means up x along here, so the sheet runs up first.
    let swap = |h: [f32; 4]| [h[1], h[0], h[3], h[2]];
    b.sheet(side, up, along, &[swap(ends(bow - 1.0, -100.0)), swap(ends(45.0, stern + 1.0)), swap(mouth), swap(window)], 3.0, HULL);
    b.sheet(side, up, along, &[swap(ends(-100.0, 45.0))], 60.0, CABINS);

    // Everything that stands proud of the skin.
    let mut dice = Dice(7);
    b.size = Size::Large;
    for k in 0..26 {
        let z = bow + 7.0 + k as f32 * 15.0;
        let clear = !(-96.0..=-60.0).contains(&z) && !(-34.0..=34.0).contains(&z);
        let (p, q) = (section(z - 0.7, 1.0), section(z + 0.7, 1.0));
        let grown = |r: &Vec<Vec3>, by: f32| {
            let m = r.iter().sum::<Vec3>() / 9.0;
            r.iter().map(|v| *v + (*v - m).with_z(0.0).normalize() * by).collect::<Vec<_>>()
        };
        if clear {
            // A band without a middle: there are rooms in there.
            b.loft(&[p.clone(), grown(&p, 1.3), grown(&q, 1.3), q.clone()], false, |_, _| STEEL);
        }
        for i in 1..9 {
            let j = (i + 1) % 9;
            let (a, e) = (section(z + 0.7, 1.0), section(z + 14.3, 1.0));
            // Nothing is bolted over people's windows.
            let shaft = SHAFTS.iter().position(|[low, high]| i == 1 && a[0].z < low.z && e[0].z > high.z);
            if let Some(shaft) = shaft {
                // Nor over the shafts. The rest of the plates stay the same as if they were not there.
                plating(&mut Build::new(), [e[i], a[i], a[j], e[j]], &mut dice, paint(i));
                for (from, to) in [&[(0.0, 0.8)][..], &[(0.0, 0.52), (0.75, 1.0)]][shaft] {
                    let at = |r: &Vec<Vec3>, t: f32| r[i].lerp(r[j], t);
                    plating(b, [at(&e, *from), at(&a, *from), at(&a, *to), at(&e, *to)], &mut Dice(11), paint(i));
                }
            } else if i != 4 {
                plating(b, [e[i], a[i], a[j], e[j]], &mut dice, paint(i));
            }
        }
    }
    // On the upright side round the mouth and the window, and in a band above the cabins.
    let mut side = |b: &mut Build, z0: f32, z1: f32, y0: f32, y1: f32| {
        plating(b, [vec3(SIDE, y0, z1), vec3(SIDE, y0, z0), vec3(SIDE, y1, z0), vec3(SIDE, y1, z1)], &mut dice, HULL);
    };
    for (z0, z1, y0, y1) in [
        (-99.0f32, -87.0f32, -8.5f32, 26.5f32), (-86.5, -76.0, -8.5, -1.0), (-75.5, -64.0, -8.5, -1.0), (-86.5, -76.0, 16.0, 26.5),
        (-75.5, -64.0, 16.0, 26.5), (-63.0, -48.0, -8.5, 26.5), (-47.0, -31.5, -8.5, 26.5), (31.5, 44.0, -8.5, 26.5),
        (-30.0, -15.0, -8.5, -3.6), (-15.0, 0.0, -8.5, -3.6), (0.0, 15.0, -8.5, -3.6), (15.0, 30.0, -8.5, -3.6),
    ] {
        side(b, z0, z1, y0, y1);
    }
    for (z0, n) in [(-182.0f32, 5), (46.0, 9)] {
        for k in 0..n {
            let z = z0 + k as f32 * 15.0;
            side(b, z + 1.0, z + 14.0, 19.0, 26.5);
        }
    }
    // The frame round the mouth, striped, with lamps that show the way in.
    b.size = Size::Hull;
    for s in [-1.0f32, 1.0] {
        b.block(vec3(SIDE - 0.5, -3.0, s * MOUTH), vec3(SIDE + 2.4, LINTEL + 4.0, s * (MOUTH + 3.4)), RUST);
    }
    b.block(vec3(SIDE - 0.5, LINTEL, -MOUTH), vec3(SIDE + 2.4, LINTEL + 4.0, MOUTH), RUST);
    b.block(vec3(SIDE - 0.5, -3.4, -MOUTH), vec3(SIDE + 3.4, -0.02, MOUTH), DARK);
    b.size = Size::Large;
    for k in 0..18 {
        let z = -MOUTH + 1.5 + k as f32 * 3.0;
        let slant = |x: f32| [vec3(x, -2.6, z - 1.1), vec3(x, -2.6, z - 0.1), vec3(x, -0.8, z + 1.1), vec3(x, -0.8, z + 0.1)];
        b.solid(&[slant(SIDE + 3.38), slant(SIDE + 3.46)], STRIPE);
        b.block(vec3(SIDE + 2.3, LINTEL + 0.5, z - 0.9), vec3(SIDE + 2.5, LINTEL + 0.75, z + 0.9), Paint::lamp(PALE, 9.0));
    }
    for s in [-1.0f32, 1.0] {
        for k in 0..6 {
            let y = 2.0 + k as f32 * 4.0;
            b.block(vec3(SIDE + 2.3, y, s * (MOUTH + 0.6) - 0.13), vec3(SIDE + 2.5, y + 2.2, s * (MOUTH + 0.6) + 0.13), Paint::lamp(WARM, 16.0));
        }
        b.lamps.push(Lamp { pos: vec3(SIDE + 5.0, 12.0, s * (MOUTH + 2.0)), color: Vec3::from(WARM) * 220.0, facing: Vec3::ZERO, shines_on_all: false });
    }
    // Window frame outside.
    let (z0, y0, z1, y1) = (WINDOW[0], WINDOW[1], WINDOW[2], WINDOW[3]);
    for (a, e) in [
        (vec3(SIDE - 0.3, y0 - 1.0, z0 - 1.0), vec3(SIDE + 1.1, y0, z1 + 1.0)),
        (vec3(SIDE - 0.3, y1, z0 - 1.0), vec3(SIDE + 1.1, y1 + 1.0, z1 + 1.0)),
        (vec3(SIDE - 0.3, y0, z0 - 1.0), vec3(SIDE + 1.1, y1, z0)),
        (vec3(SIDE - 0.3, y0, z1), vec3(SIDE + 1.1, y1, z1 + 1.0)),
    ] {
        b.block(a, e, RUST);
    }
    // Pipes and a walk along the side, above mouth and window.
    for (k, y) in [27.9f32, 29.0, 29.8].into_iter().enumerate() {
        b.pipe(&[vec3(SIDE + 0.9, y, -186.0), vec3(SIDE + 0.9, y, 186.0)], [0.5, 0.3, 0.3][k], 8, if k == 1 { CREAM } else { PIPE });
    }
    b.block(vec3(SIDE, 31.2, -186.0), vec3(SIDE + 2.2, 31.45, 186.0), DARK);
    b.size = Size::Small;
    for h in [0.6f32, 1.15] {
        b.beam(vec3(SIDE + 2.1, 31.45 + h, -186.0), vec3(SIDE + 2.1, 31.45 + h, 186.0), 0.07, 0.07, Vec3::Y, PIPE);
    }
    for k in 0..125 {
        let p = vec3(SIDE + 2.1, 31.45, -186.0 + k as f32 * 3.0);
        b.beam(p, p + Vec3::Y * 1.15, 0.07, 0.07, Vec3::X, PIPE);
        if k % 5 == 0 {
            b.beam(p - vec3(0.2, 0.2, 0.0), vec3(SIDE, 29.6, p.z), 0.15, 0.15, Vec3::Z, STEEL);
            b.block(vec3(SIDE, 27.4, p.z - 0.2), vec3(SIDE + 1.5, 30.2, p.z + 0.2), STEEL);
        }
    }
    // Masts and dishes on the far shoulder.
    b.size = Size::Large;
    for (z, h) in [(-150.0f32, 34.0f32), (-120.0, 22.0), (140.0, 28.0)] {
        b.pipe(&[vec3(-46.0, 40.0, z), vec3(-54.0, 40.0 + h, z)], 0.5, 6, STEEL);
        b.tapered(&[(vec3(-54.0, 40.0 + h, z), 0.6), (vec3(-56.0, 42.0 + h, z), 3.6), (vec3(-57.5, 43.5 + h, z), 5.4)], 16, CREAM);
    }
}

/// Covers one field of the skin with raised plates, vents, hatches and boxes. Corners against the clock seen from outside.
fn plating(b: &mut Build, q: [Vec3; 4], dice: &mut Dice, paint: Paint) {
    let (u, v) = (q[1] - q[0], q[3] - q[0]);
    let normal = u.cross(v).normalize();
    let (lu, lv) = (u.length(), v.length());
    let (ud, vd) = (u / lu, v / lv);
    let block = |b: &mut Build, x: f32, y: f32, w: f32, h: f32, low: f32, tall: f32, paint: Paint| {
        let c = ((tall - low) * 0.5).min(0.4).min(w * 0.3).min(h * 0.3);
        let ring = |x: f32, y: f32, w: f32, h: f32, k: f32| {
            [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|(x, y)| q[0] + ud * x + vd * y + normal * k)
        };
        let (foot, edge) = (ring(x, y, w, h, low), ring(x, y, w, h, tall - c));
        let top = ring(x + c, y + c, w - 2.0 * c, h - 2.0 * c, tall);
        b.loft(&[foot.to_vec(), edge.to_vec(), top.to_vec()], false, |_, _| paint);
        b.face(&top, paint);
    };
    // Cut the field in two again and again until the pieces are plates.
    let mut open = vec![[0.0, 0.0, lu, lv]];
    while let Some([x, y, w, h]) = open.pop() {
        let long = w.max(h);
        if long > 4.0 && w * h > dice.between(14.0, 90.0) {
            let t = dice.between(0.28, 0.72);
            if w > h {
                open.extend([[x, y, w * t, h], [x + w * t, y, w * (1.0 - t), h]]);
            } else {
                open.extend([[x, y, w, h * t], [x, y + h * t, w, h * (1.0 - t)]]);
            }
            continue;
        }
        let kind = dice.roll();
        if kind < 0.16 || w < 0.8 || h < 0.8 {
            continue;
        }
        let gap = 0.12;
        let (x, y, w, h) = (x + gap, y + gap, w - 2.0 * gap, h - 2.0 * gap);
        let tall = if kind > 0.86 { dice.between(0.7, 1.9) } else { dice.between(0.12, 0.5) };
        let skin = Paint { skin: Skin::Plates, ..paint };
        let paint = if kind > 0.97 { RUST } else if (0.72..0.80).contains(&kind) { DARK } else if (0.80..0.84).contains(&kind) { CREAM } else { skin };
        b.size = Size::Large;
        block(b, x, y, w, h, -0.05, tall, paint);
        b.size = Size::Small;
        if (0.72..0.80).contains(&kind) && w > 2.0 && h > 1.6 {
            // Slats.
            for k in 0..((h - 0.6) / 0.42) as usize {
                block(b, x + 0.35, y + 0.4 + k as f32 * 0.42, w - 0.7, 0.2, tall - 0.01, tall + 0.14, STEEL);
            }
        } else if kind > 0.86 && w > 2.4 && h > 2.0 {
            for _ in 0..3 {
                let (sx, sy) = (dice.between(0.5, 1.3), dice.between(0.4, 1.1));
                let at = (dice.between(0.3, w - sx - 0.3), dice.between(0.3, h - sy - 0.3));
                block(b, x + at.0, y + at.1, sx, sy, tall - 0.01, tall + dice.between(0.2, 0.7), STEEL);
            }
        } else if kind < 0.30 && w > 1.6 && h > 1.6 {
            // A hatch with a grip on either side.
            let (mx, my) = (x + w * 0.5, y + h * 0.5);
            block(b, mx - 0.6, my - 0.6, 1.2, 1.2, tall - 0.01, tall + 0.08, STEEL);
            for s in [-0.72f32, 0.66] {
                block(b, mx + s, my - 0.35, 0.06, 0.7, tall - 0.01, tall + 0.12, BRASS);
            }
        }
    }
    for _ in 0..(dice.roll() * 2.6) as usize {
        let y = dice.between(0.1, 0.9) * lv;
        b.size = Size::Large;
        let at = |x: f32| q[0] + ud * x + vd * y + normal * 0.75;
        b.pipe(&[at(0.0), at(lu)], dice.between(0.12, 0.32), 6, PIPE);
    }
}

/// The four faces inside a hole in a wall between z = `z0` and z = `z1`.
fn lining(b: &mut Build, x: [f32; 2], top: f32, z: [f32; 2], paint: Paint) {
    let d = Vec3::Z * (z[1] - z[0]);
    let up = Vec3::Y * top;
    b.sheet(vec3(x[0], 0.0, z[0]), up, d, &[], 0.5, paint);
    b.sheet(vec3(x[1], 0.0, z[0]), d, up, &[], 0.5, paint);
    b.sheet(vec3(x[0], top, z[0]), Vec3::X * (x[1] - x[0]), d, &[], 0.5, paint);
    b.sheet(vec3(x[0], 0.0, z[0]), d, Vec3::X * (x[1] - x[0]), &[], 0.5, FLOOR);
}

/// A door's frame with cut corners, standing out from the wall on the side `out` points to along z.
fn door_frame(b: &mut Build, z: f32, out: f32) {
    let (x0, x1, y) = (DOOR[0], DOOR[1], DOOR_TOP);
    let d = out * 0.22;
    b.block(vec3(x0 - 0.42, 0.0, z), vec3(x0, y + 0.42, z + d), FRAME);
    b.block(vec3(x1, 0.0, z), vec3(x1 + 0.42, y + 0.42, z + d), FRAME);
    b.block(vec3(x0, y, z), vec3(x1, y + 0.42, z + d), FRAME);
    for (x, s) in [(x0, 1.0f32), (x1, -1.0)] {
        // Filled corners.
        let p = |a: f32, e: f32, k: f32| vec3(x + s * a, e, z + k);
        let (near, far) = (if out > 0.0 { 0.0 } else { d }, if out > 0.0 { d } else { 0.0 });
        let ring = |k: f32| [p(0.0, y, k), p(0.45, y, k), p(0.0, y - 0.45, k)];
        b.solid(&[ring(near), ring(far)], FRAME);
        // Hinges, bolts, a grab rail.
        for e in [0.5f32, 1.3, 2.1] {
            b.block(vec3(x - s * 0.36, e, z + d), vec3(x - s * 0.10, e + 0.22, z + d * 1.5), STEEL);
        }
        for j in 0..9 {
            let e = 0.15 + j as f32 * 0.3;
            b.block(vec3(x - s * 0.06, e, z + d), vec3(x - s * 0.03, e + 0.03, z + d * 1.08), BRASS);
        }
        let r = x - s * 0.62;
        b.pipe(&[vec3(r, 0.75, z), vec3(r, 0.8, z + out * 0.12), vec3(r, 1.6, z + out * 0.12), vec3(r, 1.65, z)], 0.018, 8, BRASS);
    }
    b.block(vec3((x0 + x1) * 0.5 - 0.35, y + 0.12, z + d), vec3((x0 + x1) * 0.5 + 0.35, y + 0.24, z + d * 1.4), Paint::lamp(WARM, 10.0));
}

/// Hooped floor-to-wall frame seen in rooms: posts, a beam and brackets.
fn portal(b: &mut Build, low: Vec3, high: Vec3, z: f32, wide: f32, deep: f32, paint: Paint) {
    for (x, s) in [(low.x, 1.0f32), (high.x, -1.0)] {
        b.block(vec3(x, low.y, z - wide), vec3(x + s * deep, high.y, z + wide), paint);
        let c = deep * 1.6;
        let ring = |d: f32| [vec3(x + s * deep, high.y - deep, z + d), vec3(x + s * (deep + c), high.y - deep, z + d), vec3(x + s * deep, high.y - deep - c, z + d)];
        b.solid(&[ring(-wide * 0.6), ring(wide * 0.6)], paint);
    }
    b.block(vec3(low.x, high.y - deep, z - wide), vec3(high.x, high.y, z + wide), paint);
}

fn bay(b: &mut Build) {
    let (low, high) = (BAY_LOW, BAY_HIGH);
    b.room = 1;
    b.size = Size::Inside;
    let holes = [(1, [0.0, -MOUTH, LINTEL, MOUTH]), (4, [DOOR[0], 0.0, DOOR[1], DOOR_TOP])];
    b.room(low, high, &holes, 1.5, [WALL, LOWER, FLOOR, CEILING, WALL, WALL]);
    // The mouth is three metres deep.
    let deep = SIDE - high.x;
    b.sheet(vec3(high.x, 0.0, -MOUTH), Vec3::Z * 2.0 * MOUTH, Vec3::X * deep, &[], 1.5, FLOOR);
    b.sheet(vec3(high.x, LINTEL, -MOUTH), Vec3::X * deep, Vec3::Z * 2.0 * MOUTH, &[], 1.5, LOWER);
    b.sheet(vec3(high.x, 0.0, -MOUTH), Vec3::X * deep, Vec3::Y * LINTEL, &[], 1.5, RUST);
    b.sheet(vec3(high.x, 0.0, MOUTH), Vec3::Y * LINTEL, Vec3::X * deep, &[], 1.5, RUST);
    // A sill keeps people in. The lander clears it easily.
    b.block(vec3(SIDE - 1.6, 0.0, -MOUTH), vec3(SIDE - 0.6, 0.9, MOUTH), DARK);
    for k in 0..27 {
        let z = -MOUTH + 0.5 + k as f32 * 2.0;
        let ring = |x: f32| [vec3(x, 0.15, z), vec3(x, 0.15, z + 0.7), vec3(x, 0.78, z + 1.2), vec3(x, 0.78, z + 0.5)];
        b.solid(&[ring(SIDE - 1.63), ring(SIDE - 1.5)], STRIPE);
    }
    // Ribs from the deck to the roof and across it.
    for k in 0..7 {
        let x = low.x + 4.0 + k as f32 * 9.6;
        for s in [-1.0f32, 1.0] {
            let z = s * high.z;
            // Over the door one starts higher.
            let door = s < 0.0 && (x - 45.3).abs() < 2.6;
            let foot = if door { 4.4 } else { 0.0 };
            long(b, vec3(x - 0.6, foot, z), vec3(x + 0.6, high.y, z - s * 1.5), RIB);
            let ring = |d: f32| [vec3(x + d, high.y - 1.8, z - s * 1.5), vec3(x + d, high.y - 1.8, z - s * 7.5), vec3(x + d, high.y - 7.8, z - s * 1.5)];
            b.solid(&[ring(-0.35), ring(0.35)], RIB);
            // A lamp on every other rib, throwing light down the wall.
            if k % 2 == 0 && !door {
                b.block(vec3(x - 0.45, 6.0, z - s * 1.5), vec3(x + 0.45, 6.35, z - s * 2.1), Paint::lamp(WARM, 16.0));
                b.block(vec3(x - 0.6, 6.35, z - s * 1.5), vec3(x + 0.6, 6.5, z - s * 2.3), RIB);
                b.lamps.push(Lamp { pos: vec3(x, 5.8, z - s * 2.4), color: Vec3::from(WARM) * 130.0, facing: vec3(0.0, -0.9, -s * 0.45), shines_on_all: true });
            }
        }
        b.block(vec3(x - 0.5, high.y - 1.8, low.z), vec3(x + 0.5, high.y, high.z), RIB);
        b.beam(vec3(x, high.y - 2.4, low.z + 6.0), vec3(x, high.y - 2.4, high.z - 6.0), 0.5, 0.5, Vec3::Y, RIB);
    }
    // A crane on two rails, that goes to and fro.
    for s in [-1.0f32, 1.0] {
        b.block(vec3(low.x, 19.0, s * 27.2 - 0.4), vec3(high.x, 19.9, s * 27.2 + 0.4), RIB);
    }
    b.mover = Mover::Crane;
    for x in [9.0f32, 12.0] {
        b.block(vec3(x - 0.45, 19.9, -27.6), vec3(x + 0.45, 21.6, 27.6), STRIPE);
    }
    for s in [-1.0f32, 1.0] {
        b.block(vec3(8.2, 19.95, s * 27.2 - 0.6), vec3(12.8, 20.7, s * 27.2 + 0.6), RIB);
    }
    b.mover = Mover::Crab;
    b.block(vec3(8.0, 18.6, -9.0), vec3(13.0, 21.0, -4.6), RIB);
    b.block(vec3(10.2, 18.3, -9.1), vec3(10.8, 18.6, -8.7), Paint::lamp(STRIPE.color, 9.0).beating(Beat::Beacon));
    for z in [-7.6f32, -6.0] {
        b.pipe(&[vec3(10.5, 18.6, z), vec3(10.5, 12.0, z)], 0.05, 6, CABLE);
    }
    b.block(vec3(9.9, 10.9, -7.9), vec3(11.1, 12.0, -5.7), STRIPE);
    b.mover = Mover::Still;
    // Bright strips over the pad.
    for x in [22.0f32, 42.0] {
        for z in [-11.0f32, 11.0] {
            b.block(vec3(x - 3.0, high.y - 3.2, z - 0.35), vec3(x + 3.0, high.y - 2.9, z + 0.35), Paint::lamp(PALE, 9.0));
            b.block(vec3(x - 3.2, high.y - 2.9, z - 0.55), vec3(x + 3.2, high.y - 2.5, z + 0.55), RIB);
            b.lamps.push(Lamp { pos: vec3(x, high.y - 3.4, z), color: Vec3::from(PALE) * 700.0, facing: Vec3::NEG_Y, shines_on_all: true });
        }
    }
    pad(b);
    stores(b);
    bay_walls(b);
    walkway(b);
    cart(b, vec3(20.5, 0.0, 14.5));
    // Pipes along the back wall, and the booth over it.
    for (k, y) in [2.6f32, 3.1, 3.9, 10.5, 11.4].into_iter().enumerate() {
        let r = [0.12, 0.12, 0.28, 0.4, 0.16][k];
        let x = low.x + 0.6;
        b.pipe(&[vec3(x, y, low.z), vec3(x, y, high.z)], r, 10, if k % 2 == 0 { PIPE } else { FRAME });
        for j in 0..14 {
            let z = low.z + 2.0 + j as f32 * 4.3;
            b.block(vec3(low.x, y - r - 0.08, z), vec3(x + 0.1, y + r + 0.08, z + 0.16), RIB);
        }
    }
    b.crate_(vec3(low.x, 13.0, 4.0), vec3(low.x + 7.0, 18.0, 20.0), LOWER);
    b.block(vec3(low.x + 7.0, 14.4, 4.8), vec3(low.x + 7.06, 17.0, 19.2), Paint::lamp(WARM, 2.6));
    for j in 0..7 {
        let z = 4.8 + j as f32 * 2.4;
        b.block(vec3(low.x + 7.0, 14.2, z - 0.08), vec3(low.x + 7.2, 17.2, z + 0.08), RIB);
    }
    b.lamps.push(Lamp { pos: vec3(low.x + 9.0, 15.6, 12.0), color: Vec3::from(WARM) * 70.0, facing: Vec3::X, shines_on_all: false });
    door_frame(b, low.z, 1.0);
    b.lamps.push(Lamp { pos: vec3(45.3, 3.4, low.z + 1.2), color: Vec3::from(WARM) * 26.0, facing: Vec3::ZERO, shines_on_all: true });
}

/// A box cut into pieces along its longest side, so that lamps fade along it.
fn long(b: &mut Build, a: Vec3, e: Vec3, paint: Paint) {
    let (a, e) = (a.min(e), a.max(e));
    let d = e - a;
    let axis = if d.y >= d.x && d.y >= d.z { Vec3::Y } else if d.x >= d.z { Vec3::X } else { Vec3::Z };
    let n = (d.max_element() / 2.6).ceil().max(1.0);
    let step = axis * d.max_element() / n;
    for i in 0..n as usize {
        let from = a + step * i as f32;
        b.block(from, from + d - axis * d.max_element() + step, paint);
    }
}

/// One wall of a room: a corner on the deck, the way along it, and the way out into the room.
#[derive(Clone, Copy)]
struct Wall {
    at: Vec3,
    along: Vec3,
    out: Vec3,
}

impl Wall {
    /// A box on it: metres along, up and out of one corner, then of the other.
    fn put(self, b: &mut Build, from: [f32; 3], to: [f32; 3], paint: Paint) {
        let place = |[u, y, d]: [f32; 3]| self.at + self.along * u + Vec3::Y * y + self.out * d;
        long(b, place(from), place(to), paint);
    }
}

/// What makes the bay's walls more than sheets: a dark, striped foot, beams between the ribs, battens, cables and numbers.
fn bay_walls(b: &mut Build) {
    let (low, high) = (BAY_LOW, BAY_HIGH);
    let back = Wall { at: low, along: Vec3::Z, out: Vec3::X };
    let near = Wall { at: low, along: Vec3::X, out: Vec3::Z };
    let far = Wall { at: low.with_z(high.z), along: Vec3::X, out: Vec3::NEG_Z };
    let dark = Paint { skin: Skin::Panels, ..DARK };
    let shade = Paint::new([0.20, 0.19, 0.165], 0.55, 0.0, Skin::Plain);
    for (wall, length, door) in [(back, high.z - low.z, false), (near, high.x - low.x, true), (far, high.x - low.x, false)] {
        // Left and right of the door.
        let (d0, d1) = (DOOR[0] - low.x - 0.5, DOOR[1] - low.x + 0.5);
        let parts = if door { vec![[0.0, d0], [d1, length]] } else { vec![[0.0, length]] };
        for [u0, u1] in parts {
            wall.put(b, [u0, 0.0, 0.0], [u1, 3.3, 0.14], dark);
            wall.put(b, [u0, 0.0, 0.0], [u1, 0.35, 0.3], RIB);
            wall.put(b, [u0, 3.3, 0.0], [u1, 3.62, 0.17], FRAME);
        }
        // Beams from rib to rib, and battens above and below them.
        for y in [8.0f32, 14.6, 20.2] {
            wall.put(b, [0.0, y, 0.0], [length, y + 0.5, 0.55], RIB);
            wall.put(b, [0.0, y - 0.12, 0.0], [length, y, 0.75], RIB);
        }
        let mut u = 0.8;
        while u < length - 0.4 {
            wall.put(b, [u, 8.5, 0.0], [u + 0.26, 14.5, 0.2], shade);
            wall.put(b, [u, 15.1, 0.0], [u + 0.26, 20.1, 0.2], shade);
            u += 1.2;
        }
        wall.put(b, [0.0, 20.7, 0.0], [length, 26.0, 0.1], dark);
    }
    // A tray of cables along the far side, dropping to a box on every other rib.
    far.put(b, [0.0, 12.5, 1.5], [67.0, 12.6, 2.3], STEEL);
    for (k, r) in [0.11f32, 0.07, 0.07, 0.13].into_iter().enumerate() {
        let (y, z) = (12.6 + r, high.z - 1.62 - 0.17 * k as f32);
        b.pipe(&[vec3(low.x, y, z), vec3(high.x, y, z)], r, 7, [CABLE, FRAME, CABLE, PIPE][k]);
    }
    for k in 0..7 {
        let u = 4.0 + k as f32 * 9.6;
        far.put(b, [u - 0.4, 12.2, 1.5], [u + 0.4, 12.5, 2.4], RIB);
        if k % 2 == 1 {
            far.put(b, [u - 0.35, 1.3, 1.5], [u + 0.35, 2.5, 1.85], FRAME);
            for d in [-0.15f32, 0.0, 0.15] {
                let x = low.x + u + d;
                b.pipe(&[vec3(x, 2.5, high.z - 1.6), vec3(x, 12.5, high.z - 1.6)], 0.045, 6, CABLE);
            }
        }
    }
    // The bay's number, stencilled: large on the back wall, small beside the way on.
    number(b, back, [40.6, 4.5], 3.2, 0.03, FRAME);
    number(b, near, [54.6, 4.4], 2.5, 0.03, FRAME);
    // A painted lane from the ring to the door.
    for k in 0..7 {
        let t = |k: f32| vec3(38.6, 0.012, -9.0).lerp(vec3(45.3, 0.012, -28.6), k / 7.0);
        let (p, q) = (t(k as f32), t(k as f32 + 0.62));
        let side = (q - p).cross(Vec3::Y).normalize() * 0.16;
        b.face(&[p - side, p + side, q + side, q - side], STRIPE);
    }
}

/// 07 in stencil letters, `tall` metres high, from its lower left corner as `along` runs. `off` is how far the paint stands out.
fn number(b: &mut Build, wall: Wall, at: [f32; 2], tall: f32, off: f32, paint: Paint) {
    let (w, t) = (tall * 0.56, tall * 0.17);
    // A room is seen from inside, where some walls run right to left.
    let flip = wall.along.cross(Vec3::Y).dot(wall.out) < 0.0;
    let bar = |b: &mut Build, x0: f32, y0: f32, x1: f32, y1: f32| {
        let whole = tall * 1.32;
        let (x0, x1) = if flip { (whole - x0, whole - x1) } else { (x0, x1) };
        wall.put(b, [at[0] + x0, at[1] + y0, 0.0], [at[0] + x1, at[1] + y1, off + 0.02], paint);
    };
    let gap = tall * 0.035;
    // 0, with the two bridges that keep a stencil in one piece.
    for (y0, y1) in [(0.0, tall * 0.5 - gap), (tall * 0.5 + gap, tall)] {
        bar(b, 0.0, y0, t, y1);
        bar(b, w - t, y0, w, y1);
    }
    bar(b, t + gap, 0.0, w - t - gap, t);
    bar(b, t + gap, tall - t, w - t - gap, tall);
    // 7.
    let x = w + tall * 0.2;
    bar(b, x, tall - t, x + w - t - gap, tall);
    bar(b, x + w - t, 0.0, x + w, tall);
}

/// A gallery halfway up two walls, with a rail and a doorway where somebody has left the light on.
fn walkway(b: &mut Build) {
    let (low, high) = (BAY_LOW, BAY_HIGH);
    let (y, wide) = (8.5f32, 3.0f32);
    let near = [vec3(low.x, y - 0.25, low.z), vec3(high.x, y, low.z + wide)];
    let back = [vec3(low.x, y - 0.25, low.z + wide), vec3(low.x + wide, y, 1.0)];
    for [a, e] in [near, back] {
        long(b, a, e, Paint { skin: Skin::Plain, ..DARK });
        b.wall(a, e.with_y(y + 1.2));
    }
    let edge = [vec3(high.x, y, low.z + wide), vec3(low.x + wide, y, low.z + wide), vec3(low.x + wide, y, 1.0), vec3(low.x, y, 1.0)];
    for w in edge.windows(2) {
        let (p, q) = (w[0], w[1]);
        for (h, t) in [(0.55f32, 0.05f32), (1.1, 0.08)] {
            b.beam(p + Vec3::Y * h, q + Vec3::Y * h, t, t, Vec3::Y, FRAME);
        }
        let toe = Vec3::splat(0.05);
        long(b, p.min(q) - toe.with_y(0.25), p.max(q) + toe.with_y(0.12), STRIPE);
        let n = (p.distance(q) / 2.4).round().max(1.0);
        for k in 0..=n as usize {
            let m = p.lerp(q, k as f32 / n);
            b.beam(m, m + Vec3::Y * 1.1, 0.07, 0.07, Vec3::Z, FRAME);
        }
    }
    // Brackets underneath.
    for k in 0..14 {
        let x = low.x + 1.6 + k as f32 * 4.8;
        b.beam(vec3(x, y - 0.3, low.z + wide - 0.2), vec3(x, y - 2.6, low.z + 0.1), 0.18, 0.18, Vec3::X, RIB);
    }
    // The doorway, on the back wall.
    let (z0, z1, top) = (-15.4f32, -13.0f32, y + 2.5);
    let x = low.x;
    b.block(vec3(x, y, z0), vec3(x + 0.26, top, z1), Paint::lamp([1.0, 0.70, 0.40], 3.4));
    for (a, e) in [([z0 - 0.4, y], [z0, top + 0.4]), ([z1, y], [z1 + 0.4, top + 0.4]), ([z0, top], [z1, top + 0.4])] {
        b.block(vec3(x, a[1], a[0]), vec3(x + 0.6, e[1], e[0]), FRAME);
    }
    // A jacket on a hook, dark against the light.
    b.block(vec3(x + 0.26, y + 0.9, z0 + 0.25), vec3(x + 0.42, y + 1.9, z0 + 0.75), CLOTH);
    b.lamps.push(Lamp { pos: vec3(x + 1.2, y + 1.6, -14.2), color: Vec3::from(WARM) * 55.0, facing: vec3(1.0, -0.1, 0.0), shines_on_all: false });
    // The ladder up to it.
    let (z, x) = (-6.0f32, low.x + wide + 0.25);
    for s in [-0.28f32, 0.28] {
        b.beam(vec3(x, 0.0, z + s), vec3(x, y + 1.1, z + s), 0.07, 0.07, Vec3::X, FRAME);
    }
    for k in 1..28 {
        let h = k as f32 * 0.31;
        b.beam(vec3(x, h, z - 0.28), vec3(x, h, z + 0.28), 0.045, 0.045, Vec3::Y, FRAME);
    }
    b.wall(vec3(x - 0.2, 0.0, z - 0.4), vec3(x + 0.2, y, z + 0.4));
}

/// A low cart with a load, left beside the ring.
fn cart(b: &mut Build, m: Vec3) {
    let at = |x: f32, y: f32, z: f32| m + vec3(x, y, z);
    b.block(at(-1.7, 0.42, -0.95), at(1.7, 0.60, 0.95), STRIPE);
    b.block(at(-1.6, 0.30, -0.8), at(1.6, 0.42, 0.8), RIB);
    for (x, z) in [(-1.15f32, -0.98f32), (1.15, -0.98), (-1.15, 0.76), (1.15, 0.76)] {
        b.tapered(&[(at(x, 0.28, z), 0.28), (at(x, 0.28, z + 0.22), 0.28)], 16, CABLE);
        b.tapered(&[(at(x, 0.28, z - 0.02), 0.12), (at(x, 0.28, z + 0.24), 0.12)], 10, STEEL);
    }
    b.pipe(&[at(-1.7, 0.5, 0.35), at(-2.05, 1.1, 0.35), at(-2.05, 1.1, -0.35), at(-1.7, 0.5, -0.35)], 0.03, 8, STEEL);
    b.block(at(-1.3, 0.6, -0.75), at(-0.1, 1.45, 0.7), Paint { skin: Skin::Panels, ..RUST });
    b.block(at(-1.33, 0.95, -0.78), at(-0.07, 1.03, 0.73), RIB);
    b.block(at(0.1, 0.6, -0.6), at(1.4, 1.1, 0.4), Paint { skin: Skin::Plain, ..CREAM });
    b.tapered(&[(at(0.45, 1.1, -0.1), 0.2), (at(0.45, 1.6, -0.1), 0.2), (at(0.45, 1.68, -0.1), 0.1)], 14, BRASS);
    b.wall(at(-1.8, 0.0, -1.0), at(1.8, 1.5, 1.0));
}

/// Where the lander sets down: a ring painted on the deck, with lamps let into it.
fn pad(b: &mut Build) {
    let m = vec3(PAD[0] as f32, 0.0, PAD[1] as f32);
    let arc = |r0: f32, r1: f32, a0: f32, a1: f32, y: f32| {
        let p = |r: f32, a: f32| m + vec3(a.cos() * r, y, a.sin() * r);
        [p(r0, a1), p(r1, a1), p(r1, a0), p(r0, a0)]
    };
    let n = 48;
    for i in 0..n {
        let (a, e) = (i as f32 / n as f32 * TAU, (i + 1) as f32 / n as f32 * TAU);
        b.face(&arc(8.6, 9.3, a, e, 0.012), Paint { skin: Skin::Plain, ..CREAM });
        if i % 2 == 0 {
            b.face(&arc(9.6, 10.6, a, e, 0.012), STRIPE);
        }
        if i % 6 == 0 {
            let p = m + vec3(a.cos() * 8.0, 0.0, a.sin() * 8.0);
            b.block(p - vec3(0.14, 0.0, 0.14), p + vec3(0.14, 0.05, 0.14), Paint::lamp(PALE, 20.0));
        }
    }
    for i in 0..4 {
        let a = i as f32 * PI * 0.5;
        b.face(&arc(3.0, 7.2, a - 0.05, a + 0.05, 0.012), Paint { skin: Skin::Plain, ..CREAM });
    }
}

/// Crates, tanks and tools along the sides.
fn stores(b: &mut Build) {
    let mut dice = Dice(21);
    let paints = [RUST, CREAM, LOWER, CREAM, RUST];
    let stack = |b: &mut Build, x: f32, z: f32, s: [f32; 3], paint: Paint| {
        let (w, h, d) = (s[0], s[1], s[2]);
        let (a, e) = (vec3(x, 0.12, z), vec3(x + w, h, z + d));
        b.crate_(a, e, Paint { skin: Skin::Panels, ..paint });
        // Skids, corner posts and straps.
        for k in 0..2 {
            let z = z + 0.2 + k as f32 * (d - 0.6);
            b.block(vec3(x + 0.05, 0.0, z), vec3(x + w - 0.05, 0.12, z + 0.2), RIB);
        }
        for (px, pz) in [(x, z), (x + w, z), (x, z + d), (x + w, z + d)] {
            b.block(vec3(px - 0.07, 0.1, pz - 0.07), vec3(px + 0.07, h + 0.04, pz + 0.07), RIB);
        }
        for k in 1..3 {
            let x = x + w * k as f32 / 3.0;
            b.block(vec3(x - 0.05, 0.12, z - 0.03), vec3(x + 0.05, h + 0.03, z + d + 0.03), RIB);
        }
    };
    for k in 0..9 {
        let x = -4.0 + k as f32 * 3.4 + dice.between(0.0, 0.5);
        let h = dice.between(1.4, 2.6);
        stack(b, x, 24.6 + dice.between(-0.3, 0.3), [2.8, h, 2.4], paints[k % 5]);
        if k % 3 != 1 {
            let (a, e) = (vec3(x + 0.3, h + 0.03, 24.9), vec3(x + 2.4, h + 1.3, 26.6));
            b.crate_(a, e, Paint { skin: Skin::Panels, ..paints[(k + 2) % 5] });
        }
    }
    for k in 0..3 {
        stack(b, 52.0, 14.0 + k as f32 * 3.6, [3.0, 1.9, 3.0], paints[k + 1]);
    }
    // Standing tanks near the back.
    for k in 0..4 {
        let m = vec3(-2.6, 0.0, -26.0 + k as f32 * 3.4);
        b.tapered(&[(0.25, 0.9), (0.5, 1.25), (4.6, 1.25), (5.1, 0.95), (5.35, 0.4)].map(|(y, r)| (m + Vec3::Y * y, r)), 24, Paint { skin: Skin::Plain, ..CREAM });
        for y in [1.2f32, 3.8] {
            b.tapered(&[(m + Vec3::Y * y, 1.3), (m + Vec3::Y * (y + 0.18), 1.3)], 24, FRAME);
        }
        b.pipe(&[m + Vec3::Y * 5.3, m + Vec3::Y * 6.2, m + vec3(-2.4, 6.6, 0.0), m + vec3(-2.8, 10.5, 0.0)], 0.12, 8, PIPE);
        b.wall(m - vec3(1.3, 0.0, 1.3), m + vec3(1.3, 5.3, 1.3));
    }
    // A work bench with a lamp by the way to the door.
    b.crate_(vec3(30.0, 0.0, -29.4), vec3(36.0, 0.95, -28.2), LOWER);
    b.block(vec3(29.9, 0.95, -29.5), vec3(36.1, 1.03, -28.1), STEEL);
    b.block(vec3(30.2, 1.6, -29.95), vec3(35.8, 2.9, -29.85), RIB);
    for k in 0..12 {
        let x = 30.5 + k as f32 * 0.45;
        let h = 0.3 + 0.5 * dice.roll();
        b.block(vec3(x, 2.7 - h, -29.86), vec3(x + 0.07, 2.7, -29.78), if k % 4 == 0 { FRAME } else { STEEL });
    }
    b.block(vec3(32.0, 3.1, -29.6), vec3(34.0, 3.18, -29.3), Paint::lamp(PALE, 12.0));
    b.lamps.push(Lamp { pos: vec3(33.0, 2.95, -29.0), color: Vec3::from(PALE) * 14.0, facing: vec3(0.0, -0.95, 0.3), shines_on_all: false });
}

fn hall(b: &mut Build) {
    let (low, high) = (HALL_LOW, HALL_HIGH);
    b.room = 2;
    lining(b, DOOR, DOOR_TOP, [high.z, BAY_LOW.z], RIB);
    lining(b, DOOR, DOOR_TOP, [GALLERY_HIGH.z, low.z], RIB);
    let door = [DOOR[0], 0.0, DOOR[1], DOOR_TOP];
    let hole = |i: usize| [0.0, LINE_DOORS[i][0], DOOR_TOP, LINE_DOORS[i][1]];
    b.room(low, high, &[(4, door), (5, door), (0, hole(0)), (1, hole(1))], 0.6, [WALL, WALL, FLOOR, CEILING, LOWER, LOWER]);
    // Padded lower walls.
    for (x, s, [z0, z1]) in [(low.x, 1.0f32, LINE_DOORS[0]), (high.x, -1.0, LINE_DOORS[1])] {
        let mut z = low.z + 0.5;
        while z < high.z - 1.5 {
            if z + 3.3 > z0 && z < z1 {
                z += 3.8;
                continue;
            }
            b.block(vec3(x, 0.32, z + 0.35), vec3(x + s * 0.09, 1.02, z + 3.2), CLOTH);
            for k in 0..3 {
                b.block(vec3(x + s * 0.085, 0.36, z + 0.55 + k as f32 * 0.95), vec3(x + s * 0.13, 0.98, z + 1.25 + k as f32 * 0.95), CLOTH);
            }
            z += 3.8;
        }
        // In two pieces, because the lift or the car opens there.
        for [from, to] in &[[low.z, z0 - 0.35], [z1 + 0.35, high.z]] {
            b.pipe(&[vec3(x + s * 0.16, 1.12, from + 0.3), vec3(x + s * 0.16, 1.12, to - 0.3)], 0.022, 8, BRASS);
            b.wall(vec3(x, 0.0, *from), vec3(x + s * 0.1, 3.0, *to));
        }
        // Pipes under the ceiling, not the same on both sides.
        for (k, r) in [0.09f32, 0.05, 0.05].into_iter().enumerate() {
            let p = vec3(x + s * (0.16 + 0.17 * k as f32), high.y - 0.16, 0.0);
            if s > 0.0 || k < 2 {
                b.pipe(&[p.with_z(low.z), p.with_z(high.z)], r, 8, [PIPE, FRAME, BRASS][k]);
            }
        }
    }
    // Frames every 3.8 m, each with a low lamp on alternating sides.
    for k in 0..8 {
        let z = low.z + 1.9 + k as f32 * 3.8;
        portal(b, low, high, z, 0.17, 0.30, RIB);
        for (x, s) in [(low.x + 0.3, 1.0f32), (high.x - 0.3, -1.0)] {
            for e in [0.4f32, 1.3, 2.2] {
                b.block(vec3(x, e, z - 0.02), vec3(x + s * 0.012, e + 0.04, z + 0.02), BRASS);
            }
        }
        let s = if k % 2 == 0 { 1.0f32 } else { -1.0 };
        let x = if s > 0.0 { low.x + 0.3 } else { high.x - 0.3 };
        // One will not last. Its light moves, so it is not worked out beforehand like the rest.
        let failing = FAILING.distance(vec3(x + s * 0.3, 1.9, z)) < 0.1;
        let beat = if failing { Beat::Failing } else { Beat::Steady };
        b.block(vec3(x, 1.72, z - 0.06), vec3(x + s * 0.05, 2.12, z + 0.06), Paint::lamp(WARM, 11.0).beating(beat));
        if !failing {
            b.lamps.push(Lamp { pos: vec3(x + s * 0.3, 1.9, z), color: Vec3::from(WARM) * 17.0, facing: Vec3::ZERO, shines_on_all: true });
        }
    }
    // A locker, a fuse box, a fold-down seat.
    b.block(vec3(low.x, 1.3, -40.2), vec3(low.x + 0.22, 2.1, -39.2), FRAME);
    b.block(vec3(low.x + 0.22, 1.5, -40.0), vec3(low.x + 0.235, 1.62, -39.8), Paint::lamp([0.25, 1.0, 0.5], 5.0));
    b.block(vec3(high.x - 0.16, 1.25, -55.0), vec3(high.x, 2.3, -53.4), LOWER);
    for k in 0..4 {
        b.block(vec3(high.x - 0.175, 1.4 + k as f32 * 0.2, -54.8), vec3(high.x - 0.155, 1.5 + k as f32 * 0.2, -53.6), STEEL);
    }
}

fn gallery(b: &mut Build) {
    let (low, high) = (GALLERY_LOW, GALLERY_HIGH);
    b.room = 3;
    let w = WINDOW;
    let holes = [(1, [w[1], w[0], w[3], w[2]]), (5, [DOOR[0], 0.0, DOOR[1], DOOR_TOP])];
    b.room(low, high, &holes, 0.8, [WALL, LOWER, FLOOR, CEILING, WALL, WALL]);
    door_frame(b, high.z, -1.0);
    // The window is two metres deep.
    let deep = Vec3::X * (SIDE - high.x);
    let (up, along) = (Vec3::Y * (w[3] - w[1]), Vec3::Z * (w[2] - w[0]));
    b.sheet(vec3(high.x, w[1], w[0]), along, deep, &[], 0.7, WALL);
    b.sheet(vec3(high.x, w[3], w[0]), deep, along, &[], 0.7, LOWER);
    b.sheet(vec3(high.x, w[1], w[0]), deep, up, &[], 0.7, WALL);
    b.sheet(vec3(high.x, w[1], w[2]), up, deep, &[], 0.7, WALL);
    // Slender bars. The middle field is widest, for the view.
    let x = SIDE - 0.9;
    for z in [-81.0f32, -78.6, -71.9, -69.5] {
        b.block(vec3(x - 0.28, w[1], z - 0.09), vec3(x + 0.28, w[3], z + 0.09), RIB);
        b.block(vec3(x - 0.31, w[1], z - 0.03), vec3(x - 0.27, w[3], z + 0.03), BRASS);
    }
    b.block(vec3(x - 0.2, 10.6, w[0]), vec3(x + 0.2, 10.76, w[2]), RIB);
    // Rail in front of it.
    for y in [0.55f32, 1.05] {
        b.pipe(&[vec3(high.x - 0.55, y, w[0]), vec3(high.x - 0.55, y, w[2])], if y > 1.0 { 0.032 } else { 0.018 }, 10, BRASS);
    }
    for k in 0..9 {
        let z = w[0] + (w[2] - w[0]) * k as f32 / 8.0;
        b.pipe(&[vec3(high.x - 0.55, 0.0, z), vec3(high.x - 0.55, 1.05, z)], 0.024, 8, BRASS);
        b.block(vec3(high.x - 0.65, 0.0, z - 0.1), vec3(high.x - 0.45, 0.03, z + 0.1), RIB);
    }
    // Tall ribs and roof beams.
    for k in 0..5 {
        let z = low.z + 1.2 + k as f32 * 5.25;
        b.block(vec3(low.x, 0.0, z - 0.3), vec3(low.x + 0.7, high.y, z + 0.3), RIB);
        b.block(vec3(low.x, high.y - 0.8, z - 0.3), vec3(high.x, high.y, z + 0.3), RIB);
        let ring = |d: f32| [vec3(low.x + 0.7, high.y - 0.8, z + d), vec3(low.x + 4.2, high.y - 0.8, z + d), vec3(low.x + 0.7, high.y - 4.3, z + d)];
        b.solid(&[ring(-0.16), ring(0.16)], RIB);
        b.block(vec3(low.x + 0.7, 2.7, z - 0.12), vec3(low.x + 0.82, 3.3, z + 0.12), Paint::lamp(WARM, 9.0));
        b.lamps.push(Lamp { pos: vec3(low.x + 1.4, 3.0, z), color: Vec3::from(WARM) * 16.0, facing: Vec3::ZERO, shines_on_all: false });
    }
    // Two long benches facing the planet.
    for (z0, z1) in [(-84.0f32, -78.5f32), (-73.5, -68.0)] {
        let x = 50.6;
        b.crate_(vec3(x, 0.0, z0 + 0.4), vec3(x + 0.5, 0.36, z1 - 0.4), RIB);
        b.block(vec3(x - 0.15, 0.36, z0), vec3(x + 0.65, 0.5, z1), CLOTH);
        b.block(vec3(x - 0.17, 0.33, z0 - 0.02), vec3(x + 0.67, 0.37, z1 + 0.02), BRASS);
        b.seat(vec3(x - 0.15, 0.0, z0), vec3(x + 0.65, 0.7, z1));
    }
    b.crate_(vec3(42.3, 0.0, -83.6), vec3(42.8, 0.36, -78.9), RIB);
    b.block(vec3(42.15, 0.36, -84.0), vec3(42.95, 0.5, -78.5), CLOTH);
    b.block(vec3(42.13, 0.33, -84.02), vec3(42.97, 0.37, -78.48), BRASS);
    b.seat(vec3(42.15, 0.0, -84.0), vec3(42.95, 0.7, -78.5));
    gallery_walls(b);
    telescope(b, vec3(58.6, 0.0, -73.2), vec3(0.98, -0.19, -0.06));
    left_behind(b);
    // Beds of the valley's own soil against the inner wall, for later.
    for (z0, z1) in [(-84.5f32, -76.5f32), (-73.0, -66.5)] {
        b.crate_(vec3(low.x + 0.9, 0.0, z0), vec3(low.x + 2.3, 0.7, z1), FRAME);
        b.block(vec3(low.x + 1.0, 0.66, z0 + 0.1), vec3(low.x + 2.2, 0.72, z1 - 0.1), Paint::new([0.035, 0.024, 0.016], 0.95, 0.0, Skin::Plain));
        plants(b, vec3(low.x + 1.6, 0.7, 0.0), z0 + 0.4, z1 - 0.4);
    }
}

/// Quiet walls: green panelling with a brass line on top, slim posts at even steps, and three long banners.
fn gallery_walls(b: &mut Build) {
    let (low, high) = (GALLERY_LOW, GALLERY_HIGH);
    let green = Paint::new([0.040, 0.075, 0.062], 0.42, 0.0, Skin::Plain);
    let post = Paint::new([0.085, 0.080, 0.070], 0.40, 0.0, Skin::Plain);
    let inner = Wall { at: low, along: Vec3::Z, out: Vec3::X };
    let bow = Wall { at: low, along: Vec3::X, out: Vec3::Z };
    let stern = Wall { at: low.with_z(high.z), along: Vec3::X, out: Vec3::NEG_Z };
    let (d0, d1) = (DOOR[0] - low.x - 0.45, DOOR[1] - low.x + 0.45);
    let x = high.x - low.x;
    for (wall, u0, u1) in [(inner, 0.0, high.z - low.z), (bow, 0.0, x), (stern, 0.0, d0), (stern, d1, x)] {
        let n = ((u1 - u0) / 1.3).round().max(1.0);
        let step = (u1 - u0) / n;
        for k in 0..n as usize {
            let u = u0 + k as f32 * step;
            wall.put(b, [u + 0.05, 0.22, 0.0], [u + step - 0.05, 2.75, 0.10], green);
        }
        wall.put(b, [u0, 0.0, 0.0], [u1, 0.2, 0.16], RIB);
        wall.put(b, [u0, 2.80, 0.0], [u1, 2.88, 0.15], BRASS);
    }
    for wall in [bow, stern] {
        for k in 0..6 {
            let u = 1.9 + k as f32 * 4.44;
            // None through the door.
            let foot = if wall.out.z < 0.0 && u > d0 - 0.4 && u < d1 + 0.4 { 3.4 } else { 0.0 };
            wall.put(b, [u - 0.2, foot, 0.0], [u + 0.2, high.y - 0.8, 0.42], post);
            wall.put(b, [u - 0.045, foot.max(2.9), 0.42], [u + 0.045, high.y - 0.8, 0.45], BRASS);
        }
        wall.put(b, [0.0, 11.9, 0.0], [x, 12.25, 0.3], post);
    }
    for k in 0..3 {
        let u = 4.12 + k as f32 * 8.88;
        let (a, e) = (u - 1.0, u + 1.0);
        if e > x {
            continue;
        }
        bow.put(b, [a, 4.2, 0.12], [e, 11.5, 0.17], CLOTH);
        bow.put(b, [a, 5.0, 0.165], [e, 5.25, 0.185], BRASS);
        for y in [4.1f32, 11.45] {
            bow.put(b, [a - 0.1, y, 0.1], [e + 0.1, y + 0.1, 0.22], BRASS);
        }
    }
}

/// Fern-like tufts.
fn plants(b: &mut Build, at: Vec3, z0: f32, z1: f32) {
    let mut dice = Dice(z0.to_bits());
    let mut z = z0;
    while z < z1 {
        let m = at.with_z(z) + vec3(dice.between(-0.35, 0.35), 0.0, 0.0);
        let tall = dice.between(0.5, 1.7);
        for _ in 0..11 {
            let a = dice.between(0.0, TAU);
            let out = vec3(a.cos(), 0.0, a.sin());
            let side = out.cross(Vec3::Y) * dice.between(0.03, 0.07);
            let lean = dice.between(0.25, 0.75) * tall;
            let green = Paint::new([dice.between(0.05, 0.10), dice.between(0.16, 0.30), 0.045], 0.45, 0.0, Skin::Plain);
            let p = |t: f32| m + out * lean * t * t + Vec3::Y * tall * (t - 0.42 * t * t * t);
            for k in 0..4 {
                let (t, u) = (k as f32 / 4.0, (k + 1) as f32 / 4.0);
                let w = |t: f32| side * (4.0 * t * (1.0 - t) + 0.25 * (1.0 - t));
                let leaf = [p(t) - w(t), p(t) + w(t), p(u) + w(u), p(u) - w(u)];
                b.face(&leaf, green);
                b.face(&[leaf[3], leaf[2], leaf[1], leaf[0]], green);
            }
        }
        z += dice.between(0.35, 0.7);
    }
}

/// Somebody has been looking at the coast.
fn telescope(b: &mut Build, at: Vec3, way: Vec3) {
    let hub = at + Vec3::Y * 1.32;
    for k in 0..3 {
        let a = k as f32 * TAU / 3.0 + 0.5;
        b.pipe(&[at + vec3(a.cos() * 0.5, 0.0, a.sin() * 0.5), hub - Vec3::Y * 0.12], 0.022, 8, RIB);
    }
    b.tapered(&[(hub - Vec3::Y * 0.16, 0.06), (hub, 0.075), (hub + Vec3::Y * 0.05, 0.04)], 12, BRASS);
    let way = way.normalize();
    let m = hub + Vec3::Y * 0.11;
    b.tapered(
        &[(-0.55, 0.026), (-0.45, 0.034), (-0.44, 0.045), (0.0, 0.048), (0.02, 0.062), (0.55, 0.068), (0.56, 0.078), (0.68, 0.078)].map(|(t, r)| (m + way * t, r)),
        18,
        BRASS,
    );
    b.wall(at - vec3(0.3, 0.0, 0.3), at + vec3(0.3, 1.5, 0.3));
}

/// Boxes for everything big, and for the walls of the rooms.
fn solids(b: &mut Build) {
    let deck = |low: Vec3, high: Vec3| Deck { low: [low.x as f64, low.z as f64], high: [high.x as f64, high.z as f64], height: 0.0 };
    b.decks.push(deck(BAY_LOW, BAY_HIGH.with_x(SIDE + 3.0)));
    b.decks.push(deck(vec3(DOOR[0], 0.0, HALL_HIGH.z - 0.1), vec3(DOOR[1], 0.0, BAY_LOW.z + 0.1)));
    b.decks.push(deck(HALL_LOW, HALL_HIGH));
    b.decks.push(deck(vec3(DOOR[0], 0.0, GALLERY_HIGH.z - 0.1), vec3(DOOR[1], 0.0, HALL_LOW.z + 0.1)));
    b.decks.push(deck(GALLERY_LOW, GALLERY_HIGH));
    b.decks.push(deck(SHAFTS[0][0], SHAFTS[0][1].with_x(HALL_LOW.x + 0.1)));
    b.decks.push(deck(SHAFTS[1][0].with_x(HALL_HIGH.x - 0.1), SHAFTS[1][1]));

    let top = LINE - TALL - 1.0;
    // The lander's ball dips under the deck when it stands, so what carries the deck starts a little lower.
    let under = -0.7;
    let mut wall = |a: [f32; 3], e: [f32; 3]| b.wall(Vec3::from(a), Vec3::from(e));
    // Lattice, and the house before, behind, under and over the rooms.
    wall([-16.0, top, -REACH], [16.0, LINE + 13.0, REACH]);
    wall([-60.0, -66.0, -236.0], [SIDE, top, GALLERY_LOW.z]);
    wall([-60.0, -66.0, BAY_HIGH.z], [SIDE, top, 224.0]);
    wall([-60.0, -66.0, GALLERY_LOW.z], [SIDE, under, BAY_HIGH.z]);
    wall([-60.0, under, BAY_LOW.z], [BAY_LOW.x, top, BAY_HIGH.z]);
    wall([BAY_LOW.x, BAY_HIGH.y, BAY_LOW.z], [SIDE, top, BAY_HIGH.z]);
    // Mouth.
    for s in [-1.0f32, 1.0] {
        wall([BAY_HIGH.x, under, s * MOUTH], [SIDE + 2.4, top, s * BAY_HIGH.z]);
    }
    wall([BAY_HIGH.x, LINTEL, -MOUTH], [SIDE + 2.4, top, MOUTH]);
    wall([SIDE - 1.6, under, -MOUTH], [SIDE - 0.6, 0.9, MOUTH]);
    // Between bay and gallery, on both sides of the hall and over it.
    wall([-60.0, under, GALLERY_LOW.z], [GALLERY_LOW.x, top, BAY_LOW.z]);
    let ([s, e], [z0, z1]) = (SHAFTS[0], LINE_DOORS[0]);
    wall([GALLERY_LOW.x, under, HALL_LOW.z], [HALL_LOW.x, top, s.z]);
    wall([GALLERY_LOW.x, under, e.z], [HALL_LOW.x, top, HALL_HIGH.z]);
    wall([GALLERY_LOW.x, under, s.z], [s.x, top, e.z]);
    wall([e.x, DOOR_TOP, s.z], [HALL_LOW.x, top, e.z]);
    wall([e.x, under, s.z], [HALL_LOW.x, top, z0]);
    wall([e.x, under, z1], [HALL_LOW.x, top, e.z]);
    let ([s, e], [z0, z1]) = (SHAFTS[1], LINE_DOORS[1]);
    wall([HALL_HIGH.x, under, HALL_LOW.z], [SIDE, top, s.z]);
    wall([HALL_HIGH.x, under, e.z], [SIDE, top, HALL_HIGH.z]);
    wall([e.x, under, s.z], [SIDE, top, e.z]);
    wall([HALL_HIGH.x, DOOR_TOP, s.z], [s.x, top, e.z]);
    wall([HALL_HIGH.x, under, s.z], [s.x, top, z0]);
    wall([HALL_HIGH.x, under, z1], [s.x, top, e.z]);
    wall([HALL_LOW.x, HALL_HIGH.y, HALL_LOW.z], [HALL_HIGH.x, top, HALL_HIGH.z]);
    for (z0, z1) in [(HALL_HIGH.z, BAY_LOW.z), (GALLERY_HIGH.z, HALL_LOW.z)] {
        wall([-6.0, under, z0], [DOOR[0], top, z1]);
        wall([DOOR[1], under, z0], [SIDE, top, z1]);
        wall([DOOR[0], DOOR_TOP, z0], [DOOR[1], top, z1]);
    }
    // Gallery: over it, and its window side. The glass stops people, not light.
    wall([GALLERY_LOW.x, GALLERY_HIGH.y, GALLERY_LOW.z], [SIDE, top, GALLERY_HIGH.z]);
    let w = WINDOW;
    wall([GALLERY_HIGH.x, under, GALLERY_LOW.z], [SIDE, w[1], GALLERY_HIGH.z]);
    wall([GALLERY_HIGH.x, w[3], GALLERY_LOW.z], [SIDE, top, GALLERY_HIGH.z]);
    wall([GALLERY_HIGH.x, under, GALLERY_LOW.z], [SIDE, top, w[0]]);
    wall([GALLERY_HIGH.x, under, w[2]], [SIDE, top, GALLERY_HIGH.z]);
    // Towers, in steps because they lean in.
    for z in [-TOWER, TOWER] {
        for s in [-1.0f32, 1.0] {
            for k in 0..8 {
                let (h0, h1) = (-52.0 + k as f32 * 40.0, -12.0 + k as f32 * 40.0);
                let (x0, x1) = (spread(h1) - 8.0, spread(h0) + 10.0);
                let k = stature(z);
                let deep = 13.0 - 4.5 * (h0 + 44.0) / 304.0;
                wall([s * x0, LINE + h0 * k, z - deep], [s * x1, LINE + h1 * k, z + deep]);
            }
        }
        for h in [-22.0f32, 58.0, 128.0, 196.0, 250.0] {
            let y = LINE + h * stature(z);
            wall([-34.0, y - 6.0, z - 8.0], [34.0, y + 7.0, z + 8.0]);
        }
    }
}

/// A mug with something dark in it, its handle on the side `grip` points to.
fn mug(b: &mut Build, m: Vec3, grip: Vec3) {
    let enamel = Paint::new([0.55, 0.51, 0.42], 0.25, 0.0, Skin::Plain);
    b.tapered(&[(m, 0.042), (m + Vec3::Y * 0.006, 0.046), (m + Vec3::Y * 0.1, 0.048)], 18, enamel);
    b.tapered(&[(m + Vec3::Y * 0.1, 0.0485), (m + Vec3::Y * 0.104, 0.0485)], 18, FRAME);
    b.tapered(&[(m + Vec3::Y * 0.104, 0.043), (m + Vec3::Y * 0.1045, 0.043)], 18, Paint::new([0.020, 0.010, 0.005], 0.12, 0.0, Skin::Plain));
    let handle: Vec<Vec3> = (0..=8).map(|i| i as f32 / 8.0 * PI).map(|a| m + Vec3::Y * (0.052 + a.cos() * 0.032) + grip * (0.046 + a.sin() * 0.034)).collect();
    b.pipe(&handle, 0.007, 7, enamel);
}

/// Whoever sat here will be back: a mug at the end of the bench, and a jacket thrown over it.
fn left_behind(b: &mut Build) {
    let seat = 0.5;
    mug(b, vec3(51.0, seat, -73.18), Vec3::Z);

    // Cloth: from the back of the seat over its front edge, in soft folds.
    let cloth = Paint::new([0.10, 0.17, 0.24], 0.9, 0.0, Skin::Plain);
    let lining = Paint::new([0.40, 0.24, 0.075], 0.85, 0.0, Skin::Plain);
    let (nu, nv) = (18usize, 16usize);
    let at = |i: usize, k: usize| {
        let (u, v) = (i as f32 / nu as f32, k as f32 / nv as f32);
        // Metres along the cloth, across the bench.
        let run = v * 0.92;
        let fold = 0.5 + 0.5 * (u * 15.0 + 2.6 * (v * 3.0 + u * 1.5).sin()).sin();
        let (x, y) = if run < 0.60 { (50.62 + run, seat + 0.035) } else { (51.275 + 0.02 * ((run - 0.60) * 9.0).min(1.0), seat + 0.035 - (run - 0.60)) };
        let hem = 0.05 * (u * 9.0).sin();
        let edge = 0.045 * (v * 7.0 + 1.0).sin();
        let z = -72.35 + (u - 0.5) * (0.62 + 0.16 * v) + edge;
        if run < 0.60 { vec3(x, y + 0.055 * fold * (0.4 + u), z) } else { vec3(x + 0.05 * fold, y + hem * v, z) }
    };
    for i in 0..nu {
        for k in 0..nv {
            let q = [at(i, k), at(i + 1, k), at(i + 1, k + 1), at(i, k + 1)];
            b.face(&[q[0], q[1], q[2]], cloth);
            b.face(&[q[0], q[2], q[3]], cloth);
            b.face(&[q[2], q[1], q[0]], lining);
            b.face(&[q[3], q[2], q[0]], lining);
        }
    }
    // A sleeve along the seat, its cuff turned back.
    let s = |t: f32| vec3(50.86 + 0.10 * (t * 3.0).sin(), seat + 0.045 - 0.01 * t, -72.02 + 0.52 * t);
    b.tapered(&[(s(0.0), 0.062), (s(0.25), 0.058), (s(0.5), 0.050), (s(0.75), 0.052), (s(1.0), 0.046)], 12, cloth);
    b.tapered(&[(s(0.9), 0.056), (s(1.03), 0.056)], 12, lining);
}

/// A shaft from the hall to the roof, the rail from there on, and what holds it.
fn lift_way(b: &mut Build, line: usize) {
    let [low, high] = SHAFTS[line];
    let [z0, z1] = LINE_DOORS[line];
    // The way out of the door, and where that is in the wall of the hall.
    let s = lift::DOORS[line];
    let (inner, wall) = if s > 0.0 { (high.x, HALL_LOW.x) } else { (low.x, HALL_HIGH.x) };
    b.size = Size::Inside;
    b.room = 2;
    let holes = [(if s > 0.0 { 1 } else { 0 }, [0.0, z0, DOOR_TOP, z1]), (3, [low.x, low.z, high.x, high.z])];
    b.room(low, high, &holes, 1.6, [LOWER, LOWER, LOWER, LOWER, LOWER, LOWER]);
    for k in 0..[11, 10][line] {
        let y = 4.6 + k as f32 * 4.2;
        // Rings, and lamps that go by on both sides.
        for (a, e) in [
            (vec3(low.x, y, low.z), vec3(low.x + 0.1, y + 0.5, high.z)), (vec3(high.x - 0.12, y, low.z), vec3(high.x, y + 0.5, high.z)),
            (vec3(low.x, y, low.z), vec3(high.x, y + 0.5, low.z + 0.12)), (vec3(low.x, y, high.z - 0.12), vec3(high.x, y + 0.5, high.z)),
        ] {
            b.block(a, e, RIB);
        }
        for (z, s) in [(low.z, 1.0f32), (high.z, -1.0)] {
            b.block(vec3(low.x + 0.7, y + 0.18, z + s * 0.12), vec3(high.x - 0.7, y + 0.32, z + s * 0.15), Paint::lamp(WARM, 9.0));
        }
        let m = (low + high) * 0.5;
        b.lamps.push(Lamp { pos: vec3(m.x, y + 0.25, m.z), color: Vec3::from(WARM) * 18.0, facing: Vec3::ZERO, shines_on_all: false });
    }
    // The door in the hall: a frame, a sill, and an arrow that says where it goes: up, or towards the bow.
    for (a, e) in [([0.0, z0 - 0.3], [DOOR_TOP + 0.3, z0]), ([0.0, z1], [DOOR_TOP + 0.3, z1 + 0.3]), ([DOOR_TOP, z0], [DOOR_TOP + 0.3, z1])] {
        b.block(vec3(inner - s * 0.02, a[0], a[1]), vec3(wall + s * 0.2, e[0], e[1]), FRAME);
    }
    b.block(vec3(inner - s * 0.04, -0.1, z0), vec3(wall + s * 0.05, 0.004, z1), STEEL);
    let m = (z0 + z1) * 0.5;
    let shape = [[(-0.13f32, 0.07f32), (0.13, 0.07), (0.0, 0.24)], [(0.09, 0.02), (0.09, 0.28), (-0.09, 0.15)]][line];
    let arrow = |x: f32| shape.map(|(z, y)| vec3(x, DOOR_TOP + y, m + z));
    b.solid(&[arrow(wall + s * 0.19), arrow(wall + s * 0.22)], Paint::lamp(PALE, 12.0));
    b.lamps.push(Lamp { pos: vec3(wall + s * 0.6, DOOR_TOP, m), color: Vec3::from(PALE) * 5.0, facing: Vec3::ZERO, shines_on_all: false });

    // A collar where it leaves the roof.
    b.room = 0;
    b.size = Size::Large;
    let (g, t, foot) = [(0.03, 0.6, 45.2), (0.03, 0.3, 40.6)][line];
    for (a, e) in [
        ([low.x - t, low.z - t], [low.x - g, high.z + t]), ([high.x + g, low.z - t], [high.x + t, high.z + t]),
        ([low.x - g, low.z - t], [high.x + g, low.z - g]), ([low.x - g, high.z + g], [high.x + g, high.z + t]),
    ] {
        b.block(vec3(a[0], foot, a[1]), vec3(e[0], high.y, e[1]), RUST);
    }
    // The rail runs beside the cabin, across from its door.
    let beside = vec3(-1.55 * s, 1.2, 0.0);
    let way: Vec<Vec3> = lift::path(line).iter().map(|p| *p + beside).collect();
    let out = way.iter().position(|p| p.y > high.y - 1.0).unwrap();
    b.room = 2;
    b.pipe(&[way[0], way[out]], 0.09, 8, PIPE);
    b.room = 0;
    let thin: Vec<Vec3> = way[out..].iter().step_by(4).chain([&way[way.len() - 1]]).copied().collect();
    b.pipe(&thin, 0.14, 6, FRAME);
    let near = |z: f32| *way.iter().min_by(|a, e| (a.z - z).abs().total_cmp(&(e.z - z).abs())).unwrap();
    let above = |y: f32| *way.iter().find(|p| p.y > y).unwrap();
    if line == lift::LIFT {
        for i in 5..=13 {
            // On the clamps of the cable.
            let c = cable(1.0, i as f32 * -FIELD);
            let r = near(c.z);
            b.beam(c, r, 0.5, 0.5, Vec3::Z, STEEL);
            b.beam(c - Vec3::Y * 1.6, r, 0.25, 0.25, Vec3::Z, STEEL);
        }
        // The bend stands on legs of its own.
        for y in [58.0f32, 68.0, 78.0] {
            let r = above(y);
            b.beam(vec3(WIDE + 1.0, LINE + TALL - 3.0, r.z), r, 0.6, 0.6, Vec3::Z, STEEL);
            b.beam(vec3(38.0, 47.8, r.z), r, 0.45, 0.45, Vec3::Z, STEEL);
        }
        return;
    }
    // On posts that reach out from the bridge under the car, with a lamp on each.
    for i in 5..=29 {
        let r = near(i as f32 * -FIELD);
        let foot = vec3(r.x + 0.6, LINE + TALL + 0.9, r.z);
        b.beam(vec3(WIDE, foot.y - 0.4, r.z), foot, 0.5, 0.5, Vec3::Z, STEEL);
        b.beam(foot, foot.with_y(r.y + 0.4), 0.3, 0.3, Vec3::Z, STEEL);
        b.beam(r, vec3(foot.x, r.y, r.z), 0.2, 0.2, Vec3::Z, STEEL);
        b.block(foot.with_y(r.y + 0.4) - vec3(0.14, 0.0, 0.14), foot.with_y(r.y + 0.62) + vec3(0.14, 0.0, 0.14), Paint::lamp(WARM, 18.0));
    }
    for y in [56.0f32, 65.0, 71.0] {
        let r = above(y);
        let roof = (34.0 + (SIDE - r.x) / 24.0 * 14.0).min(LINE - TALL - 1.0);
        b.beam(vec3(r.x + 0.5, roof - 0.5, r.z), r + Vec3::X * 0.5, 0.45, 0.45, Vec3::Z, STEEL);
        b.beam(r, r + Vec3::X * 0.5, 0.3, 0.3, Vec3::Z, STEEL);
    }
    b.nets.push(Solid { low: vec3(WIDE, LINE + TALL, lift::HELM_Z).as_dvec3(), high: vec3(21.5, 78.0, -150.0).as_dvec3() });
}

/// A cabin where it waits at the hall, all window above the knee. And its gate, which rises out of the floor.
fn cabin(b: &mut Build, line: usize) {
    let m = lift::HOMES[line];
    let s = lift::DOORS[line];
    let (r, h) = (1.4f32, 2.5f32);
    // The door is towards +x.
    let at = |x: f32, y: f32, z: f32| m + vec3(x * s, y, z);
    b.room = CABIN_ROOM;
    b.size = Size::Large;
    b.mover = [Mover::Cabin, Mover::Car][line];
    b.block(at(-r, -0.16, -r), at(r, -0.01, r), RUST);
    b.sheet(m + vec3(-r + 0.02, 0.0, -r + 0.02), Vec3::Z * (r - 0.02) * 2.0, Vec3::X * (r - 0.02) * 2.0, &[], 0.5, FLOOR);
    // The roof is glass too: a frame, a cross, and the lamp where they meet.
    for s in [-1.0f32, 1.0] {
        b.block(at(-r, h, s * r), at(r, h + 0.14, s * (r - 0.14)), RUST);
        b.block(at(s * r, h, -r), at(s * (r - 0.14), h + 0.14, r), RUST);
    }
    b.block(at(-r, h + 0.03, -0.04), at(r, h + 0.11, 0.04), RIB);
    b.block(at(-0.04, h + 0.03, -r), at(0.04, h + 0.11, r), RIB);
    b.block(at(-0.24, h, -0.24), at(0.24, h + 0.15, 0.24), RIB);
    b.block(at(-0.19, h - 0.03, -0.19), at(0.19, h, 0.19), Paint::lamp(PALE, 7.0));
    for (x, z) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let p = at(x * (r - 0.06), 0.0, z * (r - 0.06));
        b.block(p - vec3(0.055, 0.0, 0.055), p + vec3(0.055, h, 0.055), RIB);
    }
    // Three closed sides: a low panel, a grab rail and slim bars.
    let side = r - 0.06;
    for (a, e) in [([-side, -side], [-side, side]), ([-side, -side], [side, -side]), ([-side, side], [side, side])] {
        let (p, q) = (at(a[0], 0.0, a[1]), at(e[0], 0.0, e[1]));
        b.beam(p + Vec3::Y * 0.2, q + Vec3::Y * 0.2, 0.05, 0.4, Vec3::Y, CLOTH);
        b.beam(p + Vec3::Y * 0.42, q + Vec3::Y * 0.42, 0.07, 0.05, Vec3::Y, BRASS);
        let inward = ((m - p.lerp(q, 0.5)) * vec3(1.0, 0.0, 1.0)).normalize() * 0.12;
        b.pipe(&[p + Vec3::Y * 1.05 + inward, q + Vec3::Y * 1.05 + inward], 0.022, 8, BRASS);
        for t in [1.0 / 3.0, 2.0 / 3.0] {
            let c = p.lerp(q, t);
            b.block(c + vec3(-0.018, 0.4, -0.018), c + vec3(0.018, h, 0.018), BRASS);
        }
        // Seen from afar it is a small lantern.
        let outward = -inward * 0.6;
        b.beam(p + outward + Vec3::Y * (h - 0.05), q + outward + Vec3::Y * (h - 0.05), 0.03, 0.05, Vec3::Y, Paint::lamp(WARM, 7.0));
    }
    // The button.
    b.block(at(r - 0.16, 0.0, r - 0.30), at(r - 0.08, 1.05, r - 0.22), RIB);
    b.block(at(r - 0.22, 1.05, r - 0.36), at(r - 0.02, 1.13, r - 0.16), FRAME);
    b.block(at(r - 0.16, 1.13, r - 0.30), at(r - 0.08, 1.15, r - 0.22), Paint::lamp(PALE, 9.0).beating(Beat::Beacon));
    // Rollers on the rail.
    b.block(at(-1.62, 0.85, -0.5), at(-r + 0.06, 1.0, 0.5), STEEL);
    b.block(at(-1.62, 1.4, -0.5), at(-r + 0.06, 1.55, 0.5), STEEL);
    b.lamps.push(Lamp { pos: at(0.0, h - 0.2, 0.0), color: Vec3::from(PALE) * 5.0, facing: Vec3::ZERO, shines_on_all: true });

    b.mover = [Mover::Gate, Mover::CarGate][line];
    let x = r + 0.06;
    for y in [0.06f32, 1.06] {
        b.beam(at(x, y, -1.15), at(x, y, 1.15), 0.05, 0.06, Vec3::Y, BRASS);
    }
    for k in 0..=12 {
        let z = -1.12 + k as f32 * 2.24 / 12.0;
        b.beam(at(x, 0.06, z), at(x, 1.06, z), 0.02, 0.03, Vec3::X, BRASS);
    }
    b.mover = Mover::Still;
    b.room = 0;
    // Its three closed sides, at both ends of its way.
    for m in [m, lift_end(line)] {
        let (h, w) = (lift::HALF + 0.1, 0.12);
        for (a, e) in [([-h - w, -h - w], [-h, h + w]), ([-h - w, -h - w], [h, -h]), ([-h - w, h], [h, h + w])] {
            b.seat(m + vec3(a[0] * s, -1.0, a[1]), m + vec3(e[0] * s, 9.0, e[1]));
        }
    }
}

/// The helm on the prow: its floor, how tall its windows are, and the corners of the floor from the middle of the table,
/// x and z. The last side is the back wall.
pub const HELM_FLOOR: f32 = LINE + 26.0;
const HELM_TALL: f32 = 4.2;
const HELM_BACK: f32 = 14.5;
/// The window in the back wall: x and height over the floor of one corner, then of the other.
const ASTERN: [f32; 4] = [-2.0, 0.98, 8.4, 3.75];
const HELM: [[f32; 2]; 6] = [[9.5, HELM_BACK], [9.5, -5.5], [5.4, -13.0], [-5.4, -13.0], [-9.5, -5.5], [-9.5, HELM_BACK]];
/// Middle of the table on the floor, the hub of the wheel, and the three globes over the table with their sizes: the
/// worlds as they stand in `Bodies::list`. From the door none stands before another.
const TABLE: Vec3 = vec3(0.0, HELM_FLOOR, -REACH - 4.0);
pub const HUB: Vec3 = vec3(0.0, HELM_FLOOR + 1.22, -REACH - 12.6);
pub const GLOBES: [(Vec3, f32); 3] = [
    (vec3(-0.33, HELM_FLOOR + 1.36, -REACH - 3.72), 0.27),
    (vec3(0.42, HELM_FLOOR + 1.48, -REACH - 4.36), 0.125),
    (vec3(0.02, HELM_FLOOR + 1.80, -REACH - 4.06), 0.10),
];
/// Light at the helm: low lamps, and all the windows there are.
pub const HELM_ROOM: u8 = 5;

/// Where the bead over the table is when the ship has come so far from one world to another, 0 to 1.
pub fn bead(from: usize, to: usize, along: f64) -> glam::DVec3 {
    let over = |i: usize| (GLOBES[i].0 + Vec3::Y * (GLOBES[i].1 + 0.075)).as_dvec3();
    // High enough to pass over the third.
    let up = if from == to { 0.0 } else { 0.34 * (along * std::f64::consts::PI).sin() };
    over(from).lerp(over(to), along) + glam::DVec3::Y * up
}

/// The outline of the helm at a height over the line, `k` times as wide.
fn helm_ring(y: f32, k: f32, z: f32) -> Vec<Vec3> {
    HELM.map(|[x, d]| vec3(x * k, LINE + y, TABLE.z + d * k + z)).to_vec()
}

/// Half its width at a place along the ship, from the table.
fn helm_half(d: f32) -> f32 {
    if d > -5.5 { 9.5 } else { 9.5 - 4.1 * (-5.5 - d) / 7.5 }
}

/// A level sheet in the shape of the helm, in squares of about a metre so that light can vary over it.
fn helm_sheet(b: &mut Build, y: f32, k: f32, shift: f32, up: bool, paint: Paint) {
    const ACROSS: usize = 16;
    let rows: Vec<f32> = (0..=10).map(|i| -13.0 + i as f32 * 0.75).chain((1..=20).map(|i| -5.5 + i as f32 * (HELM_BACK + 5.5) / 20.0)).collect();
    let at = |d: f32, i: usize| vec3(helm_half(d) * (i as f32 / ACROSS as f32 * 2.0 - 1.0) * k, y, TABLE.z + d * k + shift);
    for w in rows.windows(2) {
        for i in 0..ACROSS {
            let q = [at(w[0], i), at(w[1], i), at(w[1], i + 1), at(w[0], i + 1)];
            if up { b.face(&q, paint) } else { b.face(&[q[3], q[2], q[1], q[0]], paint) }
        }
    }
}

/// Where the ship is steered from: glass on every side but the back, a wheel, and a table with the three worlds over it.
fn helm(b: &mut Build) {
    let f = HELM_FLOOR;
    let wood = Paint::new([0.17, 0.065, 0.025], 0.38, 0.0, Skin::Plain);
    let green = Paint::new([0.040, 0.075, 0.062], 0.42, 0.0, Skin::Plain);
    // How far the glass leans out: `t` runs from the floor to the ceiling.
    let lean = |p: Vec3, t: f32| {
        let (k, z) = (1.0 + 0.14 * t, -t);
        vec3(p.x * k, f + HELM_TALL * t, TABLE.z + (p.z - TABLE.z) * k + z)
    };
    let corner = |i: usize| vec3(HELM[i % 6][0], f, TABLE.z + HELM[i % 6][1]);
    let dock = lift_end(lift::CAR);
    // The way to the car is through the side that faces the planet.
    let door = [dock.z + 1.35, dock.z - 1.35];
    b.room = HELM_ROOM;
    b.size = Size::Inside;
    let planks = Paint::new([0.115, 0.050, 0.021], 0.44, 0.0, Skin::Panels);
    helm_sheet(b, f, 1.0, 0.0, true, planks);
    helm_sheet(b, f + HELM_TALL - 0.02, 1.13, -1.0, false, Paint::new([0.045, 0.045, 0.048], 0.7, 0.0, Skin::Panels));

    // Windows: a sill to lean on, and few bars. Every piece is a side of the room with the places of its bars.
    // Ahead the glass comes down to the floor, so that whoever stands at the wheel sees the whole prow.
    const SILLS: [f32; 5] = [0.55, 0.12, 0.12, 0.12, 0.55];
    let bars: [&[f32]; 5] = [&[0.0, 0.42, 0.70, 1.0], &[0.0, 0.5, 1.0], &[0.0, 1.0], &[0.0, 0.5, 1.0], &[0.0, 0.25, 0.5, 0.75, 1.0]];
    let mut lamp = 0;
    for side in 0..5 {
        let (p, q, sill) = (corner(side), corner(side + 1), SILLS[side]);
        let out = (q - p).cross(Vec3::Y).normalize();
        let out = if out.dot(p - TABLE.with_y(f)) > 0.0 { out } else { -out };
        let pieces = if side == 0 { vec![[p.z, door[0]], [door[1], q.z]] } else { vec![[0.0, 0.0]] };
        for [z0, z1] in pieces {
            let (p, q) = if side == 0 { (p.with_z(z0), q.with_z(z1)) } else { (p, q) };
            let n = (p.distance(q) / 2.0).round().max(1.0) as usize;
            for i in 0..n {
                let (a, e) = (p.lerp(q, i as f32 / n as f32), p.lerp(q, (i + 1) as f32 / n as f32));
                let t = sill / HELM_TALL;
                let (la, le) = (lean(a, t), lean(e, t));
                // In, out, and the board on top.
                b.size = Size::Inside;
                b.room = HELM_ROOM;
                let mut quad = |q: [Vec3; 4], way: Vec3, paint: Paint| {
                    let normal = (q[1] - q[0]).cross(q[2] - q[0]);
                    if normal.dot(way) > 0.0 { b.face(&q, paint) } else { b.face(&[q[3], q[2], q[1], q[0]], paint) }
                };
                quad([a, e, le, la], -out, green);
                quad([la - out * 0.26, le - out * 0.26, le + out * 0.1, la + out * 0.1], Vec3::Y, wood);
                quad([la - out * 0.26, le - out * 0.26, le - out * 0.26 - Vec3::Y * 0.05, la - out * 0.26 - Vec3::Y * 0.05], -out, BRASS);
                quad([la - out * 0.26 - Vec3::Y * 0.05, le - out * 0.26 - Vec3::Y * 0.05, le - Vec3::Y * 0.05, la - Vec3::Y * 0.05], Vec3::NEG_Y, wood);
                // Low lamps under the board, every other piece.
                lamp += 1;
                if lamp % 2 == 0 && sill > 0.3 {
                    let m = (la + le) * 0.5 - out * 0.16 - Vec3::Y * 0.09;
                    let along = (q - p).normalize() * 0.35;
                    b.beam(m - along, m + along, 0.06, 0.05, Vec3::Y, Paint::lamp(WARM, 6.0));
                    b.lamps.push(Lamp { pos: m - Vec3::Y * 0.12 - out * 0.1, color: Vec3::from(WARM) * 12.0, facing: (Vec3::NEG_Y * 0.8 - out * 0.6).normalize(), shines_on_all: false });
                }
                b.room = 0;
                b.size = Size::Hull;
                let mut quad = |q: [Vec3; 4], way: Vec3, paint: Paint| {
                    let normal = (q[1] - q[0]).cross(q[2] - q[0]);
                    if normal.dot(way) > 0.0 { b.face(&q, paint) } else { b.face(&[q[3], q[2], q[1], q[0]], paint) }
                };
                quad([a, e, le + out * 0.1, la + out * 0.1], out, HULL);
            }
        }
        b.room = HELM_ROOM;
        b.size = Size::Large;
        for t in bars[side] {
            let m = p.lerp(q, *t);
            let thick = if *t == 0.0 || *t == 1.0 { 0.30 } else { 0.13 };
            b.beam(lean(m, sill / HELM_TALL), lean(m, 1.0), thick, thick * 1.3, out, if thick > 0.2 { RIB } else { STEEL });
        }
        for z in door.into_iter().filter(|_| side == 0) {
            let m = p.with_z(z);
            b.beam(m, lean(m, 1.0), 0.22, 0.28, out, FRAME);
        }
        b.beam(lean(p, 0.985), lean(q, 0.985), 0.2, 0.16, Vec3::Y, RIB);
        if sill < 0.3 {
            // A rail to hold on to.
            let (p, q) = (p - out * 0.42 + Vec3::Y * 0.84, q - out * 0.42 + Vec3::Y * 0.84);
            b.pipe(&[p, q], 0.026, 10, BRASS);
            for t in [0.02f32, 0.34, 0.66, 0.98] {
                let m = p.lerp(q, t);
                b.pipe(&[m.with_y(f), m], 0.018, 8, BRASS);
            }
        }
        // Seen from far off the whole room is one lit band.
        b.room = 0;
        b.size = Size::Far;
        let band = [lean(p, sill / HELM_TALL), lean(q, sill / HELM_TALL), lean(q, 1.0), lean(p, 1.0)];
        let normal = (band[1] - band[0]).cross(band[2] - band[0]);
        let lit = Paint::lamp([1.0, 0.62, 0.30], 1.6);
        if normal.dot(out) > 0.0 { b.face(&band, lit) } else { b.face(&[band[3], band[2], band[1], band[0]], lit) }
    }

    // The back wall: panels, two lamps, a desk at one end and a bench at the other. Over the bench a window looks back
    // along the whole ship.
    b.room = HELM_ROOM;
    b.size = Size::Inside;
    let back = Wall { at: vec3(-9.5, f, TABLE.z + HELM_BACK), along: Vec3::X, out: Vec3::NEG_Z };
    let [wx0, wy0, wx1, wy1] = ASTERN;
    b.sheet(vec3(11.0, f, back.at.z), Vec3::NEG_X * 22.0, Vec3::Y * HELM_TALL, &[[11.0 - wx1, wy0, 11.0 - wx0, wy1]], 0.9, Paint::new([0.20, 0.115, 0.055], 0.5, 0.0, Skin::Panels));
    for k in 0..11 {
        let u = k as f32 * 1.9;
        let x = back.at.x + u;
        // Panels, posts and the line on top of them stop below the window.
        let edges = [u, (wx0 - 0.12 - back.at.x).clamp(u, u + 1.9), (wx1 + 0.12 - back.at.x).clamp(u, u + 1.9), (u + 1.9).min(19.0)];
        for w in edges.windows(2).filter(|w| w[1] - w[0] > 0.02) {
            let middle = back.at.x + (w[0] + w[1]) * 0.5;
            let below = middle > wx0 - 0.12 && middle < wx1 + 0.12;
            let (from, to) = (if w[0] == u { u + 0.06 } else { w[0] }, if w[1] == u + 1.9 { u + 1.84 } else { w[1] });
            back.put(b, [from, 0.2, 0.0], [to, if below { wy0 - 0.08 } else { 1.5 }, 0.08], green);
            if !below {
                back.put(b, [w[0], 1.52, 0.0], [w[1], 1.60, 0.13], BRASS);
            }
        }
        let inside = x > wx0 + 0.05 && x < wx1 - 0.05;
        back.put(b, [u - 0.05, 0.0, 0.0], [u + 0.05, if inside { wy0 - 0.08 } else { HELM_TALL }, 0.14], RIB);
    }
    back.put(b, [0.0, 0.0, 0.0], [19.0, 0.18, 0.12], RIB);
    for (a, e) in [
        ([wx0 - 0.12, wy0 - 0.08], [wx1 + 0.12, wy0]), ([wx0 - 0.12, wy1], [wx1 + 0.12, wy1 + 0.12]),
        ([wx0 - 0.12, wy0], [wx0, wy1]), ([wx1, wy0], [wx1 + 0.12, wy1]),
        ([wx0 + (wx1 - wx0) / 3.0 - 0.04, wy0], [wx0 + (wx1 - wx0) / 3.0 + 0.04, wy1]),
        ([wx0 + (wx1 - wx0) / 1.5 - 0.04, wy0], [wx0 + (wx1 - wx0) / 1.5 + 0.04, wy1]),
    ] {
        b.block(vec3(a[0], f + a[1], back.at.z - 0.16), vec3(e[0], f + e[1], back.at.z + 0.72), RIB);
    }
    for u in [6.95f32, 18.75] {
        back.put(b, [u - 0.07, 2.0, 0.0], [u + 0.07, 2.34, 0.1], Paint::lamp(WARM, 6.0));
        let m = back.at + vec3(u, 2.2, -0.45);
        b.lamps.push(Lamp { pos: m, color: Vec3::from(WARM) * 16.0, facing: Vec3::ZERO, shines_on_all: false });
    }
    for (a, e) in [
        ([-11.4, -0.5], [wx0, HELM_TALL + 0.1]), ([wx1, -0.5], [11.4, HELM_TALL + 0.1]),
        ([wx0, -0.5], [wx1, wy0]), ([wx0, wy1], [wx1, HELM_TALL + 0.1]),
    ] {
        b.block(vec3(a[0], f + a[1], back.at.z + 0.06), vec3(e[0], f + e[1], back.at.z + 0.7), Paint { skin: Skin::Plates, ..HULL });
    }
    helm_corner(b, back, wood);
    // Beams that run in from the bars to a ring over the table.
    let top = f + HELM_TALL - 0.14;
    let hoop = |r: f32, y: f32| -> Vec<Vec3> { (0..=32).map(|i| i as f32 / 32.0 * TAU).map(|a| vec3(a.cos() * r, y, TABLE.z + a.sin() * r)).collect() };
    b.pipe(&hoop(2.1, top), 0.10, 8, RIB);
    b.pipe(&hoop(2.1, top - 0.10), 0.03, 6, BRASS);
    // Small lights in the ring shine down on the table. The rest of the room is left to the windows.
    for i in 0..6 {
        let a = i as f32 / 6.0 * TAU;
        let m = vec3(a.cos() * 2.1, top - 0.13, TABLE.z + a.sin() * 2.1);
        b.block(m - vec3(0.07, 0.03, 0.07), m + vec3(0.07, 0.0, 0.07), Paint::lamp(PALE, 9.0));
        b.lamps.push(Lamp { pos: m - Vec3::Y * 0.1, color: Vec3::from(WARM) * 58.0, facing: Vec3::NEG_Y, shines_on_all: false });
    }
    // One more for whoever stands at the wheel, and one for the way there.
    for (z, strong) in [(HUB.z + 1.1, 95.0f32), (TABLE.z + 8.5, 60.0)] {
        let m = vec3(0.0, top - 0.04, z);
        b.block(m - vec3(0.10, 0.04, 0.10), m + vec3(0.10, 0.0, 0.10), Paint::lamp(PALE, 8.0));
        b.lamps.push(Lamp { pos: m - Vec3::Y * 0.12, color: Vec3::from(WARM) * strong, facing: Vec3::NEG_Y, shines_on_all: false });
    }
    for i in 0..12 {
        let a = (i as f32 + 0.5) / 12.0 * TAU;
        let way = vec3(a.cos(), 0.0, a.sin());
        let from = vec3(way.x * 2.1, top, TABLE.z + way.z * 2.1);
        // As far as the windows.
        let far = (1..60).map(|k| k as f32 * 0.5).find(|r| {
            let (x, d) = (way.x * r, way.z * r);
            d < -14.0 || d > HELM_BACK || x.abs() > helm_half(d) * 1.06
        });
        b.beam(from, from + way * (far.unwrap() - 2.1), 0.16, 0.22, Vec3::Y, RIB);
    }

    // A round carpet under the table and a long one to the wheel, each with a border.
    let carpet = |b: &mut Build, r0: f32, r1: f32, y: f32, paint: Paint| {
        for i in 0..64 {
            let at = |k: usize, r: f32| {
                let (s, c) = (k as f32 / 64.0 * TAU).sin_cos();
                vec3(c * r, f + y, TABLE.z + s * r)
            };
            b.face(&[at(i + 1, r0), at(i + 1, r1), at(i, r1), at(i, r0)], paint);
        }
    };
    let weave = Paint::new([0.17, 0.028, 0.018], 0.9, 0.0, Skin::Plain);
    let border = Paint::new([0.42, 0.25, 0.08], 0.85, 0.0, Skin::Plain);
    for (r0, r1, paint) in [(0.0f32, 1.4f32, weave), (1.4, 2.6, weave), (2.6, 2.75, border), (2.75, 3.3, weave), (3.3, 3.4, border)] {
        carpet(b, r0, r1, 0.008, paint);
    }
    for (x0, x1, paint) in [(-0.9f32, 0.9f32, weave), (-1.0, -0.9, border), (0.9, 1.0, border)] {
        b.sheet(vec3(x0, f + 0.006, HUB.z + 0.6), Vec3::Z * (TABLE.z - 3.2 - HUB.z - 0.6), Vec3::X * (x1 - x0), &[], 0.8, paint);
    }

    helm_wheel(b, wood);
    helm_table(b, wood);
    helm_desk(b, green);

    // The short way out to the car.
    let (x0, x1) = (9.4f32, dock.x - 1.44);
    b.room = HELM_ROOM;
    b.size = Size::Large;
    b.block(vec3(x0, f - 0.4, door[1]), vec3(x1, f - 0.004, door[0]), DARK);
    b.sheet(vec3(x0, f, door[1]), Vec3::Z * (door[0] - door[1]), Vec3::X * (x1 - x0), &[], 0.7, FLOOR);
    b.block(vec3(x0 + 0.4, f + 2.5, door[1] - 0.1), vec3(x1, f + 2.66, door[0] + 0.1), RUST);
    for (z, s) in [(door[0], 1.0f32), (door[1], -1.0)] {
        for (y0, y1, paint) in [(0.0f32, 0.45f32, CLOTH), (0.45, 0.52, BRASS), (2.4, 2.5, RIB)] {
            b.block(vec3(x0 + 0.2, f + y0, z), vec3(x1, f + y1, z + s * 0.08), paint);
        }
        for k in 0..4 {
            let x = x1 - 0.06 - k as f32 * 2.2;
            b.block(vec3(x - 0.05, f, z), vec3(x + 0.05, f + 2.5, z + s * 0.1), FRAME);
            // Legs on the prow.
            if k % 2 == 1 {
                b.beam(vec3(x, f - 11.0, z), vec3(x, f - 0.3, z), 0.35, 0.35, Vec3::Z, STEEL);
            }
        }
        b.pipe(&[vec3(x0 + 0.5, f + 1.05, z - s * 0.08), vec3(x1, f + 1.05, z - s * 0.08)], 0.022, 8, BRASS);
        b.seat(vec3(x0, f - 1.0, z), vec3(x1 + 0.3, f + 9.0, z + s * 0.5));
    }
    b.block(vec3(x1 - 0.8, f + 2.44, dock.z - 0.3), vec3(x1 - 0.6, f + 2.5, dock.z + 0.3), Paint::lamp(PALE, 8.0));
    b.lamps.push(Lamp { pos: vec3(x1 - 0.7, f + 2.2, dock.z), color: Vec3::from(PALE) * 5.0, facing: Vec3::ZERO, shines_on_all: true });
    b.room = 0;

    for k in 0..3 {
        let x = x0 + 1.4 + k as f32 * 2.2;
        b.block(vec3(x - 0.09, f + 2.46, dock.z - 0.05), vec3(x + 0.09, f + 2.5, dock.z + 0.05), Paint::lamp(WARM, 6.0));
    }

    // What people stand on, and what holds them: the slanting sides in steps.
    let deck = |low: [f32; 2], high: [f32; 2]| Deck { low: low.map(|v| v as f64), high: high.map(|v| v as f64), height: f as f64 };
    b.decks.push(deck([-9.5, TABLE.z - 13.0], [9.5, TABLE.z + HELM_BACK]));
    b.decks.push(deck([9.4, door[1]], [dock.x + lift::HALF + 0.27, door[0]]));
    let (low, high) = (f - 1.0, f + 9.0);
    let (z0, z1) = (TABLE.z - 13.0, TABLE.z + HELM_BACK);
    b.seat(vec3(-11.0, low, z0 - 3.0), vec3(-9.25, high, z1));
    b.seat(vec3(9.25, low, z0 - 3.0), vec3(11.0, high, door[1]));
    b.seat(vec3(9.25, low, door[0]), vec3(11.0, high, z1));
    b.seat(vec3(-11.0, low, z1 - 0.15), vec3(11.0, high, z1 + 1.0));
    b.seat(vec3(-11.0, low, z0 - 3.0), vec3(11.0, high, z0 + 0.5));
    for k in 0..10 {
        let d = -13.0 + k as f32 * 0.75;
        for s in [-1.0f32, 1.0] {
            b.seat(vec3(s * (helm_half(d) - 0.5), low, TABLE.z + d), vec3(s * 11.0, high, TABLE.z + d + 0.75));
        }
    }
}

/// What belongs to whoever steers this ship: a desk with a chart and a lamp, a jacket on its hook, and a bench they have
/// slept on.
fn helm_corner(b: &mut Build, back: Wall, wood: Paint) {
    let f = HELM_FLOOR;
    let paper = Paint::new([0.50, 0.44, 0.32], 0.85, 0.0, Skin::Plain);
    let ink = Paint::new([0.07, 0.09, 0.12], 0.8, 0.0, Skin::Plain);
    // The desk. Metres along the wall, up, and out into the room.
    back.put(b, [1.4, 0.76, 0.1], [4.6, 0.82, 1.15], wood);
    back.put(b, [1.38, 0.75, 1.13], [4.62, 0.83, 1.17], BRASS);
    // Its top again in small pieces, for the light of the lamp.
    b.sheet(back.at + vec3(1.4, 0.8205, -1.13), Vec3::Z * 1.03, Vec3::X * 3.2, &[], 0.16, wood);
    for (u, d) in [(1.5f32, 0.2f32), (4.42, 0.2), (1.5, 1.0), (4.42, 1.0)] {
        back.put(b, [u, 0.0, d], [u + 0.08, 0.76, d + 0.08], RIB);
    }
    back.put(b, [3.5, 0.32, 0.2], [4.44, 0.74, 1.0], wood);
    for y in [0.36f32, 0.55] {
        back.put(b, [3.55, y, 1.0], [4.39, y + 0.16, 1.02], RIB);
        back.put(b, [3.9, y + 0.07, 1.02], [4.04, y + 0.09, 1.05], BRASS);
    }
    b.seat(back.at + vec3(1.35, 0.0, -1.2), back.at + vec3(4.65, 1.0, 0.0));
    // The chart: a coast, a course ruled across it, and a weight on one corner. The other corner curls.
    let at = |u: f32, d: f32, y: f32| back.at + vec3(u, 0.823 + y, -d);
    for i in 0..10 {
        let (u, v) = (1.75 + i as f32 * 0.13, 1.75 + (i + 1) as f32 * 0.13);
        let curl = |u: f32| 0.05 * ((u - 2.7) / 0.35).clamp(0.0, 1.0).powi(2);
        for k in 0..5 {
            let (d, e) = (0.3 + k as f32 * 0.136, 0.3 + (k + 1) as f32 * 0.136);
            b.face(&[at(u, d, curl(u)), at(v, d, curl(v)), at(v, e, curl(v)), at(u, e, curl(u))], paper);
        }
    }
    let line = |b: &mut Build, points: &[(f32, f32)], wide: f32, paint: Paint| {
        for w in points.windows(2) {
            let (p, q) = (at(w[0].0, w[0].1, 0.003), at(w[1].0, w[1].1, 0.003));
            let side = (q - p).cross(Vec3::Y).normalize() * wide;
            b.face(&[p - side, p + side, q + side, q - side], paint);
        }
    };
    line(b, &[(1.80, 0.52), (1.93, 0.60), (2.02, 0.55), (2.16, 0.66), (2.22, 0.80), (2.36, 0.78), (2.44, 0.93)], 0.004, ink);
    line(b, &[(1.86, 0.88), (2.62, 0.38)], 0.003, Paint::new([0.45, 0.05, 0.02], 0.8, 0.0, Skin::Plain));
    b.tapered(&[(at(1.80, 0.36, 0.0), 0.035), (at(1.80, 0.36, 0.03), 0.035), (at(1.80, 0.36, 0.05), 0.012)], 14, BRASS);
    // Rolled ones in a bin beside it.
    let bin = back.at + vec3(5.0, 0.0, -0.4);
    b.tapered(&[(bin, 0.17), (bin + Vec3::Y * 0.5, 0.20)], 16, RIB);
    for (k, (x, z, tall)) in [(0.06f32, 0.03f32, 0.95f32), (-0.07, 0.05, 0.8), (0.0, -0.08, 1.05), (0.09, -0.05, 0.7)].into_iter().enumerate() {
        let foot = bin + vec3(x, 0.1, z);
        b.tapered(&[(foot, 0.032), (foot + vec3(x * 0.9, tall, z * 0.9), 0.032)], 10, if k == 2 { CLOTH } else { paper });
    }
    b.seat(bin - vec3(0.2, 0.0, 0.2), bin + vec3(0.2, 1.0, 0.2));
    // The lamp on the desk, bent over the chart.
    let foot = at(3.15, 0.35, 0.0);
    b.tapered(&[(foot, 0.09), (foot + Vec3::Y * 0.02, 0.09), (foot + Vec3::Y * 0.03, 0.02)], 16, BRASS);
    let head = foot + vec3(-0.42, 0.50, -0.16);
    b.pipe(&[foot + Vec3::Y * 0.02, foot + vec3(0.08, 0.34, 0.0), foot + vec3(-0.10, 0.60, -0.06), head + Vec3::Y * 0.06], 0.011, 8, BRASS);
    b.tapered(&[(head + Vec3::Y * 0.07, 0.03), (head + Vec3::Y * 0.05, 0.05), (head - Vec3::Y * 0.03, 0.12)], 18, green_shade());
    b.block(head - vec3(0.05, 0.035, 0.05), head + vec3(0.05, -0.005, 0.05), Paint::lamp(WARM, 14.0));
    b.lamps.push(Lamp { pos: head - Vec3::Y * 0.09, color: Vec3::from(WARM) * 9.0, facing: Vec3::NEG_Y, shines_on_all: false });
    b.lamps.push(Lamp { pos: head + vec3(0.0, 0.1, -0.5), color: Vec3::from(WARM) * 7.0, facing: Vec3::ZERO, shines_on_all: false });
    mug(b, at(2.95, 0.85, 0.0), Vec3::X);
    // The stool, pushed back when they got up.
    stool(b, back.at + vec3(2.5, 0.0, -1.95));
    // A jacket on a hook.
    let hook = back.at + vec3(6.3, 1.86, -0.16);
    b.pipe(&[hook + Vec3::Z * 0.1, hook, hook + Vec3::Y * 0.05], 0.012, 8, BRASS);
    let coat = Paint::new([0.055, 0.075, 0.105], 0.9, 0.0, Skin::Plain);
    // Hung by its loop: the shoulders fall away on both sides, and it is open down the front.
    let fold = |u: f32, v: f32| {
        let (x, down) = (u - 0.5, v * 0.78);
        let wide = 0.20 + 0.24 * (v / 0.18).min(1.0).sqrt() + 0.05 * v;
        let drop = 0.10 * (2.0 * x).powi(2) * (1.0 - v);
        let wave = 0.020 * v * (x * 31.0 + 1.5 * (v * 3.0).sin()).sin();
        hook + vec3(x * wide, 0.03 - drop - down, 0.06 - (0.09 + 0.05 * v) * (1.0 - (2.0 * x).powi(2)).max(0.0).sqrt() - wave)
    };
    for i in 0..20 {
        for k in 0..14 {
            let (u, v) = (i as f32 / 20.0, (i + 1) as f32 / 20.0);
            let (y, w) = (k as f32 / 14.0, (k + 1) as f32 / 14.0);
            let open = i == 10 && k > 2;
            b.face(&[fold(v, y), fold(v, w), fold(u, w), fold(u, y)], if open { ink } else { coat });
        }
    }
    let collar: Vec<(Vec3, f32)> = (0..=8).map(|i| i as f32 / 8.0 * PI).map(|a| (hook + vec3(a.cos() * 0.085, 0.0 - 0.02 * a.sin(), 0.03 - a.sin() * 0.075), 0.022)).collect();
    b.tapered(&collar, 8, coat);
    for s in [-1.0f32, 1.0] {
        let sleeve = |t: f32| hook + vec3(s * (0.19 + 0.055 * t - 0.02 * t * t), -0.10 - 0.60 * t, -0.02 - 0.05 * (t * PI).sin());
        b.tapered(&[(0.0f32, 0.050f32), (0.15, 0.062), (0.4, 0.056), (0.55, 0.058), (0.8, 0.048), (1.0, 0.046)].map(|(t, r)| (sleeve(t), r)), 10, coat);
        b.tapered(&[(0.90f32, 0.050f32), (1.01, 0.050)].map(|(t, r)| (sleeve(t), r)), 10, CLOTH);
    }
    // The bench, with a pillow and a blanket nobody has folded.
    let (u0, u1) = (10.4f32, 18.2f32);
    back.put(b, [u0, 0.34, 0.1], [u1, 0.48, 0.95], CLOTH);
    back.put(b, [u0 - 0.02, 0.31, 0.1], [u1 + 0.02, 0.35, 0.97], BRASS);
    back.put(b, [u0 + 0.3, 0.0, 0.2], [u1 - 0.3, 0.31, 0.7], RIB);
    b.seat(back.at + vec3(u0, 0.0, -0.95), back.at + vec3(u1, 0.7, 0.0));
    let pillow = back.at + vec3(u0 + 0.45, 0.56, -0.5);
    let puff = |y: f32, k: f32| -> Vec<Vec3> { ring(Vec3::ZERO, vec2(0.30, 0.22) * k, 14, 0.75).iter().map(|p| pillow + vec3(p.x, y, p.y)).collect() };
    b.loft(&[puff(-0.08, 0.86), puff(-0.03, 1.0), puff(0.02, 0.98), puff(0.06, 0.78)], true, |_, _| paper);
    let wool = Paint::new([0.17, 0.15, 0.085], 0.95, 0.0, Skin::Plain);
    let sheet = |i: usize, k: usize| {
        let (u, run) = (i as f32 / 22.0, k as f32 / 14.0 * 1.15);
        let wave = 0.5 + 0.5 * (u * 21.0 + 3.0 * (run * 4.0 + u * 2.0).sin()).sin();
        let x = u0 + 1.2 + u * (1.7 + 0.2 * (run * 5.0).sin());
        // Over the seat and down in front of it.
        let (out, y) = if run < 0.72 { (0.26 + run, 0.49 + 0.06 * wave) } else { (0.99 + 0.05 * wave, 0.52 - (run - 0.72)) };
        back.at + vec3(x, y, -out)
    };
    for i in 0..22 {
        for k in 0..14 {
            let q = [sheet(i, k), sheet(i, k + 1), sheet(i + 1, k + 1), sheet(i + 1, k)];
            let paint = if (5..7).contains(&i) || (15..17).contains(&i) { CLOTH } else { wool };
            b.face(&[q[0], q[1], q[2]], paint);
            b.face(&[q[0], q[2], q[3]], paint);
            b.face(&[q[2], q[1], q[0]], paint);
            b.face(&[q[3], q[2], q[0]], paint);
        }
    }
    // Boots under it.
    for (k, x) in [u0 + 3.6, u0 + 3.86].into_iter().enumerate() {
        let m = back.at + vec3(x, 0.0, -1.12 - 0.06 * k as f32);
        let leather = Paint::new([0.035, 0.022, 0.014], 0.5, 0.0, Skin::Plain);
        b.tapered(&[(m, 0.055), (m + Vec3::Y * 0.30, 0.062), (m + Vec3::Y * 0.31, 0.050)], 12, leather);
        b.block(m + vec3(-0.05, 0.0, -0.2), m + vec3(0.05, 0.09, 0.05), leather);
    }
    // And a fern that gets the light of three worlds, by the glass.
    let pot = vec3(-8.35, f, TABLE.z + 6.5);
    b.tapered(&[(pot, 0.17), (pot + Vec3::Y * 0.34, 0.24), (pot + Vec3::Y * 0.38, 0.25)], 18, FRAME);
    plants(b, pot + Vec3::Y * 0.36, pot.z, pot.z + 0.05);
    b.seat(pot - vec3(0.25, 0.0, 0.25), pot + vec3(0.25, 1.0, 0.25));
}

fn green_shade() -> Paint {
    Paint::new([0.02, 0.10, 0.06], 0.25, 0.0, Skin::Plain)
}

fn stool(b: &mut Build, m: Vec3) {
    b.tapered(&[(m, 0.24), (m + Vec3::Y * 0.03, 0.24), (m + Vec3::Y * 0.05, 0.03), (m + Vec3::Y * 0.52, 0.03), (m + Vec3::Y * 0.54, 0.19)], 16, STEEL);
    b.tapered(&[(m + Vec3::Y * 0.54, 0.19), (m + Vec3::Y * 0.61, 0.20), (m + Vec3::Y * 0.63, 0.14)], 16, CLOTH);
    b.seat(m - vec3(0.18, 0.0, 0.18), m + vec3(0.18, 0.7, 0.18));
}

/// The ship's wheel, as tall as a man, with the bow behind it.
fn helm_wheel(b: &mut Build, wood: Paint) {
    let (h, f) = (HUB, HELM_FLOOR);
    b.block(vec3(-0.75, f, h.z - 0.42), vec3(0.75, f + 0.10, h.z + 0.62), RIB);
    b.tapered(&[(vec3(0.0, f + 0.1, h.z - 0.14), 0.24), (vec3(0.0, f + 0.3, h.z - 0.14), 0.15), (vec3(0.0, h.y - 0.1, h.z - 0.14), 0.13), (vec3(0.0, h.y + 0.12, h.z - 0.14), 0.16)], 14, wood);
    b.tapered(&[(h - Vec3::Z * 0.34, 0.10), (h + Vec3::Z * 0.05, 0.10)], 14, BRASS);
    // A compass on top, lit from within.
    b.tapered(&[(vec3(0.0, h.y + 0.12, h.z - 0.14), 0.16), (vec3(0.0, h.y + 0.16, h.z - 0.14), 0.17), (vec3(0.0, h.y + 0.17, h.z - 0.14), 0.12)], 18, BRASS);
    b.seat(vec3(-0.85, f, h.z - 0.42), vec3(0.85, f + 2.0, h.z + 0.12));
    // A shelf on the pedestal with somebody's glasses.
    b.block(vec3(0.16, f + 0.98, h.z - 0.34), vec3(0.62, f + 1.01, h.z - 0.02), wood);
    for s in [0.30f32, 0.42] {
        let m = vec3(s, f + 1.055, h.z - 0.30);
        b.tapered(&[(m, 0.044), (m + Vec3::Z * 0.10, 0.040), (m + Vec3::Z * 0.13, 0.026), (m + Vec3::Z * 0.20, 0.028)], 12, RIB);
        b.tapered(&[(m - Vec3::Z * 0.002, 0.040), (m, 0.046)], 12, BRASS);
    }
    b.block(vec3(0.30, f + 1.045, h.z - 0.21), vec3(0.42, f + 1.065, h.z - 0.17), BRASS);
    b.mover = Mover::Wheel;
    let ring = |r: f32| -> Vec<Vec3> { (0..=40).map(|i| i as f32 / 40.0 * TAU).map(|a| h + vec3(a.cos() * r, a.sin() * r, 0.0)).collect() };
    b.pipe(&ring(0.62), 0.036, 10, wood);
    b.pipe(&ring(0.665), 0.012, 8, BRASS);
    b.pipe(&ring(0.575), 0.012, 8, BRASS);
    b.tapered(&[(h - Vec3::Z * 0.06, 0.12), (h + Vec3::Z * 0.06, 0.12), (h + Vec3::Z * 0.09, 0.06)], 18, BRASS);
    for k in 0..8 {
        let a = k as f32 / 8.0 * TAU + PI * 0.5;
        let way = vec3(a.cos(), a.sin(), 0.0);
        b.tapered(&[(0.08, 0.022), (0.30, 0.028), (0.56, 0.020), (0.68, 0.020), (0.72, 0.028), (0.80, 0.030), (0.89, 0.018)].map(|(t, r)| (h + way * t, r)), 10, wood);
        if k == 0 {
            // The spoke that stands upright when the ship runs straight.
            b.tapered(&[(h + way * 0.74, 0.034), (h + way * 0.78, 0.034)], 10, BRASS);
        }
    }
    b.mover = Mover::Still;
}

/// The table with the three worlds, and a bead of light where the ship is.
fn helm_table(b: &mut Build, wood: Paint) {
    let t = TABLE;
    let up = |r: &[(f32, f32)]| -> Vec<(Vec3, f32)> { r.iter().map(|(y, r)| (t + Vec3::Y * *y, *r)).collect() };
    b.tapered(&up(&[(0.0, 0.62), (0.08, 0.62), (0.12, 0.30), (0.72, 0.24), (0.86, 0.95)]), 28, wood);
    b.tapered(&up(&[(0.84, 1.18), (0.94, 1.22), (0.955, 1.22)]), 40, wood);
    b.tapered(&up(&[(0.935, 1.225), (0.965, 1.23), (0.968, 1.19)]), 40, BRASS);
    b.tapered(&up(&[(0.9, 1.16), (0.972, 1.16)]), 40, Paint::new([0.010, 0.014, 0.020], 0.42, 0.0, Skin::Plain));
    b.seat(t - vec3(1.12, 0.0, 1.12), t + vec3(1.12, 1.3, 1.12));
    let top = |p: Vec3| p.with_y(t.y + 0.976);
    let skins = [Skin::Planet, Skin::Moon, Skin::Ember];
    let colors = [vec3(0.45, 0.85, 1.0), vec3(0.9, 0.9, 0.85), vec3(1.0, 0.35, 0.08)];
    for (i, (m, r)) in GLOBES.into_iter().enumerate() {
        // It floats over a small ring in the glass.
        b.ball(m, r, [40, 150][(i == 0) as usize], Paint { rough: 0.45, skin: skins[i], ..Paint::lamp([0.5, 0.5, 0.5], 1.0) });
        let hoop = |r: f32| -> Vec<Vec3> { (0..=28).map(|k| k as f32 / 28.0 * TAU).map(|a| top(m) + vec3(a.cos() * r, 0.004, a.sin() * r)).collect() };
        b.pipe(&hoop(r * 0.75), 0.006, 6, BRASS);
        b.pipe(&hoop(r * 0.55), 0.004, 6, Paint::lamp(colors[i].to_array(), 5.0));
        b.lamps.push(Lamp { pos: m, color: colors[i] * (0.4 + r * 6.0), facing: Vec3::ZERO, shines_on_all: false });
        // The ways between them, let into the glass.
        let n = GLOBES[(i + 1) % 3];
        let way = (n.0 - m).with_y(0.0).normalize();
        b.pipe(&[top(m) + way * r * 0.75, top(n.0) - way * n.1 * 0.75], 0.003, 5, BRASS);
    }
    b.mover = Mover::Bead;
    let m = bead(0, 0, 0.0).as_vec3();
    b.tapered(&[(-0.022f32, 0.004f32), (-0.014, 0.018), (0.0, 0.024), (0.014, 0.018), (0.022, 0.004)].map(|(y, r)| (m + Vec3::Y * y, r)), 12, Paint::lamp([1.0, 0.46, 0.13], 16.0));
    b.mover = Mover::Still;
}

/// A slanted desk under the windows on the dark side, asleep but for a few small lights.
fn helm_desk(b: &mut Build, green: Paint) {
    let f = HELM_FLOOR;
    let mut dice = Dice(44);
    let small = [[0.25f32, 1.0, 0.5], WARM, PALE, [1.0, 0.16, 0.05]];
    {
        let (p, q) = (vec3(-9.25, f, TABLE.z - 4.6), vec3(-9.25, f, TABLE.z + 1.6));
        let (along, inward) = (Vec3::Z, Vec3::X);
        let long = p.distance(q);
        let n = 4;
        for k in 0..n {
            let (a, e) = (p + along * (k as f32 * long / n as f32 + 0.04), p + along * ((k + 1) as f32 * long / n as f32 - 0.04));
            // A box with a top that leans towards whoever stands there.
            let ring = |m: Vec3| [m, m + inward * 0.62, m + inward * 0.72 + Vec3::Y * 0.78, m + inward * 0.05 + Vec3::Y * 0.98];
            b.solid(&[ring(a), ring(e)], if k % 2 == 0 { RIB } else { green });
            let at = |u: f32, v: f32| a.lerp(e, u) + inward * (0.05 + 0.67 * v) + Vec3::Y * (0.985 - 0.2 * v);
            let mut plate = |u0: f32, v0: f32, u1: f32, v1: f32, paint: Paint| {
                let c = [at(u0, v0), at(u1, v0), at(u1, v1), at(u0, v1)].map(|c| c + Vec3::Y * 0.006);
                let normal = (c[1] - c[0]).cross(c[2] - c[0]);
                if normal.y > 0.0 { b.face(&c, paint) } else { b.face(&[c[3], c[2], c[1], c[0]], paint) }
            };
            plate(0.08, 0.10, 0.60, 0.72, Paint::new([0.008, 0.012, 0.014], 0.15, 0.0, Skin::Plain));
            for i in 0..4 {
                for j in 0..4 {
                    let (u, v) = (0.68 + i as f32 * 0.07, 0.16 + j as f32 * 0.16);
                    let on = dice.roll() < 0.3;
                    let color = small[(dice.roll() * 3.99) as usize];
                    plate(u, v, u + 0.035, v + 0.06, if on { Paint::lamp(color, 5.0) } else { STEEL });
                }
            }
        }
        b.seat(p, q + vec3(0.75, 1.0, 0.0));
    }
}

/// Light in the lift's cabin: its own lamp, and through the glass a good part of the planet's.
pub const CABIN_ROOM: u8 = 4;

/// The platform at the bow tower: a corner on the deck, and the one across.
fn floors() -> [[Vec3; 2]; 2] {
    let t = lift_end(lift::LIFT);
    let x = t.x + 1.46;
    [[vec3(x, t.y, -421.0), vec3(x + 16.0, t.y, -400.0)], [vec3(6.0, t.y, -421.0), vec3(x, t.y, -409.2)]]
}

/// Middle of a cabin's floor at the far end.
fn lift_end(line: usize) -> Vec3 {
    *lift::path(line).last().unwrap()
}

/// High up under the main cable, with the whole ship below.
fn platform(b: &mut Build) {
    let t = lift_end(lift::LIFT);
    let [wing, strip] = floors();
    b.room = 0;
    for [a, e] in [wing, strip] {
        b.size = Size::Large;
        b.sheet(a, Vec3::Z * (e.z - a.z), Vec3::X * (e.x - a.x), &[], 1.4, FLOOR);
        b.block(a - Vec3::Y * 0.45, e - Vec3::Y * 0.02, DARK);
        b.wall(a - Vec3::Y * 0.45, e);
        // Joists.
        let n = ((e.x - a.x) / 4.0).round();
        for k in 0..=n as usize {
            let x = a.x + 0.3 + (e.x - a.x - 0.6) * k as f32 / n;
            b.beam(vec3(x, a.y - 0.75, a.z), vec3(x, a.y - 0.75, e.z), 0.25, 0.6, Vec3::Y, STEEL);
        }
        b.decks.push(Deck { low: [a.x as f64, a.z as f64], high: [e.x as f64, e.z as f64], height: t.y as f64 });
    }
    let r = lift::HALF + 0.27;
    b.decks.push(Deck { low: [(t.x - r) as f64, (t.z - r) as f64], high: [(t.x + r) as f64, (t.z + r) as f64], height: t.y as f64 });
    // Held up from the tower's leg.
    b.size = Size::Hull;
    for (x, foot) in [(9.0f32, 17.5f32), (t.x + 4.0, 22.0), (wing[1].x - 2.0, 25.5)] {
        b.beam(vec3(foot, t.y - 22.0, -422.5), vec3(x, t.y - 1.0, if x > t.x { -402.0 } else { -410.0 }), 0.9, 0.9, Vec3::X, STEEL);
    }

    // The rail runs all round, but for the way into the lift.
    let door = [lift::HALF + 0.1, -lift::HALF - 0.1].map(|z| t.z + z);
    let x = wing[0].x + 0.08;
    let p = |x: f32, z: f32| vec3(x, t.y, z);
    let edge = [
        p(x, door[0]), p(x, wing[1].z - 0.1), p(wing[1].x - 0.1, wing[1].z - 0.1), p(wing[1].x - 0.1, wing[0].z + 0.1),
        p(strip[0].x + 0.1, strip[0].z + 0.1), p(strip[0].x + 0.1, strip[1].z - 0.1), p(x, strip[1].z - 0.1), p(x, door[1]),
    ];
    let mut k = 0;
    for w in edge.windows(2) {
        let (a, e) = (w[0], w[1]);
        b.size = Size::Large;
        // Slender, to look over and through.
        for (h, r) in [(0.36f32, 0.006f32), (0.70, 0.006), (1.04, 0.021)] {
            b.pipe(&[a + Vec3::Y * h, e + Vec3::Y * h], r, 8, if h > 1.0 { BRASS } else { STEEL });
        }
        b.beam(a + Vec3::Y * 0.04, e + Vec3::Y * 0.04, 0.05, 0.08, Vec3::Y, FRAME);
        let n = (a.distance(e) / 2.7).round().max(1.0);
        for i in 0..=n as usize {
            let m = a.lerp(e, i as f32 / n);
            b.beam(m, m + Vec3::Y * 1.04, 0.045, 0.045, Vec3::X, RIB);
            k += 1;
            if k % 3 == 1 {
                // Low lamps on the posts, shining on the deck.
                let inward = (p((wing[0].x + wing[1].x) * 0.5, -411.0) - m).with_y(0.0).normalize() * 0.09;
                let c = m + inward * 0.5 + Vec3::Y * 0.2;
                b.block(c - vec3(0.05, 0.04, 0.05), c + vec3(0.05, 0.04, 0.05), Paint::lamp(WARM, 16.0));
                b.lamps.push(Lamp { pos: c + inward * 3.0, color: Vec3::from(WARM) * 7.0, facing: Vec3::ZERO, shines_on_all: k % 2 == 0 });
            }
        }
        // Nobody climbs over it.
        let grow = vec3(0.08, 0.0, 0.08);
        b.rails.push(Solid { low: (a.min(e) - grow - Vec3::Y).as_dvec3(), high: (a.max(e) + grow + Vec3::Y * 9.0).as_dvec3() });
    }
    b.nets.push(Solid { low: (strip[0] - vec3(2.0, 0.0, 2.0)).as_dvec3(), high: (wing[1] + vec3(2.0, 9.0, 2.0)).as_dvec3() });

    b.size = Size::Small;
    telescope(b, vec3(t.x + 11.6, t.y, -401.2), vec3(-0.16, -0.36, 0.92));
    // A bench that looks back along the ship.
    let (x0, x1, z) = (t.x + 4.6, t.x + 9.4, -409.6);
    b.crate_(vec3(x0 + 0.4, t.y, z), vec3(x1 - 0.4, t.y + 0.36, z + 0.5), RIB);
    b.block(vec3(x0, t.y + 0.36, z - 0.15), vec3(x1, t.y + 0.5, z + 0.65), CLOTH);
    b.block(vec3(x0 - 0.02, t.y + 0.33, z - 0.17), vec3(x1 + 0.02, t.y + 0.37, z + 0.67), BRASS);
    b.seat(vec3(x0, t.y, z - 0.15), vec3(x1, t.y + 0.7, z + 0.65));
    // A lit door in the tower's leg, shut.
    let (x, z) = (21.4f32, -421.3f32);
    b.block(vec3(x - 1.1, t.y, z - 1.5), vec3(x + 1.1, t.y + 2.7, z + 0.05), FRAME);
    b.block(vec3(x - 0.75, t.y + 0.1, z), vec3(x + 0.75, t.y + 2.3, z + 0.08), LOWER);
    b.block(vec3(x - 0.3, t.y + 1.45, z + 0.07), vec3(x + 0.3, t.y + 1.95, z + 0.1), Paint::lamp(WARM, 5.0));
    b.wall(vec3(x - 1.1, t.y, z - 1.5), vec3(x + 1.1, t.y + 2.7, z + 0.1));
}

/// What keeps people in the bay, however high they jump.
pub fn rail() -> Solid {
    let (low, high) = (vec3(SIDE - 1.6, -1.0, -MOUTH - 1.0), vec3(SIDE + 20.0, LINTEL, MOUTH + 1.0));
    Solid { low: low.as_dvec3(), high: high.as_dvec3() }
}

/// Glass, which light passes and people do not.
pub fn glass() -> Solid {
    let (low, high) = (vec3(GALLERY_HIGH.x - 0.65, 0.0, WINDOW[0]), vec3(SIDE, WINDOW[3], WINDOW[2]));
    Solid { low: low.as_dvec3(), high: high.as_dvec3() }
}

/// The same two openings for the shader, which mirrors them in the deck: z, y, z, y.
pub const PANES: [[f32; 4]; 2] = [[-MOUTH, 0.0, MOUTH, LINTEL], WINDOW];

/// Openings that the planet and the sun shine in through: a corner and two sides.
/// Last, how much of the sunlight on the deck behind them comes back up: more than it should in the window hall, which
/// has little else to warm it.
pub fn openings() -> [(Vec3, Vec3, Vec3, f32); 2] {
    [
        (vec3(SIDE, 0.0, -MOUTH), Vec3::Y * LINTEL, Vec3::Z * 2.0 * MOUTH, 0.35),
        (vec3(SIDE, WINDOW[1], WINDOW[0]), Vec3::Y * (WINDOW[3] - WINDOW[1]), Vec3::Z * (WINDOW[2] - WINDOW[0]), 1.1),
    ]
}
