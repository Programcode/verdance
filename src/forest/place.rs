//! Where every plant stands.
//!
//! The planet is split into cells on a cube, and each layer of the forest has its own fine
//! lattice inside them. One lattice square holds at most one plant, and everything about it
//! comes from a hash of the square, so a tree is always the same tree at the same spot. Lower
//! layers know about the giants above them: they stay out of trunks and grow darker in shade.

use super::mood::Moods;
pub use super::mood::{Kin, Room};
use crate::flora::{Flora, Kind};
use crate::shadow::Glow;
use crate::planet::{PLANET_RADIUS, Planet, Surface, east_north_up};
use bytemuck::{Pod, Zeroable};
use glam::{DVec2, DVec3, Quat, Vec3, Vec4};
use std::collections::HashMap;
use std::f64::consts::FRAC_PI_4;

/// What placement needs to know about one plant shape.
#[derive(Clone, Debug)]
pub struct Plant {
    pub kind: Kind,
    pub height: f32,
    pub crown_radius: f32,
    pub trunk_radius: f32,
    /// Steepest ground it stands on, as rise over run.
    pub max_slope: f32,
    /// Places under big branches where vines hang, in plant space.
    pub attach: Vec<Vec3>,
    /// Its own lights: position in plant space and reach.
    pub lamps: Vec<Vec4>,
    pub light: Vec3,
}

/// One plant on the GPU. Must match `Plant` in `shaders/forest_common.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Instance {
    /// Relative to the cell origin, world axes.
    pub pos: [f32; 3],
    /// Turn around its own axis (low 16 bits) and scale in 1/4096 (high 16 bits).
    pub yaw_scale: u32,
    /// Its up direction, octahedral, two snorm16.
    pub up: u32,
    /// Shape (low 12 bits), sky it can see (8 bits), random (12 bits).
    pub shape_sky_random: u32,
    /// Colour multiplier, 128 is 1.0. Last byte: how far it is drawn, 0 is 0.3 of its kind's range.
    pub tint: u32,
    /// Filled in on upload.
    pub cell: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct CellId {
    pub layer: u8,
    pub face: u8,
    pub x: u32,
    pub y: u32,
}

pub struct Layer {
    /// Cube subdivision of a streamed cell. Level 14 is about 610 m, each level halves it.
    pub cell: u32,
    /// Cube subdivision with room for one plant per square. Level 19 is about 19 m.
    pub lattice: u32,
    /// Metres at which the last plant of this layer is gone.
    pub range: f64,
    /// Tallest thing in the layer in metres, for culling.
    pub tallest: f64,
}

pub const CANOPY: usize = 0;
pub const MID: usize = 1;
pub const SHRUB: usize = 2;
pub const HERB: usize = 3;
pub const GRASS: usize = 4;
pub const HANGING: usize = 5;

pub const LAYERS: [Layer; 6] = [
    Layer { cell: 14, lattice: 19, range: 9000.0, tallest: 90.0 },
    Layer { cell: 16, lattice: 20, range: 1300.0, tallest: 30.0 },
    Layer { cell: 18, lattice: 22, range: 190.0, tallest: 8.0 },
    Layer { cell: 19, lattice: 23, range: 90.0, tallest: 3.0 },
    Layer { cell: 19, lattice: 24, range: 46.0, tallest: 2.0 },
    Layer { cell: 16, lattice: 19, range: 330.0, tallest: 75.0 },
];

/// Metres at which the last plant of this kind is gone.
pub fn kind_range(kind: Kind) -> f64 {
    let layer = match kind {
        Kind::Canopy => CANOPY,
        Kind::Midstorey | Kind::TreeFern | Kind::Pipes => MID,
        Kind::Vine | Kind::Beard => HANGING,
        Kind::Moss | Kind::Carpet | Kind::Fungus | Kind::Water => HERB,
        Kind::Giant => return 520.0,
        Kind::Beacon => return 900.0,
        Kind::Grass | Kind::Straw => GRASS,
        _ => SHRUB,
    };
    LAYERS[layer].range
}

/// Metres no single cliff or spire rises above the ground beside it.
const CLIFF: f64 = 3000.0;

/// Ground heights in the middle of the squares one layer's last search looked at. The next search, a few steps on, wants
/// nearly all of them again. Working them all out cost up to 40 ms in the first frame off the ground after a long walk.
pub type Heights = HashMap<(u8, i64, i64), f64>;

/// A cell filled with plants, ready to upload.
pub struct Patch {
    pub id: CellId,
    pub origin: DVec3,
    /// Bounding sphere around `origin`.
    pub radius: f64,
    pub plants: Vec<Instance>,
    /// Lights its plants carry.
    pub glows: Vec<Glow>,
}

/// A tree big enough to walk into.
#[derive(Clone, Copy, Debug)]
pub struct Trunk {
    pub base: DVec3,
    pub radius: f32,
    pub height: f32,
}

#[derive(Clone, Copy)]
struct Giant {
    base: DVec3,
    dir: DVec3,
    shape: usize,
    scale: f32,
    yaw: f32,
    hash: u64,
    slope: f32,
    up: Vec3,
    /// 1 at the edge of a river, 0 away from it.
    shore: f32,
    /// How heavily moss hangs on it, 0 to 1.
    mossy: f32,
}

const FACES: [(DVec3, DVec3, DVec3); 6] = [
    (DVec3::X, DVec3::Y, DVec3::Z),
    (DVec3::NEG_X, DVec3::Z, DVec3::Y),
    (DVec3::Y, DVec3::Z, DVec3::X),
    (DVec3::NEG_Y, DVec3::X, DVec3::Z),
    (DVec3::Z, DVec3::X, DVec3::Y),
    (DVec3::NEG_Z, DVec3::Y, DVec3::X),
];

/// Direction of a point on a cube face, `u` and `v` in lattice squares at `level`.
pub(super) fn cube_dir(face: u8, level: u32, u: f64, v: f64) -> DVec3 {
    let n = (1u64 << level) as f64;
    let (axis, a, b) = FACES[face as usize];
    let s = ((u / n * 2.0 - 1.0) * FRAC_PI_4).tan();
    let t = ((v / n * 2.0 - 1.0) * FRAC_PI_4).tan();
    (axis + a * s + b * t).normalize()
}

/// Face and position on it in lattice squares at `level`.
pub(super) fn cube_uv(dir: DVec3, level: u32) -> (u8, f64, f64) {
    let mut face = 0;
    let mut best = f64::MIN;
    for (i, (axis, _, _)) in FACES.iter().enumerate() {
        let d = dir.dot(*axis);
        if d > best {
            best = d;
            face = i;
        }
    }
    let (axis, a, b) = FACES[face];
    let n = (1u64 << level) as f64;
    let w = dir.dot(axis);
    let u = ((dir.dot(a) / w).atan() / FRAC_PI_4 + 1.0) * 0.5 * n;
    let v = ((dir.dot(b) / w).atan() / FRAC_PI_4 + 1.0) * 0.5 * n;
    (face as u8, u, v)
}

/// Edge of a lattice square at `level`, in metres, at the middle of a face.
pub fn square_size(level: u32) -> f64 {
    PLANET_RADIUS * FRAC_PI_4 * 2.0 / (1u64 << level) as f64
}

fn mix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

pub(super) struct Rng(u64);
impl Rng {
    pub(super) fn at(salt: u64, face: u8, level: u32, x: u32, y: u32) -> Self {
        Rng(mix64(mix64(salt << 40 | (face as u64) << 8 | level as u64) ^ ((x as u64) << 32 | y as u64)))
    }
    pub(super) fn bits(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        mix64(self.0)
    }
    pub(super) fn unit(&mut self) -> f32 {
        (self.bits() >> 40) as f32 / (1u64 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.unit()
    }
}

/// Smooth noise 0..1 over the planet's surface with features about `wavelength` metres wide.
pub(super) fn patches(dir: DVec3, wavelength: f64, salt: u64) -> f32 {
    let p = dir * (PLANET_RADIUS / wavelength);
    let base = p.floor();
    let f = p - base;
    let f = f * f * (DVec3::splat(3.0) - 2.0 * f);
    let (x, y, z) = (base.x as i64, base.y as i64, base.z as i64);
    let corner = |dx: i64, dy: i64, dz: i64| {
        let h = mix64(
            (x + dx) as u64
                ^ ((y + dy) as u64).rotate_left(21)
                ^ ((z + dz) as u64).rotate_left(42)
                ^ salt.wrapping_mul(0xd6e8_feb8_6659_fd93),
        );
        (h >> 40) as f64 / (1u64 << 24) as f64
    };
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let plane = |dz| {
        lerp(
            lerp(corner(0, 0, dz), corner(1, 0, dz), f.x),
            lerp(corner(0, 1, dz), corner(1, 1, dz), f.x),
            f.y,
        )
    };
    lerp(plane(0), plane(1), f.z) as f32
}

pub(super) fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn pack_up(n: Vec3) -> u32 {
    let s = n.x.abs() + n.y.abs() + n.z.abs();
    let (mut x, mut y) = (n.x / s, n.y / s);
    if n.z < 0.0 {
        (x, y) = ((1.0 - y.abs()) * x.signum(), (1.0 - x.abs()) * y.signum());
    }
    let q = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16 as u16 as u32;
    q(x) | q(y) << 16
}

fn unpack_up(v: u32) -> Vec3 {
    let f = |v: u32| (v as u16 as i16) as f32 / 32767.0;
    let (x, y) = (f(v), f(v >> 16));
    let z = 1.0 - x.abs() - y.abs();
    if z < 0.0 {
        return Vec3::new((1.0 - y.abs()) * x.signum(), (1.0 - x.abs()) * y.signum(), z).normalize();
    }
    Vec3::new(x, y, z).normalize()
}

fn pack_tint(c: Vec3, late: f32) -> u32 {
    let q = |v: f32| (v * 128.0).round().clamp(0.0, 255.0) as u32;
    q(c.x) | q(c.y) << 8 | q(c.z) << 16 | ((late * 255.0) as u32) << 24
}

/// The turn that takes plant space (+Y up) to the world. Must match `plant_rotation` in WGSL.
pub fn plant_rotation(up: Vec3, yaw: f32) -> Quat {
    Quat::from_rotation_arc(Vec3::Y, up) * Quat::from_rotation_y(yaw)
}

/// Every shape flora built, in species order.
pub fn plants(flora: &Flora) -> Vec<Plant> {
    let of = |s: &crate::flora::Species| {
        let (kind, trunk_radius, max_slope, light) = (s.kind, s.trunk_radius, s.max_slope, Vec3::from(s.light));
        (s.variants.iter())
            .map(move |v| Plant {
                kind,
                height: v.height,
                crown_radius: v.radius,
                trunk_radius,
                max_slope,
                attach: v.attach.iter().map(|p| Vec3::from(*p)).collect(),
                lamps: v.lamps.iter().map(|p| Vec4::from(*p)).collect(),
                light,
            })
            .collect::<Vec<_>>()
    };
    flora.species.iter().flat_map(of).collect()
}

/// A giant with a chosen place, to frame the view from the landing spot.
struct Hero {
    dir: DVec3,
    face: u8,
    square: (u32, u32),
    shape: usize,
    scale: f32,
    yaw: f32,
    /// Added to its up direction.
    lean: Vec3,
    shore: f32,
}

/// Metres towards the landmark and to the right of the landing spot, which canopy shape, scale,
/// and how far it is turned, in radians. The scripted walk is planned round their places and sizes.
/// Two dark trunks close by hold the summit between them, and the rows behind step back
/// towards the river so the eye has something to travel along.
const HEROES: [(f64, f64, usize, f32, f32); 8] = [
    (25.0, -15.5, 1, 1.12, 0.0),
    (40.0, 20.5, 4, 1.08, 2.4),
    // Placed and turned so that its leaves clear both the moon and the tip of the summit.
    (47.0, -28.0, 4, 1.02, 3.625),
    (57.0, 40.5, 0, 1.1, 7.2),
    (21.0, 47.0, 2, 1.05, 9.6),
    (-6.0, -31.0, 0, 1.08, 12.0),
    (-30.0, 16.0, 4, 1.1, 14.4),
    (76.0, 52.0, 2, 1.0, 16.8),
];
/// Places with a view of the landmark to keep open: metres towards it and to the right of the
/// landing spot, and half the width of the gap.
const VIEWS: [(f64, f64, f64); 2] = [(0.0, 0.0, 15.0), (30.0, 28.0, 9.0)];
/// Chosen pieces near the landing that give the ground something to walk towards: metres ahead
/// and to the right, kind, which shape, scale, and where its long side points, in degrees from
/// straight ahead to the right.
const PROPS: [(f64, f64, Kind, usize, f32, f32); 21] = [
    // A fallen giant along the river bank: low in the landing view, across the walk.
    (47.0, -4.0, Kind::Giant, 2, 0.85, 212.0),
    (41.0, 2.5, Kind::Boulder, 3, 1.1, 30.0),
    // An arch of roots under the trees, off to the side of the summit.
    (44.0, 43.0, Kind::Giant, 0, 1.0, 112.0),
    // Crimson lanterns at the river's edge, against the foot of the wall.
    (57.0, 9.0, Kind::Beacon, 0, 1.0, 0.0),
    (41.5, 27.5, Kind::Boulder, 0, 1.2, 0.0),
    (21.0, -9.5, Kind::Boulder, 2, 1.8, 120.0),
    (27.0, 12.5, Kind::Log, 0, 1.5, 150.0),
    // Roots that loop over the bank into the water.
    (36.0, 20.0, Kind::Giant, 1, 0.26, 15.0),
    (33.0, 11.0, Kind::Giant, 0, 0.22, 335.0),
    // Driftwood and stones the river left along its edge, some reaching out over it.
    (33.0, -2.0, Kind::Log, 1, 0.8, 24.0),
    (34.0, 0.5, Kind::Log, 2, 0.45, 75.0),
    (36.0, 17.0, Kind::Log, 2, 0.9, 340.0),
    (31.0, -15.0, Kind::Log, 0, 0.7, 50.0),
    (35.0, 7.0, Kind::Boulder, 1, 0.55, 40.0),
    (33.6, 8.4, Kind::Boulder, 3, 0.30, 100.0),
    (36.0, 9.3, Kind::Boulder, 2, 0.24, 10.0),
    (30.0, -7.0, Kind::Boulder, 0, 0.42, 70.0),
    (31.2, -8.6, Kind::Boulder, 1, 0.26, 200.0),
    (37.0, 21.5, Kind::Boulder, 3, 0.65, 160.0),
    (24.0, 4.0, Kind::Boulder, 2, 0.28, 0.0),
    (26.0, -3.5, Kind::Log, 1, 0.35, 110.0),
];
/// The bank across the river, which the landing looks at. Trees as in `HEROES`, then how far they lean
/// ahead and to the right: a tall one either side of the far summit, one at the end of the left shore,
/// and two that have tipped out over the water.
const FAR_TREES: [(f64, f64, usize, f32, f32, (f32, f32)); 5] = [
    (126.3, 61.9, 2, 1.22, 1.0, (0.0, 0.04)),
    (81.9, 128.2, 6, 1.20, 4.0, (-0.05, 0.0)),
    (275.0, -121.8, 2, 1.36, 2.0, (0.0, 0.0)),
    (130.0, 40.4, 4, 0.62, 0.6, (-0.20, -0.85)),
    (85.7, 103.9, 0, 0.72, 3.0, (-0.23, -0.30)),
];
/// Pieces as in `PROPS` on that bank: a giant that fell into the river and an arch of roots to look into.
const FAR_PROPS: [(f64, f64, Kind, usize, f32, f32); 2] = [
    (97.1, 85.0, Kind::Giant, 3, 0.8, 260.0),
    (103.6, 76.4, Kind::Giant, 0, 1.2, 111.0),
];
/// Gaps in its roof that let the sky and the trees behind show: metres ahead, to the right, and half width.
const GAPS: [(f64, f64, f64); 2] = [(177.0, 53.0, 12.0), (108.4, 132.7, 8.0)];
/// Up to here from the landing the banks are laid out by hand, metres.
const NEAR_BANK: f64 = 95.0;
/// Metres other giants keep away from a chosen one.
const HERO_ROOM: f64 = 15.0;

/// One of `PROPS` where it really came to lie.
struct Prop {
    dir: DVec3,
    /// Where its long side points, along the ground.
    along: DVec3,
    kind: Kind,
    shape: usize,
    scale: f32,
}

pub struct Placement {
    pub plants: Vec<Plant>,
    props: Vec<Prop>,
    heroes: Vec<Hero>,
    by_kind: Vec<(Kind, Vec<usize>)>,
    landing: DVec3,
    to_landmark: DVec3,
    right: DVec3,
    moods: Moods,
}

/// Small plants spread from a parent, so they stand in clumps with gaps between.
struct Clump {
    /// Its middle, in lattice squares.
    mid: DVec2,
    /// 0 in the middle, about 1 where the next clump begins.
    off: f32,
    /// How close its plants crowd together.
    pull: f64,
    /// What its plants have in common, each 0 to 1.
    pick: f32,
    tall: f32,
    dry: f32,
    dark: f32,
}

/// Canopy squares between two giants, at least. About 5 m.
const TRUNK_ROOM: f64 = 0.26;

/// Where the giant of a square stands, in squares, and the chance it needs to grow. Anywhere in its square when `free`:
/// if the edges stay empty they line up, and from the air the forest is an orchard.
fn foothold(rng: &mut Rng, free: f32, x: u32, y: u32) -> (DVec2, f32) {
    let edge = 0.14 * (1.0 - free);
    let (u, v) = (rng.range(edge, 1.0 - edge), rng.range(edge, 1.0 - edge));
    (DVec2::new(x as f64 + u as f64, y as f64 + v as f64), rng.unit())
}

/// The clump nearest to a spot on the lattice.
fn clump(face: u8, level: u32, at: DVec2) -> Clump {
    const WIDE: f64 = 3.2;
    let square = (at / WIDE).floor();
    let mut best = (f64::MAX, DVec2::ZERO, Rng(0));
    for i in 0..9 {
        let s = square + DVec2::new((i % 3) as f64 - 1.0, (i / 3) as f64 - 1.0);
        let mut rng = Rng::at(200, face, level, s.x as i64 as u32, s.y as i64 as u32);
        let mid = (s + DVec2::new(rng.unit() as f64, rng.unit() as f64)) * WIDE;
        let d = mid.distance_squared(at);
        if d < best.0 {
            best = (d, mid, rng);
        }
    }
    let (d, mid, mut rng) = best;
    Clump {
        mid,
        off: (d.sqrt() / (WIDE * 0.75)) as f32,
        pull: rng.range(0.15, 0.6) as f64,
        pick: rng.unit(),
        tall: rng.unit(),
        dry: rng.unit(),
        dark: rng.unit(),
    }
}

/// One kind of plant in a layer: how likely a free square grows it when everything suits.
struct Rule {
    kind: Kind,
    chance: f32,
    /// How much of the ground its patches cover, 1 for everywhere.
    share: f32,
    patch: f64,
    /// Sky visibility it wants, 0 deep shade to 1 open.
    light: (f32, f32),
    scale: (f32, f32),
    /// How far it leans with the slope instead of growing straight up.
    lean: f32,
}

const MID_RULES: &[Rule] = &[
    Rule { kind: Kind::Giant, chance: 0.005, share: 1.0, patch: 90.0, light: (0.0, 1.0), scale: (0.8, 1.15), lean: 0.6 },
    Rule { kind: Kind::Beacon, chance: 0.0012, share: 0.5, patch: 300.0, light: (0.3, 1.0), scale: (0.85, 1.1), lean: 0.0 },
    Rule { kind: Kind::TreeFern, chance: 0.55, share: 0.45, patch: 70.0, light: (0.0, 1.0), scale: (0.6, 1.25), lean: 0.15 },
    Rule { kind: Kind::Midstorey, chance: 0.75, share: 0.9, patch: 120.0, light: (0.0, 1.0), scale: (0.55, 1.25), lean: 0.1 },
];
const SHRUB_RULES: &[Rule] = &[
    Rule { kind: Kind::Log, chance: 0.014, share: 1.0, patch: 50.0, light: (0.0, 0.9), scale: (0.8, 1.9), lean: 1.0 },
    Rule { kind: Kind::Boulder, chance: 0.034, share: 0.5, patch: 45.0, light: (0.0, 1.0), scale: (0.5, 2.6), lean: 0.8 },
    Rule { kind: Kind::Accent, chance: 0.3, share: 0.16, patch: 26.0, light: (0.2, 1.0), scale: (0.7, 1.3), lean: 0.3 },
    Rule { kind: Kind::Shrub, chance: 0.4, share: 0.42, patch: 22.0, light: (0.0, 1.0), scale: (0.7, 1.2), lean: 0.2 },
    Rule { kind: Kind::Broadleaf, chance: 0.75, share: 0.65, patch: 17.0, light: (0.0, 1.0), scale: (0.7, 1.7), lean: 0.3 },
    Rule { kind: Kind::Fern, chance: 0.75, share: 0.7, patch: 14.0, light: (0.0, 0.9), scale: (0.9, 1.7), lean: 0.4 },
];
const HERB_RULES: &[Rule] = &[
    Rule { kind: Kind::Fungus, chance: 0.45, share: 0.5, patch: 8.0, light: (0.0, 0.35), scale: (0.6, 1.4), lean: 0.4 },
    Rule { kind: Kind::Fern, chance: 0.8, share: 0.8, patch: 9.0, light: (0.0, 1.0), scale: (0.4, 1.0), lean: 0.5 },
    Rule { kind: Kind::Broadleaf, chance: 0.6, share: 0.6, patch: 7.0, light: (0.0, 1.0), scale: (0.3, 0.75), lean: 0.5 },
    Rule { kind: Kind::Moss, chance: 0.3, share: 0.7, patch: 11.0, light: (0.0, 0.8), scale: (0.6, 1.5), lean: 1.0 },
];
const GRASS_RULES: &[Rule] = &[
    Rule { kind: Kind::Carpet, chance: 1.0, share: 0.95, patch: 6.0, light: (0.0, 1.0), scale: (0.6, 2.1), lean: 1.0 },
    Rule { kind: Kind::Grass, chance: 0.95, share: 0.72, patch: 8.0, light: (0.25, 1.0), scale: (0.55, 1.5), lean: 0.6 },
    Rule { kind: Kind::Moss, chance: 0.25, share: 0.5, patch: 5.0, light: (0.0, 0.7), scale: (0.4, 0.9), lean: 1.0 },
];

/// The same layers where the climb into the high ranges has begun. How each kind takes to a height is in `suits`.
const HIGH_MID: &[Rule] = &[
    Rule { kind: Kind::TreeFern, chance: 0.6, share: 0.6, patch: 60.0, light: (0.0, 1.0), scale: (0.5, 1.15), lean: 0.2 },
    Rule { kind: Kind::Midstorey, chance: 1.0, share: 1.0, patch: 90.0, light: (0.0, 1.0), scale: (0.55, 1.1), lean: 0.3 },
];
const HIGH_SHRUB: &[Rule] = &[
    Rule { kind: Kind::Boulder, chance: 0.05, share: 0.6, patch: 60.0, light: (0.0, 1.0), scale: (0.4, 2.4), lean: 0.8 },
    Rule { kind: Kind::Shrub, chance: 0.6, share: 0.6, patch: 30.0, light: (0.0, 1.0), scale: (0.45, 1.0), lean: 0.3 },
    Rule { kind: Kind::Broadleaf, chance: 0.5, share: 0.5, patch: 17.0, light: (0.0, 1.0), scale: (0.6, 1.4), lean: 0.3 },
    Rule { kind: Kind::Fern, chance: 0.8, share: 0.8, patch: 14.0, light: (0.0, 1.0), scale: (0.8, 1.7), lean: 0.4 },
];
const HIGH_HERB: &[Rule] = &[
    Rule { kind: Kind::Moss, chance: 0.75, share: 0.75, patch: 13.0, light: (0.0, 1.0), scale: (0.6, 2.2), lean: 1.0 },
    Rule { kind: Kind::Grass, chance: 0.42, share: 0.75, patch: 16.0, light: (0.1, 1.0), scale: (0.9, 1.7), lean: 0.3 },
    Rule { kind: Kind::Fern, chance: 0.6, share: 0.7, patch: 9.0, light: (0.0, 1.0), scale: (0.4, 1.0), lean: 0.5 },
];
const HIGH_GRASS: &[Rule] = &[
    Rule { kind: Kind::Carpet, chance: 0.9, share: 0.9, patch: 7.0, light: (0.0, 1.0), scale: (0.6, 1.9), lean: 1.0 },
    Rule { kind: Kind::Grass, chance: 0.9, share: 0.85, patch: 11.0, light: (0.1, 1.0), scale: (0.45, 1.25), lean: 0.5 },
    Rule { kind: Kind::Moss, chance: 0.5, share: 0.6, patch: 5.0, light: (0.0, 1.0), scale: (0.4, 1.2), lean: 1.0 },
];
/// Grey-green moss that lives on fog.
const BEARD: Vec3 = Vec3::new(1.10, 1.26, 1.16);
/// Cells whose middle has climbed this far go by those.
const HIGH: f32 = 0.10;

/// How well a kind of plant does at a height in the high ranges.
fn suits(kind: Kind, climb: f32) -> f32 {
    let band = |a: f32, b: f32, c: f32, d: f32| smooth(a, b, climb) * smooth(d, c, climb);
    match kind {
        Kind::Broadleaf => 1.0 - smooth(0.18, 0.40, climb),
        Kind::TreeFern => 1.0 - smooth(0.38, 0.50, climb),
        Kind::Fern => (1.0 - 0.9 * smooth(0.46, 0.64, climb)) * smooth(0.90, 0.78, climb),
        Kind::Shrub => (0.35 + 0.65 * band(0.36, 0.50, 0.60, 0.78)) * smooth(0.90, 0.78, climb),
        Kind::Grass => band(0.44, 0.60, 0.80, 0.93),
        Kind::Moss => 0.25 + 0.75 * band(0.10, 0.25, 0.94, 1.0).max(smooth(0.74, 0.84, climb) * smooth(1.0, 0.95, climb)),
        Kind::Carpet => 1.0 - smooth(0.82, 0.96, climb),
        Kind::Boulder => 0.4 + 1.6 * smooth(0.60, 0.90, climb),
        _ => 1.0,
    }
}

impl Placement {
    pub fn new(planet: &Planet, plants: Vec<Plant>) -> Self {
        let mut by_kind: Vec<(Kind, Vec<usize>)> = Vec::new();
        for (i, p) in plants.iter().enumerate() {
            match by_kind.iter_mut().find(|(h, _)| *h == p.kind) {
                Some((_, list)) => list.push(i),
                None => by_kind.push((p.kind, vec![i])),
            }
        }
        let site = planet.site();
        let landing = site.landing.normalize();
        let to = site.landmark.normalize() - landing;
        let to_landmark = (to - landing * to.dot(landing)).normalize_or_zero();
        let right = to_landmark.cross(landing);
        let shapes = by_kind.iter().find(|(k, _)| *k == Kind::Canopy).map_or(&[][..], |(_, l)| l);
        let near = HEROES.iter().map(|&(ahead, aside, shape, scale, yaw)| (ahead, aside, shape, scale, yaw, (0.0, 0.0)));
        let heroes = (near.chain(FAR_TREES).enumerate())
            .filter(|_| !shapes.is_empty())
            .map(|(i, (ahead, aside, shape, scale, yaw, lean))| {
                let dir = (landing + (to_landmark * ahead + right * aside) / PLANET_RADIUS).normalize();
                let (face, u, v) = cube_uv(dir, LAYERS[CANOPY].lattice);
                Hero { dir, face, square: (u as u32, v as u32), shape: shapes[shape % shapes.len()], scale, yaw, lean: to_landmark.as_vec3() * lean.0 + right.as_vec3() * lean.1, shore: (i >= HEROES.len()) as u32 as f32 }
            })
            .collect();
        let props = (PROPS.iter().chain(&FAR_PROPS))
            .filter_map(|&(ahead, aside, kind, shape, scale, points)| {
                let shapes = &by_kind.iter().find(|(k, _)| *k == kind)?.1;
                // Step back towards the landing until the ground is dry, or away from it on the far bank.
                let away = f64::hypot(ahead, aside);
                let step = if away > NEAR_BANK { 2.0 } else { -2.0 };
                let dir = (0..14).find_map(|i| {
                    let k = 1.0 + i as f64 * step / away;
                    let dir = (landing + (to_landmark * ahead + right * aside) * k / PLANET_RADIUS).normalize();
                    let s = planet.surface(dir, 0.0);
                    (k > 0.3 && s.height > s.water.max(0.0) + 0.3).then_some(dir)
                })?;
                let (sin, cos) = (points as f64).to_radians().sin_cos();
                Some(Prop { dir, along: to_landmark * cos + right * sin, kind, shape: shapes[shape % shapes.len()], scale })
            })
            .collect();
        let moods = Moods::new(landing, to_landmark, right, site.landmark.normalize(), crate::trip::Sun::new(planet).at(0.0));
        Placement { plants, props, heroes, by_kind, landing, to_landmark, right, moods }
    }

    /// 0 where the landing looks, 1 in the forest beyond.
    pub fn away(&self, dir: DVec3) -> f32 {
        self.moods.away(dir)
    }

    /// The rooms of the forest within `reach` metres of `dir`, nearest first.
    pub fn rooms_about(&self, dir: DVec3, reach: f64) -> Vec<Room> {
        let mut rooms = self.moods.near(dir, reach);
        rooms.sort_by(|a, b| a.mid.distance(dir).total_cmp(&b.mid.distance(dir)));
        rooms
    }

    fn shapes(&self, kind: Kind) -> &[usize] {
        self.by_kind.iter().find(|(k, _)| *k == kind).map_or(&[], |(_, l)| l)
    }

    /// Cells of `layer` that come within `range` metres of `eye`, with the distance to each.
    pub fn cells_near(&self, planet: &Planet, layer: usize, eye: DVec3, range: f64, known: &mut Heights, out: &mut Vec<(CellId, f64)>) {
        let l = &LAYERS[layer];
        let dir = eye.normalize();
        let before = std::mem::take(known);
        // Higher than any mountain plus the range: nothing to look for.
        if eye.length() - PLANET_RADIUS - 9500.0 > range {
            return;
        }
        let n = 1i64 << l.cell;
        let (face, u, v) = cube_uv(dir, l.cell);
        let size = square_size(l.cell);
        // Nor from so high above the ground that no slope or cliff reaches up here within the range.
        let across = range + size * 0.72 + l.tallest;
        if eye.length() - PLANET_RADIUS - planet.height(dir, size.max(60.0)) > across * 4.0 + CLIFF {
            return;
        }
        // Squares shrink towards cube corners, to 0.7 at worst.
        let reach = (range / (size * 0.7)).ceil() as i64 + 1;
        let (cu, cv) = (u.floor() as i64, v.floor() as i64);
        for y in cv - reach..=cv + reach {
            for x in cu - reach..=cu + reach {
                let mid = cube_dir(face, l.cell, x as f64 + 0.5, y as f64 + 0.5);
                if mid.distance(dir) * PLANET_RADIUS - size * 0.72 > range {
                    continue;
                }
                let height = before.get(&(face, x, y)).copied().unwrap_or_else(|| planet.height(mid, size.max(60.0)));
                known.insert((face, x, y), height);
                let ground = mid * (PLANET_RADIUS + height);
                let near = (ground.distance(eye) - size * 0.72 - l.tallest).max(0.0);
                if near > range {
                    continue;
                }
                let id = if (0..n).contains(&x) && (0..n).contains(&y) {
                    CellId { layer: layer as u8, face, x: x as u32, y: y as u32 }
                } else {
                    // Over the edge of this cube face: ask the neighbour which cell this is.
                    let (f, u, v) = cube_uv(mid, l.cell);
                    let id = CellId { layer: layer as u8, face: f, x: (u as i64).clamp(0, n - 1) as u32, y: (v as i64).clamp(0, n - 1) as u32 };
                    if out.iter().any(|(o, _)| *o == id) {
                        continue;
                    }
                    id
                };
                out.push((id, near));
            }
        }
    }

    /// How open the landing spot keeps this point: 0 is clear ground, 1 is untouched forest.
    /// `view` scales the width of the gaps towards the ridge, 0 for none.
    fn wild(&self, dir: DVec3, clear: f64, grown: f64, view: f64) -> f32 {
        let off = (dir - self.landing) * PLANET_RADIUS;
        let d = off.length();
        if d > 900.0 {
            return 1.0;
        }
        let mut wild = smooth(clear as f32, grown as f32, d as f32);
        if view > 0.0 {
            for (ahead, aside, half) in VIEWS {
                let from = off - self.to_landmark * ahead - self.right * aside;
                let along = from.dot(self.to_landmark);
                let across = (from - self.to_landmark * along).length();
                if along > 0.0 && along < 420.0 {
                    let half = half * view + along * 0.07;
                    let closed = smooth(half as f32 * 0.75, half as f32 * 1.25, across as f32);
                    wild *= closed.max(smooth(280.0, 420.0, along as f32));
                }
            }
        }
        wild
    }

    /// How freely giants stand in their squares, 0 to 1. Around the landing their places were chosen by eye with the
    /// edges of the squares left empty, which stays so.
    fn free(&self, dir: DVec3) -> f32 {
        smooth(10_000.0, 14_000.0, ((dir - self.landing).length() * PLANET_RADIUS) as f32)
    }

    fn giant(&self, planet: &Planet, face: u8, x: u32, y: u32, rooms: &[Room]) -> Option<Giant> {
        let level = LAYERS[CANOPY].lattice;
        let mut rng = Rng::at(1, face, level, x, y);
        if let Some(h) = self.heroes.iter().find(|h| h.face == face && h.square == (x, y)) {
            let s = planet.surface(h.dir, 0.0);
            let slope = slope_at(planet, h.dir, 6.0).1;
            let sink = (self.plants[h.shape].trunk_radius * h.scale * (slope + 1.5 * h.lean.length())).min(2.5) as f64 + 0.15;
            return (s.height > s.water.max(0.0) + 0.4).then(|| Giant {
                base: h.dir * (PLANET_RADIUS + s.height - sink),
                dir: h.dir,
                shape: h.shape,
                scale: h.scale,
                yaw: h.yaw,
                hash: rng.bits(),
                slope,
                up: (h.dir.as_vec3() + h.lean).normalize(),
                shore: h.shore,
                mossy: 0.0,
            });
        }
        let free = self.free(cube_dir(face, level, x as f64 + 0.5, y as f64 + 0.5));
        let (at, chance) = foothold(&mut rng, free, x, y);
        let dir = cube_dir(face, level, at.x, at.y);
        let shapes = self.shapes(Kind::Canopy);
        if shapes.is_empty() {
            return None;
        }
        if self.heroes.iter().any(|h| (h.dir - dir).length() * PLANET_RADIUS < HERO_ROOM) {
            return None;
        }
        let from = (dir - self.landing) * PLANET_RADIUS;
        if GAPS.iter().any(|&(ahead, aside, half)| (from - self.to_landmark * ahead - self.right * aside).length() < half) {
            return None;
        }
        // Dense stands, thin places between them, gaps where a giant fell and light comes in, and
        // now and then a wide opening that reads from the air.
        let stand = 0.42 + 0.58 * smooth(0.36, 0.56, patches(dir, 130.0, 13));
        let wide = smooth(0.2, 0.27, patches(dir, 210.0, 15));
        let gap = smooth(0.24, 0.36, patches(dir, 62.0, 11)) * wide;
        if chance >= 0.98 {
            return None;
        }
        let mood = self.moods.at(dir, rooms);
        // Past the landing the rooms of the forest decide.
        let keep = (gap * stand * (1.0 - mood.away) + mood.trees() * (0.6 + 0.4 * stand) * wide * mood.away) * self.wild(dir, 30.0, 46.0, 1.0) * 0.98;
        if chance >= keep {
            return None;
        }
        // Two giants never share a trunk: the one more likely to grow anyway stays.
        let crowded = free > 0.0
            && (0..9u32).filter(|i| *i != 4).any(|i| {
                let (x, y) = (x.wrapping_add(i % 3).wrapping_sub(1), y.wrapping_add(i / 3).wrapping_sub(1));
                let (other, first) = foothold(&mut Rng::at(1, face, level, x, y), free, x, y);
                first < chance && other.distance(at) < TRUNK_ROOM
            });
        if crowded {
            return None;
        }
        let s = planet.surface(dir, 0.0);
        if s.height < s.water.max(0.0) + 0.4 || chance >= keep * smooth(0.08, 0.6, s.forest) {
            return None;
        }
        // The horn is drawn leaning out sideways from where it is measured, so nothing roots there or
        // on its foot, where its wall starts within a tree's reach.
        let leans = planet.overhang(dir, s.height + 300.0).length_squared() > 1.0;
        if leans || on_sharp_crest(planet, dir, s.height) {
            return None;
        }
        let (normal, slope) = slope_at(planet, dir, 6.0);
        // One stand is mostly one kind of crown at one height. A few giants stand clear of it.
        let grove = patches(dir, 420.0, 12);
        let emergent = rng.unit() < 0.07 + 0.35 * mood.hall * mood.away;
        let mix = (grove * 1.9 - 0.45 + rng.unit() * 0.6).clamp(0.0, 0.999);
        let copper = patches(dir, 170.0, 16) + rng.range(-0.1, 0.1) > 0.74;
        // Split and half-dead crowns break up the roof.
        let broken = rng.unit();
        let pick = match () {
            _ if broken < 0.05 => 6,
            _ if broken < 0.2 => 5,
            _ if emergent => 2,
            _ if copper => 3,
            _ => [1, 0, 4][(mix * 3.0) as usize],
        };
        // By the water every tree has fought for light its own way: all shapes and sizes, many tipped over the river.
        let shore = self.shore(dir, s.bank, 34.0);
        let mut own = Rng::at(2, face, level, x, y);
        let loose = own.unit() < shore;
        let pick = if loose { [0, 0, 1, 4, 4, 5, 5, 3, 6][(own.unit() * 8.99) as usize] } else { pick };
        let shape = shapes[pick % shapes.len()];
        let p = &self.plants[shape];
        if slope > p.max_slope {
            return None;
        }
        // Trees at the thin edge of a forest and high on slopes stay smaller.
        let vigour = 0.6 + 0.4 * smooth(0.3, 0.9, s.forest) * smooth(p.max_slope, p.max_slope * 0.4, slope);
        // Old stands next to young ones, with an edge you can see from the air.
        let age = 0.6 + 0.3 * smooth(0.42, 0.5, patches(dir, 340.0, 14)) + 0.36 * smooth(0.5, 0.57, patches(dir, 150.0, 17));
        let scale = if emergent { rng.range(1.12, 1.4) } else { mood.tall(age) * rng.range(0.88, 1.14) } * vigour;
        let mut lean = Vec3::new(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)) * 0.035;
        let (mut scale, mut tip) = (scale, 0.0);
        if loose {
            scale *= own.range(0.62, 1.1);
            tip = 0.34 * own.unit() * shore;
            lean += downhill(dir, normal) * tip;
        }
        let (mut shape, mut p) = (shape, p);
        let mut mossy = 0.0;
        if s.climb > 0.0 {
            // Higher up trees grow shorter, then low, broken and bent by the wind. Clouds hang them with moss.
            scale *= (1.0 - 0.45 * smooth(0.05, 0.40, s.climb)) * (1.0 - 0.62 * smooth(0.40, 0.56, s.climb));
            let bent = smooth(0.30, 0.55, s.climb);
            if own.unit() < bent {
                shape = shapes[[5, 6, 1, 5][(own.unit() * 3.99) as usize] % shapes.len()];
                p = &self.plants[shape];
            }
            lean += Vec3::new(own.range(-1.0, 1.0), own.range(-1.0, 1.0), own.range(-1.0, 1.0)) * 0.28 * bent;
            mossy = smooth(0.06, 0.24, s.climb) * smooth(0.35, 0.75, s.moisture);
        }
        // Let the view from a gap pass over it.
        if scale * p.height > mood.roof && mood.away > 0.5 {
            scale = mood.roof / p.height;
            if scale < 0.4 {
                return None;
            }
        }
        // Sink the base by what the slope drops across the trunk.
        let sink = (p.trunk_radius * scale * (slope + 1.5 * tip)).min(2.5) as f64 + 0.15;
        Some(Giant {
            base: dir * (PLANET_RADIUS + s.height - sink),
            dir,
            shape,
            scale,
            yaw: rng.range(0.0, std::f32::consts::TAU),
            hash: rng.bits(),
            slope,
            up: (dir.as_vec3() + lean).normalize(),
            shore,
            mossy,
        })
    }

    /// 1 for a spot right beside a river, 0 for one more than `reach` metres from the water's edge. The banks by
    /// the landing do not count.
    fn shore(&self, dir: DVec3, bank: f32, reach: f32) -> f32 {
        if bank > reach || (dir - self.landing).length() * PLANET_RADIUS < NEAR_BANK { 0.0 } else { smooth(reach, reach * 0.35, bank) }
    }

    /// Low plants where people walk stay low enough to look over, however dense they are: nobody wants their face in them.
    fn below_eyes(&self, shape: usize, scale: f32, away: f32, rng: &mut Rng) -> f32 {
        let p = &self.plants[shape];
        if away <= 0.0 || !matches!(p.kind, Kind::Shrub | Kind::Broadleaf | Kind::Fern) {
            return scale;
        }
        let most = scale.min(1.45 * rng.range(0.75, 1.0) / p.height);
        scale + (most - scale) * away
    }

    /// Growth that spills down a bank to the water and hangs over it.
    fn verge(&self, planet: &Planet, layer: usize, dir: DVec3, s: &Surface, origin: DVec3, rng: &mut Rng) -> Option<Instance> {
        let deep = s.water - s.height;
        if deep > 0.3 || s.cold > 0.0 || s.climb > 0.4 || self.shore(dir, s.bank, if layer == MID { 14.0 } else { 9.0 }) == 0.0 {
            return None;
        }
        let thick = smooth(0.25, 0.5, patches(dir, 13.0, 72));
        if rng.unit() > thick * 0.85 {
            return None;
        }
        let (normal, _) = slope_at(planet, dir, 4.0);
        let kind = rng.unit();
        let (kind, small, big) = match layer {
            MID if s.bank < 3.5 => return None,
            MID if kind < 0.8 => (Kind::Midstorey, 0.4, 0.9),
            MID => (Kind::TreeFern, 0.9, 1.5),
            _ if kind < 0.55 => (Kind::Shrub, 1.0, 2.3),
            _ if kind < 0.85 || deep > 0.0 => (Kind::Broadleaf, 1.4, 2.7),
            _ => (Kind::TreeFern, 0.5, 1.0),
        };
        let shapes = self.shapes(kind);
        let shape = *shapes.get((rng.bits() % shapes.len().max(1) as u64) as usize)?;
        let scale = self.below_eyes(shape, rng.range(small, big) * (0.7 + 0.3 * thick), self.moods.away(dir), rng);
        let up = (dir.as_vec3() + downhill(dir, normal) * rng.range(0.05, 0.4)).normalize();
        let pos = dir * (PLANET_RADIUS + s.height - 0.04 * scale as f64) - origin;
        let warm = rng.range(-0.14, 0.14);
        let tint = Vec3::new(1.0 + warm, 1.0 + warm * 0.2, 1.0 - warm * 0.6) * rng.range(0.7, 1.2);
        let reach = (LAYERS[layer].range / kind_range(kind)) as f32;
        let yaw = rng.range(0.0, std::f32::consts::TAU);
        Some(instance(pos.as_vec3(), up, yaw, scale, shape, 0.7, tint, reach, rng))
    }

    /// The rooms of the forest that matter to the squares `lo..hi` of `level`.
    fn rooms(&self, face: u8, level: u32, lo: (u32, u32), hi: (u32, u32)) -> Vec<Room> {
        let mid = |a: u32, b: u32| (a as f64 + b as f64) * 0.5;
        let wide = f64::hypot((hi.0 - lo.0) as f64, (hi.1 - lo.1) as f64) * 0.5 * square_size(level);
        self.moods.near(cube_dir(face, level, mid(lo.0, hi.0), mid(lo.1, hi.1)), wide)
    }

    /// Which of `rooms` matter to the 8 x 8 canopy squares from `at`. None on the climb into the high ranges, whose
    /// belts have rules of their own.
    fn rooms_in(&self, planet: &Planet, face: u8, at: (u32, u32), rooms: &[Room], out: &mut Vec<Room>) {
        let level = LAYERS[CANOPY].lattice;
        let mid = cube_dir(face, level, (at.0 + 4) as f64, (at.1 + 4) as f64);
        out.clear();
        if self.moods.away(mid) == 0.0 || planet.surface(mid, 0.0).climb < 0.08 {
            out.extend(rooms.iter().filter(|r| r.matters(mid, square_size(level) * 5.7)));
        }
    }

    /// What lies in the middle of each room and draws the eye: a fallen giant in the light, lanterns in
    /// a dark glade, now and then an arch of roots in a hall.
    fn pieces(&self, planet: &Planet, rooms: &[Room]) -> Vec<Prop> {
        let piece = |r: &Room| {
            let mut rng = Rng(r.hash);
            let (kind, pick, scale, turn) = match r.kin {
                // Across the view towards the landmark, so that it can be seen over the trunk.
                Kin::Gap => (Kind::Giant, 2 + (rng.bits() & 1) as usize, rng.range(0.7, 1.05), rng.range(1.0, 2.1)),
                Kin::Glade => (Kind::Beacon, rng.bits() as usize, rng.range(0.85, 1.1), 0.0),
                Kin::Hall if rng.unit() < 0.4 => (Kind::Giant, (rng.bits() & 1) as usize, rng.range(0.7, 1.1), rng.range(0.0, 3.1)),
                _ => return None,
            };
            let shapes = self.shapes(kind);
            let shape = *shapes.get(pick % shapes.len().max(1))?;
            if self.moods.away(r.mid) < 0.9 {
                return None;
            }
            let s = planet.surface(r.mid, 0.0);
            let dry = s.height > s.water.max(0.0) + 0.3 && s.bank > 14.0;
            if !dry || s.forest < 0.45 || s.climb > 0.05 || s.sand > 0.5 || slope_at(planet, r.mid, 6.0).1 > 0.45 {
                return None;
            }
            let along = r.sight.as_dvec3() * (turn as f64).cos() + r.mid.cross(r.sight.as_dvec3()) * (turn as f64).sin();
            Some(Prop { dir: r.mid, along, kind, shape, scale })
        };
        rooms.iter().filter_map(piece).collect()
    }

    /// Giants whose crown may reach the square region `lo..hi` of `level` squares.
    fn giants_over(&self, planet: &Planet, face: u8, level: u32, lo: (u32, u32), hi: (u32, u32), margin: f64) -> Vec<Giant> {
        let canopy = LAYERS[CANOPY].lattice;
        let k = 0.5f64.powi(level as i32 - canopy as i32);
        let pad = margin / (square_size(canopy) * 0.75);
        let n = (1i64 << canopy) - 1;
        let from = |v: u32| ((v as f64 * k - pad).floor() as i64).clamp(0, n) as u32;
        let to = |v: u32| ((v as f64 * k + pad).ceil() as i64 - 1).clamp(0, n) as u32;
        let (lo, hi) = ((from(lo.0), from(lo.1)), (to(hi.0), to(hi.1)));
        let rooms = self.rooms(face, canopy, lo, (hi.0 + 1, hi.1 + 1));
        let (mut some, mut out) = (Vec::new(), Vec::new());
        for by in (lo.1 & !7..=hi.1).step_by(8) {
            for bx in (lo.0 & !7..=hi.0).step_by(8) {
                self.rooms_in(planet, face, (bx, by), &rooms, &mut some);
                for y in by.max(lo.1)..=hi.1.min(by + 7) {
                    for x in bx.max(lo.0)..=hi.0.min(bx + 7) {
                        out.extend(self.giant(planet, face, x, y, &some));
                    }
                }
            }
        }
        out
    }

    /// Trunks near `pos`, so a walker can bump into them.
    pub fn trunks_near(&self, planet: &Planet, pos: DVec3, radius: f64) -> Vec<Trunk> {
        let level = LAYERS[CANOPY].lattice;
        let (face, u, v) = cube_uv(pos.normalize(), level);
        let at = (u as u32, v as u32);
        let near = |g: &Giant| g.base.distance(pos) < radius + 6.0;
        // The longest of them reaches 30 m from its middle.
        let mut rooms = self.moods.near(pos.normalize(), radius);
        rooms.retain(|r| (r.mid - pos.normalize()).length() * PLANET_RADIUS < radius + 40.0);
        let pieces = self.pieces(planet, &rooms);
        self.giants_over(planet, face, level, at, (at.0 + 1, at.1 + 1), radius)
            .iter()
            .filter(|g| near(g))
            .map(|g| {
                let p = &self.plants[g.shape];
                Trunk { base: g.base, radius: p.trunk_radius * g.scale, height: p.height * g.scale }
            })
            .chain(self.fallen(planet, self.props.iter().chain(&pieces)).filter(|t| t.base.distance(pos) < radius))
            .collect()
    }

    /// The crowns of the giants near `pos`, as balls: what hides the sky from someone standing there.
    pub fn crowns_near(&self, planet: &Planet, pos: DVec3, radius: f64) -> Vec<(DVec3, f64)> {
        let level = LAYERS[CANOPY].lattice;
        let (face, u, v) = cube_uv(pos.normalize(), level);
        let at = (u as u32, v as u32);
        (self.giants_over(planet, face, level, at, (at.0 + 1, at.1 + 1), radius).iter())
            .map(|g| {
                let p = &self.plants[g.shape];
                (g.base + g.dir * (p.height * g.scale * 0.72) as f64, (p.crown_radius * g.scale) as f64)
            })
            .collect()
    }

    /// Grow every plant of one cell. Slow, meant for background threads.
    pub fn grow(&self, planet: &Planet, id: CellId) -> Patch {
        let layer = id.layer as usize;
        let l = &LAYERS[layer];
        let mid = cube_dir(id.face, l.cell, id.x as f64 + 0.5, id.y as f64 + 0.5);
        let origin = mid * (PLANET_RADIUS + planet.height(mid, 0.0));
        let steps = 1u32 << (l.lattice - l.cell);
        let lo = (id.x * steps, id.y * steps);
        let hi = (lo.0 + steps, lo.1 + steps);
        let mut plants = Vec::new();
        match layer {
            CANOPY => {
                // Blocks of 8 x 8 squares keep neighbours together, which makes culling tight.
                let mut giants = Vec::new();
                let rooms = self.rooms(id.face, l.lattice, lo, hi);
                let mut some = Vec::new();
                for by in (0..steps).step_by(8) {
                    for bx in (0..steps).step_by(8) {
                        self.rooms_in(planet, id.face, (lo.0 + bx, lo.1 + by), &rooms, &mut some);
                        for y in by..by + 8 {
                            for x in bx..bx + 8 {
                                if let Some(g) = self.giant(planet, id.face, lo.0 + x, lo.1 + y, &some) {
                                    giants.push(((x as i32, y as i32), g));
                                }
                            }
                        }
                    }
                }
                // Crowns below their neighbours sit in shade, which gives the roof its relief.
                let top = |g: &Giant| self.plants[g.shape].height * g.scale;
                let mut tops = vec![0.0f32; (steps * steps) as usize];
                for ((x, y), g) in &giants {
                    tops[(*y as u32 * steps + *x as u32) as usize] = top(g);
                }
                for ((x, y), g) in &giants {
                    let mut over = 0.0;
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let (i, j) = (x + dx, y + dy);
                            if (dx, dy) != (0, 0) && i >= 0 && j >= 0 && i < steps as i32 && j < steps as i32 {
                                over += ((tops[(j as u32 * steps + i as u32) as usize] - top(g)) / 22.0).clamp(0.0, 1.0);
                            }
                        }
                    }
                    plants.push(self.giant_instance(g, (1.0 - over * 0.16).max(0.35), origin));
                }
            }
            HANGING => {
                for g in self.giants_over(planet, id.face, l.lattice, lo, hi, 0.0) {
                    self.hang(&g, origin, &mut plants);
                }
            }
            _ => {
                let giants = self.giants_over(planet, id.face, l.lattice, lo, hi, 22.0);
                let ground = planet.surface(mid, 0.0);
                let climb = ground.climb;
                let rules = match layer {
                    MID if climb > HIGH => HIGH_MID,
                    SHRUB if climb > HIGH => HIGH_SHRUB,
                    HERB if climb > HIGH => HIGH_HERB,
                    GRASS if climb > HIGH => HIGH_GRASS,
                    MID => MID_RULES,
                    SHRUB => SHRUB_RULES,
                    HERB => HERB_RULES,
                    _ => GRASS_RULES,
                };
                // Is there a river near enough to look for its banks?
                let wet = matches!(layer, MID | SHRUB) && (ground.bank as f64) < square_size(l.cell) * 0.75 + 15.0;
                let rooms = self.rooms(id.face, l.lattice, lo, hi);
                // Crests carry no giants, and forests end somewhere. Good enough by the cell.
                let treeless = on_sharp_crest(planet, mid, ground.height) as u32 as f32;
                let sparse = 1.0 - smooth(0.35, 0.75, ground.forest) * smooth(0.12, 0.05, climb);
                // Rain runs off the tops of dry country and gathers at the foot of walls and in gorges: metres that the
                // corners of this cell lie below the land around.
                let low = if ground.dry > 0.0 {
                    [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, y)| {
                        let corner = cube_dir(id.face, l.cell, (id.x + x) as f64, (id.y + y) as f64);
                        (planet.height(corner, 900.0) - planet.height(corner, 40.0)) as f32
                    })
                } else {
                    [0.0; 4]
                };
                let block = steps.min(8);
                for by in (0..steps).step_by(block as usize) {
                    for bx in (0..steps).step_by(block as usize) {
                        for y in by..by + block {
                            for x in bx..bx + block {
                                let at = (lo.0 + x, lo.1 + y);
                                // Few plants of the forest last here. Some places have neither kind.
                                if ground.dry > 0.0 && let Some(own) = self.arid(planet, layer, ground.dry, low_at(low, x, y, steps), id.face, at, origin, wet) {
                                    plants.extend(own);
                                    continue;
                                }
                                let grown = self.sprout(planet, layer, rules, climb > 0.5, id.face, at, &giants, &rooms, (treeless, sparse), origin, wet);
                                if layer == MID && climb > 0.05 && climb < 0.62 {
                                    self.beards(grown.as_ref(), climb, &mut plants);
                                }
                                plants.extend(grown);
                            }
                        }
                    }
                }
            }
        }
        if layer == MID {
            plants.extend(self.lay(planet, &self.props, id, origin));
            let rooms = self.rooms(id.face, l.lattice, lo, hi);
            plants.extend(self.lay(planet, &self.pieces(planet, &rooms), id, origin));
        }
        let radius = plants
            .iter()
            .map(|p| Vec3::from(p.pos).length() as f64)
            .fold(0.0, f64::max)
            + l.tallest;
        let glows = plants.iter().flat_map(|p| self.lamps_of(p, origin)).collect();
        Patch { id, origin, radius, plants, glows }
    }

    /// The chosen giants, logs and boulders as rows of round obstacles.
    fn fallen<'a>(&'a self, planet: &'a Planet, props: impl Iterator<Item = &'a Prop> + Clone + 'a) -> impl Iterator<Item = Trunk> + 'a {
        // The first two shapes are arches with room to walk under.
        let first = self.shapes(Kind::Giant).get(2).copied().unwrap_or(usize::MAX);
        // Big arches by the landing have always let a walker's shoulders through.
        let arch = move |p: &Prop| p.kind == Kind::Giant && p.shape < first && (p.scale < 0.6 || self.moods.away(p.dir) > 0.5);
        let small = props.clone().filter(move |p| matches!(p.kind, Kind::Log | Kind::Boulder | Kind::Beacon) || arch(p));
        let small = small.flat_map(move |p| {
            let plant = &self.plants[p.shape];
            let (reach, height) = ((plant.crown_radius * p.scale) as f64, plant.height * p.scale);
            let (at, radius) = match p.kind {
                Kind::Boulder => (vec![0.0], reach * 0.8),
                // Only its two feet stand in the way.
                Kind::Giant => (vec![-0.8 * reach, 0.8 * reach], 0.25f64.max(0.9 * p.scale as f64 * (p.scale > 0.6) as u32 as f64)),
                Kind::Beacon => (vec![0.0], (plant.trunk_radius * p.scale) as f64),
                _ => {
                    let radius = 0.55 * p.scale as f64;
                    let steps = ((reach - radius) / radius.max(0.3)).ceil().max(1.0);
                    ((-steps as i32..=steps as i32).map(|i| i as f64 / steps * (reach - radius)).collect(), radius)
                }
            };
            at.into_iter().map(move |along| {
                let dir = (p.dir + p.along * (along / PLANET_RADIUS)).normalize();
                Trunk { base: dir * (PLANET_RADIUS + planet.height(dir, 0.0)), radius: radius as f32, height }
            })
        });
        let great = props.filter(move |p| p.kind == Kind::Giant && p.shape >= first).flat_map(move |p| {
            let steps = (self.plants[p.shape].crown_radius * p.scale / 1.5) as i32;
            (-steps..=steps).map(move |i| {
                let dir = (p.dir + p.along * (i as f64 * 1.5 / PLANET_RADIUS)).normalize();
                // The torn-up root plate at the near end is far wider than the trunk.
                let radius = if i <= 1 - steps { 4.2 } else { 1.7 };
                Trunk { base: dir * (PLANET_RADIUS + planet.height(dir, 0.0)), radius: radius * p.scale, height: 2.5 * p.scale }
            })
        });
        small.chain(great)
    }

    /// What of a small plant, a log or a boulder nobody walks through, as round obstacles.
    pub fn solid(&self, p: &Instance, origin: DVec3) -> Vec<Trunk> {
        let plant = &self.plants[(p.shape_sky_random & 0xfff) as usize];
        let scale = (p.yaw_scale >> 16) as f32 / 4096.0;
        let height = plant.height * scale;
        let base = origin + Vec3::from(p.pos).as_dvec3();
        let reach = plant.crown_radius * scale;
        match plant.kind {
            Kind::Boulder if height > 0.8 => vec![Trunk { base, radius: reach * 0.75, height }],
            Kind::Log if height > 0.8 => {
                let radius = 0.55 * scale;
                let along = plant_rotation(unpack_up(p.up), (p.yaw_scale & 0xffff) as f32 / 65536.0 * std::f32::consts::TAU) * Vec3::X;
                let steps = ((reach - radius) / radius).ceil().max(1.0) as i32;
                let at = |i: i32| base + (along * (i as f32 / steps as f32 * (reach - radius))).as_dvec3();
                (-steps..=steps).map(|i| Trunk { base: at(i), radius, height }).collect()
            }
            Kind::Midstorey | Kind::TreeFern => vec![Trunk { base, radius: (plant.trunk_radius * scale).max(0.15), height }],
            _ => Vec::new(),
        }
    }

    /// Those of the chosen pieces that lie in this cell.
    fn lay(&self, planet: &Planet, props: &[Prop], id: CellId, origin: DVec3) -> Vec<Instance> {
        let mut out = Vec::new();
        for (i, p) in props.iter().enumerate() {
            let (face, u, v) = cube_uv(p.dir, LAYERS[MID].cell);
            if (face, u as u32, v as u32) != (id.face, id.x, id.y) {
                continue;
            }
            let normal = if p.kind == Kind::Beacon { p.dir.as_vec3() } else { slope_at(planet, p.dir, 4.0).0 };
            let along = p.along.as_vec3();
            let flat = plant_rotation(normal, 0.0);
            let yaw = (-along.dot(flat * Vec3::Z)).atan2(along.dot(flat * Vec3::X)).rem_euclid(std::f32::consts::TAU);
            let sink = self.plants[p.shape].trunk_radius as f64 * p.scale as f64 * 0.12;
            let pos = p.dir * (PLANET_RADIUS + planet.height(p.dir, 0.0) - sink) - origin;
            let reach = if p.kind == Kind::Giant && self.moods.away(p.dir) > 0.5 { 0.5 } else { 1.0 };
            out.push(instance(pos.as_vec3(), normal, yaw, p.scale, p.shape, 0.7, Vec3::ONE, reach, &mut Rng(mix64(i as u64))));
        }
        out
    }

    fn giant_instance(&self, g: &Giant, open: f32, origin: DVec3) -> Instance {
        let mut rng = Rng(g.hash);
        // A rainforest canopy is a mosaic: neighbours differ a little, stands differ a lot.
        let warm = (patches(g.dir, 330.0, 21) - 0.5) * 1.1 + (patches(g.dir, 1500.0, 22) - 0.5) * 0.7 + rng.range(-0.16, 0.16);
        let light = 1.05 + (patches(g.dir, 270.0, 23) - 0.5) * 1.3 + rng.range(-0.22, 0.22);
        let mut tint = Vec3::new(1.0 + warm, 1.0 + warm * 0.3, 1.0 - warm * 0.7) * light.max(0.45);
        // Here and there a crown is in bloom, more of them together in some stands.
        if rng.unit() < 0.004 + 0.16 * smooth(0.68, 0.76, patches(g.dir, 330.0, 24)) {
            let deep = rng.unit();
            tint = Vec3::new(1.95, 1.15 - 0.75 * deep, 0.45 - 0.2 * deep);
        }
        if g.mossy > 0.0 {
            // Grey-green and dim, as things are that live in a cloud.
            tint = tint.min(Vec3::splat(1.6)).lerp(Vec3::new(0.80, 0.92, 0.84) * light.max(0.6), 0.65 * g.mossy);
        }
        instance((g.base - origin).as_vec3(), g.up, g.yaw, g.scale, g.shape, open, tint, 1.0, &mut rng)
    }

    fn hang(&self, g: &Giant, origin: DVec3, out: &mut Vec<Instance>) {
        let shapes = self.shapes(if g.mossy > 0.05 { Kind::Beard } else { Kind::Vine });
        let p = &self.plants[g.shape];
        if shapes.is_empty() || p.attach.is_empty() || g.slope > 1.2 {
            return;
        }
        let mut rng = Rng(g.hash ^ 0x5bd1_e995);
        // Some giants are heavy with vines, most carry a few.
        let laden = rng.unit();
        let edge = g.shore > 0.5;
        let count = if g.mossy > 0.05 { (p.attach.len() as f32 * (1.0 + 2.6 * g.mossy)) as usize } else if edge { p.attach.len() * 2 } else { (p.attach.len() as f32 * (0.12 + 0.75 * laden * laden)) as usize };
        let up = g.dir.as_vec3();
        let turn = plant_rotation(g.up, g.yaw);
        let (east, north) = up.any_orthonormal_pair();
        for _ in 0..count {
            let at = p.attach[(rng.bits() % p.attach.len() as u64) as usize] * g.scale;
            let mut shape = shapes[(rng.bits() % shapes.len() as u64) as usize];
            let mut at = turn * at;
            let mut longest = rng.range(0.5, 1.3);
            if g.mossy > 0.05 {
                // Beards of moss from every branch.
                longest = rng.range(0.8, 2.6);
                at += (east * rng.range(-1.0, 1.0) + north * rng.range(-1.0, 1.0)) * 1.5;
            } else if edge {
                // Curtains over the water, heavy with leaves, that can be made out from the other bank.
                shape = shapes[(1 + 2 * (rng.bits() & 1) as usize) % shapes.len()];
                longest = rng.range(1.1, 2.6);
                at += (east * rng.range(-1.0, 1.0) + north * rng.range(-1.0, 1.0)) * 2.0;
            }
            let pos = g.base + at.as_dvec3();
            // Never longer than the drop to the ground.
            let drop = (at.dot(up) - 0.4) / self.plants[shape].height;
            let scale = longest.min(drop);
            if scale < 0.2 {
                continue;
            }
            let yaw = rng.range(0.0, std::f32::consts::TAU);
            // Bare stems are thinner than a pixel long before leafy ones are.
            let reach = if edge || g.mossy > 0.05 || shape == shapes[1 % shapes.len()] || shape == shapes[3 % shapes.len()] { 1.0 } else { 0.55 };
            let tint = Vec3::ONE.lerp(BEARD, (g.mossy * 4.0).min(1.0)) * rng.range(0.8, 1.2);
            out.push(instance((pos - origin).as_vec3(), up, yaw, scale, shape, 0.55, tint, reach, &mut rng));
        }
    }

    /// Moss that hangs from the smaller trees where clouds drift through them.
    fn beards(&self, tree: Option<&Instance>, climb: f32, out: &mut Vec<Instance>) {
        let Some(tree) = tree else { return };
        let p = &self.plants[(tree.shape_sky_random & 0xfff) as usize];
        let shapes = self.shapes(Kind::Beard);
        if p.kind != Kind::Midstorey || shapes.is_empty() {
            return;
        }
        let mut rng = Rng(mix64(tree.yaw_scale as u64 | (tree.shape_sky_random as u64) << 32));
        let scale = (tree.yaw_scale >> 16) as f32 / 4096.0;
        let up = unpack_up(tree.up);
        let (east, north) = up.any_orthonormal_pair();
        let count = (15.0 * smooth(0.05, 0.22, climb) * smooth(0.60, 0.42, climb) * rng.range(0.4, 1.3)) as usize;
        for _ in 0..count {
            let (a, r) = (rng.range(0.0, std::f32::consts::TAU), p.crown_radius * scale * rng.range(0.15, 0.7));
            let high = p.height * scale * rng.range(0.44, 0.72);
            let at = Vec3::from(tree.pos) + up * high + (east * a.cos() + north * a.sin()) * r;
            let shape = shapes[(rng.bits() % shapes.len() as u64) as usize];
            let long = rng.range(0.6, 1.9).min(0.7 * high / self.plants[shape].height);
            let tint = BEARD * rng.range(0.85, 1.12);
            out.push(instance(at, up, a, long, shape, 0.6, tint, 0.55, &mut rng));
        }
    }

    /// Pads on quiet water and reeds along its edge.
    fn float(&self, planet: &Planet, dir: DVec3, origin: DVec3, sky: f32, rng: &mut Rng) -> Option<Instance> {
        let shapes = self.shapes(Kind::Water);
        let thick = patches(dir, 13.0, 71);
        // The pools by the landing stay open: they are there to mirror the summit.
        let open = (dir - self.landing).length() * PLANET_RADIUS < 27.0;
        if shapes.len() < 4 || thick < 0.5 || open {
            return None;
        }
        let s = planet.surface(dir, 0.0);
        // Nor does anything grow in salt water.
        if s.water == 0.0 {
            return None;
        }
        let depth = s.water - s.height;
        let reeds = depth < 0.5;
        // A mountain brook is too quick for pads, and has room for reeds only here and there.
        if s.climb > 0.4 && (depth > 0.25 || thick < 0.62) {
            return None;
        }
        // Pads keep to the shallows by the bank, where the current is slow.
        if !(0.02..1.6).contains(&depth) || s.cold > 0.0 || rng.unit() > if reeds { 0.85 } else { 0.42 } {
            return None;
        }
        let shape = shapes[2 * reeds as usize + (rng.bits() & 1) as usize];
        let pos = dir * (PLANET_RADIUS + s.water) - origin;
        let scale = rng.range(0.6, 0.7 + 0.8 * thick);
        let yaw = rng.range(0.0, std::f32::consts::TAU);
        let tint = Vec3::splat(rng.range(0.85, 1.15));
        Some(instance(pos.as_vec3(), dir.as_vec3(), yaw, scale, shape, sky, tint, 1.0, rng))
    }

    /// Lights of one plant, in planet space.
    fn lamps_of(&self, p: &Instance, origin: DVec3) -> impl Iterator<Item = Glow> {
        let plant = &self.plants[(p.shape_sky_random & 0xfff) as usize];
        let scale = (p.yaw_scale >> 16) as f32 / 4096.0;
        let turn = plant_rotation(unpack_up(p.up), (p.yaw_scale & 0xffff) as f32 / 65536.0 * std::f32::consts::TAU);
        let base = origin + Vec3::from(p.pos).as_dvec3();
        plant.lamps.iter().map(move |l| Glow {
            pos: base + (turn * l.truncate() * scale).as_dvec3(),
            color: plant.light,
            reach: l.w * scale,
        })
    }

    /// What stands in a square of dry country, or `None` where the forest's own rules hold: along rivers, and here and
    /// there where the forest thins out. Everything keeps to clumps with open ground between.
    #[allow(clippy::too_many_arguments)]
    fn arid(&self, planet: &Planet, layer: usize, dry: f32, low: f32, face: u8, at: (u32, u32), origin: DVec3, wet: bool) -> Option<Option<Instance>> {
        let level = LAYERS[layer].lattice;
        let mut rng = Rng::at(500 + layer as u64, face, level, at.0, at.1);
        if rng.unit() >= smooth(0.0, 0.25, dry) {
            return None;
        }
        let dir = cube_dir(face, level, at.0 as f64 + rng.unit() as f64, at.1 as f64 + rng.unit() as f64);
        // What a patch has less than half of the ground for, 0 outside it.
        let within = |wide: f64, salt: u64, from: f32| smooth(from, from + 0.14, patches(dir, wide, salt));
        let stony = within(38.0, 501, 0.52);
        let scrub = within(46.0, 502, 0.50) * (1.0 - 0.7 * stony);
        let tufts = within(9.0, 503, 0.46) * within(70.0, 504, 0.40);
        let fat = within(24.0, 505, 0.56);
        // Deserts have less of everything that grows.
        let lush = (1.0 - 0.5 * smooth(0.6, 1.0, dry)) * (0.2 + 0.8 * smooth(-14.0, -1.0, low) + 1.1 * smooth(3.0, 24.0, low));
        // Kind, chance, and smallest and largest scale.
        let mut some = [(Kind::Stone, 0.0, 0.0, 0.0); 4];
        match layer {
            MID => {
                // One place in every other block of 150 m can carry a tall one, sometimes with its young close by.
                let block = (at.0 >> 4, at.1 >> 4);
                let mut own = Rng::at(520, face, level, block.0, block.1);
                if own.unit() < 0.42 {
                    let mut middle = |v: u32| (v << 4) as f32 + 3.0 + (own.unit() * 9.99).floor();
                    let off = (at.0 as f32 - middle(block.0)).hypot(at.1 as f32 - middle(block.1));
                    if off < 0.5 {
                        some[0] = (Kind::Pipes, 1.0, 1.2, 2.1);
                    } else if off < 3.0 {
                        some[0] = (Kind::Pipes, 0.12, 0.25, 0.7);
                    }
                }
                some[1] = (Kind::Stone, 0.004 + 0.035 * stony, 1.2, 3.8);
            }
            SHRUB => {
                some[0] = (Kind::Stone, 0.003 + 0.09 * stony, 0.25, 1.3);
                some[1] = (Kind::Thorn, (0.012 + 0.42 * scrub) * lush, 0.7, 1.8);
                some[2] = (Kind::Keeper, (0.006 + 0.20 * fat) * lush, 1.0, 2.2);
            }
            HERB => {
                some[0] = (Kind::Stone, 0.02 + 0.30 * stony, 0.35, 1.1);
                some[1] = (Kind::Straw, (0.02 + 0.42 * tufts) * lush, 0.55, 1.35);
                some[2] = (Kind::Keeper, (0.006 + 0.10 * fat) * lush, 0.6, 1.2);
                some[3] = (Kind::Thorn, 0.05 * scrub * lush, 0.4, 0.8);
            }
            GRASS => {
                some[0] = (Kind::Stone, 0.01 + 0.14 * stony, 0.25, 0.6);
                some[1] = (Kind::Straw, (0.01 + 0.38 * tufts) * lush, 0.35, 0.9);
            }
            _ => {}
        }
        let mut roll = rng.unit();
        let Some(&(kind, _, small, big)) = some.iter().find(|s| {
            roll -= s.1;
            roll < 0.0
        }) else {
            // Rivers keep a green edge even here.
            return if wet && planet.surface(dir, 0.0).bank < 14.0 { None } else { Some(None) };
        };
        let s = planet.surface(dir, 0.0);
        if s.bank < 14.0 {
            return None;
        }
        let shapes = self.shapes(kind);
        // Gravel is the last two shapes of stone, for the small layers, and only big stones lie with the big things.
        let shapes = match (kind, layer) {
            (Kind::Stone, HERB | GRASS) => shapes.get(3..).unwrap_or_default(),
            (Kind::Stone, _) => shapes.get(..3).unwrap_or_default(),
            (Kind::Straw, HERB) => shapes.get(1..4).unwrap_or_default(),
            _ => shapes,
        };
        // A patch is mostly one shape.
        let mixed = (patches(dir, 60.0, 510 + kind as u64) * 1.4 - 0.2 + 0.35 * (rng.unit() - 0.5)).clamp(0.0, 0.999);
        let Some(&shape) = shapes.get((mixed * shapes.len() as f32) as usize) else { return Some(None) };
        let p = &self.plants[shape];
        let (normal, slope) = slope_at(planet, dir, if layer == MID { 4.0 } else { 0.8 });
        let stone = kind == Kind::Stone;
        if s.height < s.water.max(0.0) + 0.12 || s.snow > 0.3 || s.salt > 0.3 || slope > p.max_slope || (!stone && rng.unit() < 0.8 * s.rock) || (matches!(kind, Kind::Pipes | Kind::Keeper) && s.cold > 0.02) {
            return Some(None);
        }
        let size = rng.unit();
        let scale = small + (big - small) * if stone { size * size * size } else { size };
        let lean = match kind {
            Kind::Stone => 0.9,
            Kind::Keeper => 0.6,
            _ => 0.15,
        };
        let up = dir.as_vec3().lerp(normal, lean).normalize();
        // Sand has blown up around the stones.
        let sink = if stone { scale * p.height * rng.range(0.04, 0.22) } else { ((p.trunk_radius * scale).max(0.05) * slope).min(1.0) + 0.02 * scale };
        let pos = dir * (PLANET_RADIUS + s.height - sink as f64);
        let warm = patches(dir, 40.0, 31) * 0.24 - 0.12 + rng.range(-0.1, 0.1);
        let mut tint = Vec3::new(1.0 + warm, 1.0 + warm * 0.2, 1.0 - warm * 0.6) * rng.range(0.85, 1.15);
        if kind == Kind::Straw {
            // Bleached in places, rust in others, and here and there one that is still a little green.
            let rust = smooth(0.45, 0.70, patches(dir, 80.0, 511));
            let mix = |a: f32, b: f32| a + (b - a) * rust;
            tint = if rng.unit() < 0.35 * smooth(0.95, 0.4, dry) {
                (tint * Vec3::new(1.7, 1.4, 1.15)).min(Vec3::splat(1.86))
            } else {
                // Above 1.9 the shader paints dry stalks, see `tinted`.
                Vec3::new(1.95, mix(rng.range(1.25, 1.5), 1.05), mix(rng.range(0.65, 0.95), 0.5))
            };
        }
        if stone {
            // The colour of the ground around them.
            let rust = patches(dir, 2_600.0, 512);
            tint = tint.lerp(Vec3::new(1.5, 0.75, 0.5), 0.8 * smooth(0.4, 0.7, rust));
        }
        let yaw = rng.range(0.0, std::f32::consts::TAU);
        let reach = (LAYERS[layer].range / kind_range(kind)) as f32;
        Some(Some(instance((pos - origin).as_vec3(), up, yaw, scale, shape, 1.0, tint, reach, &mut rng)))
    }

    #[allow(clippy::too_many_arguments)]
    fn sprout(&self, planet: &Planet, layer: usize, rules: &[Rule], tufted: bool, face: u8, at: (u32, u32), giants: &[Giant], rooms: &[Room], ground: (f32, f32), origin: DVec3, wet: bool) -> Option<Instance> {
        let level = LAYERS[layer].lattice;
        let mut rng = Rng::at(100 + layer as u64, face, level, at.0, at.1);
        let mut spot = DVec2::new(at.0 as f64 + rng.unit() as f64, at.1 as f64 + rng.unit() as f64);
        let clump = (layer == GRASS).then(|| clump(face, level, spot));
        if let Some(c) = &clump {
            spot += (c.mid - spot) * if tufted { 0.55 + 0.4 * c.pull } else { c.pull };
        }
        let dir = cube_dir(face, level, spot.x, spot.y);
        let (clear, grown, view) = match layer {
            MID => (19.0, 36.0, 0.7),
            SHRUB => (8.0, 18.0, 0.0),
            HERB => (4.5, 13.0, 0.0),
            _ => (0.0, 3.5, 0.0),
        };
        // Leave the feet of the chosen trees on the far bank in sight.
        if layer == MID && wet && self.heroes.iter().any(|h| h.shore > 0.0 && (h.dir - dir).length() * PLANET_RADIUS < 11.0) {
            return None;
        }
        let known = wet.then(|| planet.surface(dir, 0.0));
        // Here and there the growth along a river stands back, so that whoever comes to it sees the water first.
        let window = known.as_ref().map_or(0.0, |s| smooth(0.44, 0.56, patches(dir, 60.0, 402)) * smooth(45.0, 30.0, s.bank) * smooth(-3.0, 0.0, s.bank) * self.moods.away(dir) * smooth(0.12, 0.05, s.climb));
        if let Some(s) = &known
            && window < 0.5
            && let Some(p) = self.verge(planet, layer, dir, s, origin, &mut Rng::at(300 + layer as u64, face, level, at.0, at.1))
        {
            return Some(p);
        }
        let wild = self.wild(dir, clear, grown, view);
        if wild <= 0.0 {
            return None;
        }
        let mood = self.moods.at(dir, rooms).on(ground.0, ground.1);
        // Shade and trunks of the giants around this spot.
        let mut sky = 1.0f32;
        let mut trunk = f32::MAX;
        for g in giants {
            let p = &self.plants[g.shape];
            let d = (g.dir - dir).length() as f32 * PLANET_RADIUS as f32;
            let crown = p.crown_radius * g.scale;
            sky *= 1.0 - 0.62 * smooth(crown * 1.15, crown * 0.35, d);
            trunk = trunk.min(d - p.trunk_radius * g.scale);
        }
        // Some sky always finds its way in from the side.
        let sky = 0.13 + 0.87 * sky;
        if layer == HERB
            && let Some(p) = self.float(planet, dir, origin, sky, &mut rng)
        {
            return Some(p);
        }
        let roll = rng.unit();
        let mut weights = [0.0f32; 8];
        let mut total = 0.0;
        for (i, r) in rules.iter().enumerate() {
            let patch = patches(dir, r.patch, 40 + layer as u64 * 8 + i as u64);
            let cover = if r.share >= 1.0 { 1.0 } else { smooth(1.0 - r.share - 0.12, 1.0 - r.share + 0.12, patch) };
            let light = smooth(r.light.0 - 0.15, r.light.0 + 0.1, sky) * smooth(r.light.1 + 0.25, r.light.1 - 0.05, sky);
            // Bare crests catch the clouds, so moss does without shade there.
            let light = if r.kind == Kind::Moss { light.max(ground.0) } else { light };
            // Fungi crowd the roots of the giants.
            let roots = if r.kind == Kind::Fungus { (0.12 + 0.88 * smooth(5.0, 1.5, trunk)).max(mood.glade * mood.away) } else { 1.0 };
            // Grass holds the middle of a clump, creeping plants the gaps.
            let own = match (&clump, r.kind) {
                (Some(c), Kind::Grass) => smooth(1.05, 0.45, c.off),
                (Some(c), Kind::Carpet) => 0.45 + 0.55 * smooth(0.3, 0.8, c.off),
                _ => 1.0,
            };
            weights[i] = r.chance * cover * light * wild * roots * own * mood.grows(r.kind) * if r.kind == Kind::Fern { 1.0 } else { 1.0 - 0.85 * window };
            total += weights[i];
        }
        if roll >= total {
            return None;
        }
        let s = known.unwrap_or_else(|| planet.surface(dir, 0.0));
        if s.height < s.water.max(0.0) + 0.12 || s.snow > 0.5 {
            return None;
        }
        let (normal, slope) = slope_at(planet, dir, if layer == MID { 4.0 } else { 0.8 });
        // Walk down the list again now that the ground is known.
        let mut left = roll;
        for (i, r) in rules.iter().enumerate() {
            let shapes = self.shapes(r.kind);
            if shapes.is_empty() {
                continue;
            }
            let stone = matches!(r.kind, Kind::Boulder | Kind::Moss | Kind::Carpet);
            let bare = (1.0 - s.sand) * (1.0 - s.snow) * (1.0 - s.salt);
            let fits = match r.kind {
                Kind::Boulder => (0.4 + 1.6 * s.rock + 0.5 * s.sand).min(1.6) * (1.0 - 0.93 * s.salt),
                Kind::Moss => bare * (0.3 + 0.7 * s.moisture),
                Kind::Grass => bare * (1.0 - s.rock * 0.9),
                // The river leaves driftwood on its beaches.
                Kind::Log => s.forest * bare + 0.45 * s.sand * (1.0 - s.snow) * smooth(9.0, 1.5, (s.height - s.water) as f32),
                Kind::Midstorey | Kind::TreeFern | Kind::Giant | Kind::Beacon => s.forest * bare,
                _ => bare * (1.0 - s.rock * 0.8) * (0.25 + 0.75 * s.forest) * (0.5 + 0.5 * s.moisture),
            };
            // The bank by the landing stays open, so the mud and the water show between the plants.
            let thin = if layer != MID && !matches!(r.kind, Kind::Boulder | Kind::Log) && s.bank < 26.0 {
                1.0 - 0.5 * smooth(38.0, 30.0, ((dir - self.landing).length() * PLANET_RADIUS) as f32)
            } else {
                1.0
            };
            // By the ground alone: up here grass and cushions do not wait for the shade of trees.
            let fits = if s.climb > HIGH && matches!(r.kind, Kind::Shrub | Kind::Fern | Kind::Broadleaf) { bare * (1.0 - s.rock * 0.8) * (0.4 + 0.6 * s.moisture) } else { fits };
            let fits = if s.climb > 0.0 { fits * suits(r.kind, s.climb) } else { fits };
            let w = weights[i] * fits * thin;
            if left >= w {
                left -= w;
                continue;
            }
            let pick = patches(dir, r.patch * 1.7, 90 + layer as u64 * 8 + i as u64);
            // A clump is mostly one shape.
            let mixed = match &clump {
                Some(c) => (c.pick + rng.unit() * 0.3) / 1.3,
                None => (pick * 0.8 + rng.unit() * 0.9) / 1.7,
            };
            let k = (mixed * shapes.len() as f32) as usize;
            let shape = shapes[k.min(shapes.len() - 1)];
            let p = &self.plants[shape];
            // Bigger towards the middle of a patch, which gives clumps a rounded outline.
            let mut size = 0.35 * pick + 0.65 * rng.unit();
            if let Some(c) = &clump {
                // Grass is low at the edge of its clump. All of it is stunted where the ground turns to sand.
                let edge = if r.kind == Kind::Grass { (1.0 - 0.5 * c.off * c.off).max(0.2) } else { 1.0 };
                size = (0.6 * c.tall + 0.4 * rng.unit()) * edge * (1.0 - 0.7 * s.sand);
            }
            let scale = r.scale.0 + (r.scale.1 - r.scale.0) * size * wild.max(0.35);
            // Everything woody crouches near the tree line.
            let scale = if s.climb > 0.0 && matches!(r.kind, Kind::Midstorey | Kind::TreeFern | Kind::Shrub) { scale * (1.0 - 0.58 * smooth(0.28, 0.56, s.climb)) } else { scale };
            let scale = self.below_eyes(shape, scale, mood.away, &mut rng);
            let foot = (p.trunk_radius * scale).max(0.05);
            if slope > p.max_slope || (!stone && trunk < foot + 0.1) || (r.kind == Kind::Log && trunk < 2.5) {
                return None;
            }
            let up = dir.as_vec3().lerp(normal, r.lean).normalize();
            let sink = (foot * slope * (1.0 - r.lean)).min(1.0) + 0.02 * scale;
            let pos = dir * (PLANET_RADIUS + s.height - sink as f64);
            let warm = patches(dir, 40.0, 31) * 0.24 - 0.12 + rng.range(-0.1, 0.1);
            let light = 1.0 + rng.range(-0.16, 0.16);
            let mut tint = Vec3::new(1.0 + warm, 1.0 + warm * 0.2, 1.0 - warm * 0.6) * light;
            if let Some(c) = &clump {
                // Some clumps have dried out, more of them near sand, and some are old and dark.
                let dry = (smooth(0.74, 1.0, c.dry) + 0.6 * s.sand + rng.range(-0.15, 0.15)).clamp(0.0, 1.0);
                let dry = if r.kind == Kind::Grass { dry } else { dry * 0.3 };
                tint *= Vec3::ONE.lerp(Vec3::new(1.22, 0.96, 1.6), dry) * (1.05 - 0.5 * smooth(0.35, 1.0, c.dark));
            }
            if s.climb > 0.0 {
                tint = high_tint(r.kind, &s, dir, tint, &mut rng);
            }
            let yaw = rng.range(0.0, std::f32::consts::TAU);
            // Between the trunks of a forest nobody sees low growth from as far as in the open.
            let mut reach = (LAYERS[layer].range / kind_range(r.kind)) as f32 * if layer == MID { 1.0 } else { 1.0 - 0.35 * mood.away };
            tint *= mood.dim();
            if r.kind == Kind::Carpet && mood.litter() > 0.0 && rng.unit() < mood.litter() {
                // Dead leaves, a few of them only just fallen. The shader paints the others brown, see `tinted`.
                let old = rng.unit();
                tint = match old {
                    _ if old < 0.05 => Vec3::new(1.92, 0.75 + 6.0 * old, 0.3),
                    _ if old < 0.75 => Vec3::new(1.95, 0.1, rng.unit()),
                    _ => Vec3::new(1.85, 0.72 + 0.25 * old, 0.7) * rng.range(0.7, 1.0),
                };
            }
            if r.kind == Kind::Giant {
                // Under a closed roof nobody sees a fallen one from as far as the chosen ones in the open.
                reach = 0.6;
            }
            return Some(instance((pos - origin).as_vec3(), up, yaw, scale, shape, sky, tint, reach, &mut rng));
        }
        None
    }
}

/// The colours of the high belts: grey-green in the clouds, straw on the open slopes, pale cushions, a few of them in flower.
fn high_tint(kind: Kind, s: &Surface, dir: DVec3, tint: Vec3, rng: &mut Rng) -> Vec3 {
    let to = |goal: Vec3, how: f32| tint.lerp(goal * tint.y, how.clamp(0.0, 1.0));
    match kind {
        Kind::Grass => {
            let gold = smooth(0.46, 0.62, s.climb) * smooth(0.62, 0.30, s.moisture + 0.4 * (patches(dir, 60.0, 33) - 0.5));
            to(Vec3::new(1.80, 1.22, 0.70), 0.25 * smooth(0.46, 0.62, s.climb) + 0.75 * gold)
        }
        Kind::Moss | Kind::Carpet => {
            let flower = smooth(0.62, 0.74, patches(dir, 23.0, 34)) * smooth(0.52, 0.66, s.climb);
            if rng.unit() < 0.5 * flower {
                let pale = rng.unit();
                return Vec3::new(1.95, 0.9 + 0.8 * pale, if patches(dir, 90.0, 35) > 0.5 { 1.7 } else { 0.35 + 0.6 * pale });
            }
            to(Vec3::new(1.12, 1.10, 1.25), smooth(0.70, 0.90, s.climb))
        }
        Kind::Boulder => to(Vec3::new(1.35, 1.12, 0.85), smooth(0.60, 0.85, s.climb)),
        _ => to(Vec3::new(0.92, 0.94, 0.80), 0.7 * smooth(0.10, 0.45, s.climb)),
    }
}

#[allow(clippy::too_many_arguments)]
fn instance(pos: Vec3, up: Vec3, yaw: f32, scale: f32, shape: usize, sky: f32, tint: Vec3, reach: f32, rng: &mut Rng) -> Instance {
    let yaw = (yaw / std::f32::consts::TAU * 65536.0) as u32 & 0xffff;
    let scale = (scale * 4096.0).clamp(1.0, 65535.0) as u32;
    let sky = (sky.clamp(0.0, 1.0) * 255.0) as u32;
    Instance {
        pos: pos.into(),
        yaw_scale: yaw | scale << 16,
        up: pack_up(up),
        shape_sky_random: shape as u32 | sky << 12 | (rng.bits() as u32 & 0xfff) << 20,
        // Plants thin out one by one with distance instead of ending at a line.
        tint: pack_tint(tint, ((reach * rng.range(0.62, 1.0) - 0.3) / 0.7).clamp(0.0, 1.0)),
        cell: 0,
    }
}

/// Does this spot stand up so sharply that ground drawn from kilometres away cuts it off? Trees
/// there would float, by up to 270 m on the ridge. Slope does not tell: many crests are flat on top.
fn on_sharp_crest(planet: &Planet, dir: DVec3, height: f64) -> bool {
    const AROUND: f64 = 120.0;
    const PROUD: f64 = 8.0;
    // One coarse look rules out nearly every tree.
    if height - planet.height(dir, AROUND * 2.0) < PROUD * 0.5 {
        return false;
    }
    let (east, north, _) = east_north_up(dir);
    let around: f64 = (0..6)
        .map(|i| {
            let (sin, cos) = (i as f64 * std::f64::consts::FRAC_PI_3).sin_cos();
            let there = dir + (east * cos + north * sin) * (AROUND / PLANET_RADIUS);
            planet.height(there.normalize(), AROUND)
        })
        .sum();
    height - around / 6.0 > PROUD
}

/// Between the corners of a cell, for one of its `steps` x `steps` squares.
fn low_at(corners: [f32; 4], x: u32, y: u32, steps: u32) -> f32 {
    let (u, v) = ((x as f32 + 0.5) / steps as f32, (y as f32 + 0.5) / steps as f32);
    let [a, b, c, d] = corners;
    (a + (b - a) * u) * (1.0 - v) + (c + (d - c) * u) * v
}

/// Level direction in which the ground falls away.
fn downhill(dir: DVec3, normal: Vec3) -> Vec3 {
    let up = dir.as_vec3();
    (normal - up * normal.dot(up)).normalize_or_zero()
}

/// Ground normal and slope (rise over run) from heights `step` metres apart.
fn slope_at(planet: &Planet, dir: DVec3, step: f64) -> (Vec3, f32) {
    let (east, north, up) = east_north_up(dir);
    let here = planet.height(dir, step * 0.5);
    let h = |axis: DVec3| planet.height((dir + axis * (step / PLANET_RADIUS)).normalize(), step * 0.5) - here;
    let g = DVec2::new(h(east), h(north)) / step;
    let n = (up - east * g.x - north * g.y).normalize();
    (n.as_vec3(), g.length() as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flight::test_planet;
    use crate::trip::tests::test_forest;

    /// Seen from the air a forest must not be an orchard, nor may two trunks grow into each other.
    #[test]
    fn giants_stand_in_no_rows() {
        let (planet, forest, level) = (test_planet(), test_forest(), LAYERS[CANOPY].lattice);
        let anywhere = (0..4_000).map(|i| {
            let (y, turn) = (1.0 - (2.0 * i as f64 + 1.0) / 4_000.0, i as f64 * 2.399_963);
            DVec3::new((1.0 - y * y).sqrt() * turn.cos(), y, (1.0 - y * y).sqrt() * turn.sin())
        });
        let woods = anywhere.filter(|d| forest.free(*d) == 1.0 && planet.surface(*d, 200.0).forest > 0.9).filter_map(|d| {
            let (face, u, v) = cube_uv(d, level);
            let lo = (u as u32, v as u32);
            let giants = forest.giants_over(planet, face, level, lo, (lo.0 + 64, lo.1 + 64), 0.0);
            (giants.len() > 1_000).then_some(giants)
        });
        let mut seen = 0;
        for giants in woods.take(3) {
            seen += 1;
            let at: Vec<DVec2> = giants.iter().map(|g| cube_uv(g.dir, level)).map(|(_, u, v)| DVec2::new(u, v)).collect();
            // 0 when they stand anywhere between the lines of the squares, 1 when all stand on them.
            let lined = |of: fn(&DVec2) -> f64| at.iter().map(|p| DVec2::from_angle(of(p).fract() * std::f64::consts::TAU)).sum::<DVec2>().length() / at.len() as f64;
            assert!(lined(|p| p.x) < 0.12 && lined(|p| p.y) < 0.12, "in rows: {:.2} {:.2}", lined(|p| p.x), lined(|p| p.y));
            let near = at.iter().enumerate().flat_map(|(i, a)| at[..i].iter().map(move |b| a.distance(*b))).fold(f64::MAX, f64::min);
            assert!(near >= TRUNK_ROOM * 0.99, "{near:.2} squares apart");
        }
        assert_eq!(seen, 3, "no forest to look at");
    }
}
