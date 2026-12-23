//! Where every plant stands.
//!
//! The planet is split into cells on a cube, and each layer of the forest has its own fine
//! lattice inside them. One lattice square holds at most one plant, and everything about it
//! comes from a hash of the square, so a tree is always the same tree at the same spot. Lower
//! layers know about the giants above them: they stay out of trunks and grow darker in shade.

use crate::flora::{Flora, Kind};
use crate::planet::{PLANET_RADIUS, Planet, east_north_up};
use bytemuck::{Pod, Zeroable};
use glam::{DVec2, DVec3, Quat, Vec3};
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
    Layer { cell: 14, lattice: 19, range: 9000.0, tallest: 75.0 },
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
        Kind::Midstorey | Kind::TreeFern => MID,
        Kind::Vine => HANGING,
        Kind::Moss | Kind::Carpet => HERB,
        Kind::Grass => GRASS,
        _ => SHRUB,
    };
    LAYERS[layer].range
}

/// A cell filled with plants, ready to upload.
pub struct Patch {
    pub id: CellId,
    pub origin: DVec3,
    /// Bounding sphere around `origin`.
    pub radius: f64,
    pub plants: Vec<Instance>,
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
fn cube_dir(face: u8, level: u32, u: f64, v: f64) -> DVec3 {
    let n = (1u64 << level) as f64;
    let (axis, a, b) = FACES[face as usize];
    let s = ((u / n * 2.0 - 1.0) * FRAC_PI_4).tan();
    let t = ((v / n * 2.0 - 1.0) * FRAC_PI_4).tan();
    (axis + a * s + b * t).normalize()
}

/// Face and position on it in lattice squares at `level`.
fn cube_uv(dir: DVec3, level: u32) -> (u8, f64, f64) {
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

struct Rng(u64);
impl Rng {
    fn at(salt: u64, face: u8, level: u32, x: u32, y: u32) -> Self {
        Rng(mix64(mix64(salt << 40 | (face as u64) << 8 | level as u64) ^ ((x as u64) << 32 | y as u64)))
    }
    fn bits(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        mix64(self.0)
    }
    fn unit(&mut self) -> f32 {
        (self.bits() >> 40) as f32 / (1u64 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.unit()
    }
}

/// Smooth noise 0..1 over the planet's surface with features about `wavelength` metres wide.
fn patches(dir: DVec3, wavelength: f64, salt: u64) -> f32 {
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

fn smooth(a: f32, b: f32, x: f32) -> f32 {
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
        let (kind, trunk_radius, max_slope) = (s.kind, s.trunk_radius, s.max_slope);
        (s.variants.iter())
            .map(move |v| Plant {
                kind,
                height: v.height,
                crown_radius: v.radius,
                trunk_radius,
                max_slope,
                attach: v.attach.iter().map(|p| Vec3::from(*p)).collect(),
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
}

/// Metres towards the landmark and to the right of the landing spot, which canopy shape, scale.
/// Two dark trunks close by hold the summit between them, and the rows behind step back
/// towards the river so the eye has something to travel along.
const HEROES: [(f64, f64, usize, f32); 7] = [
    (25.0, -15.5, 1, 1.12),
    (33.0, 21.0, 4, 1.05),
    (47.0, -27.0, 4, 1.0),
    (58.0, 36.0, 0, 1.1),
    (9.0, 38.0, 2, 1.05),
    (-6.0, -31.0, 0, 1.08),
    (-30.0, 16.0, 4, 1.1),
];
/// Metres other giants keep away from a chosen one.
const HERO_ROOM: f64 = 15.0;

pub struct Placement {
    pub plants: Vec<Plant>,
    heroes: Vec<Hero>,
    by_kind: Vec<(Kind, Vec<usize>)>,
    landing: DVec3,
    to_landmark: DVec3,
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
    Rule { kind: Kind::TreeFern, chance: 0.55, share: 0.45, patch: 70.0, light: (0.0, 1.0), scale: (0.6, 1.25), lean: 0.15 },
    Rule { kind: Kind::Midstorey, chance: 0.75, share: 0.9, patch: 120.0, light: (0.0, 1.0), scale: (0.55, 1.25), lean: 0.1 },
];
const SHRUB_RULES: &[Rule] = &[
    Rule { kind: Kind::Log, chance: 0.009, share: 1.0, patch: 50.0, light: (0.0, 0.9), scale: (0.7, 1.2), lean: 1.0 },
    Rule { kind: Kind::Boulder, chance: 0.022, share: 0.6, patch: 60.0, light: (0.0, 1.0), scale: (0.4, 1.7), lean: 0.8 },
    Rule { kind: Kind::Accent, chance: 0.3, share: 0.16, patch: 26.0, light: (0.2, 1.0), scale: (0.7, 1.3), lean: 0.3 },
    Rule { kind: Kind::Shrub, chance: 0.4, share: 0.42, patch: 22.0, light: (0.0, 1.0), scale: (0.7, 1.2), lean: 0.2 },
    Rule { kind: Kind::Broadleaf, chance: 0.75, share: 0.65, patch: 17.0, light: (0.0, 1.0), scale: (0.7, 1.7), lean: 0.3 },
    Rule { kind: Kind::Fern, chance: 0.75, share: 0.7, patch: 14.0, light: (0.0, 0.9), scale: (0.9, 1.7), lean: 0.4 },
];
const HERB_RULES: &[Rule] = &[
    Rule { kind: Kind::Fern, chance: 0.8, share: 0.8, patch: 9.0, light: (0.0, 1.0), scale: (0.4, 1.0), lean: 0.5 },
    Rule { kind: Kind::Broadleaf, chance: 0.6, share: 0.6, patch: 7.0, light: (0.0, 1.0), scale: (0.3, 0.75), lean: 0.5 },
    Rule { kind: Kind::Moss, chance: 0.3, share: 0.7, patch: 11.0, light: (0.0, 0.8), scale: (0.6, 1.5), lean: 1.0 },
];
const GRASS_RULES: &[Rule] = &[
    Rule { kind: Kind::Carpet, chance: 0.5, share: 0.8, patch: 6.0, light: (0.0, 0.8), scale: (0.6, 1.2), lean: 1.0 },
    Rule { kind: Kind::Grass, chance: 0.9, share: 0.75, patch: 8.0, light: (0.25, 1.0), scale: (0.6, 1.3), lean: 0.6 },
    Rule { kind: Kind::Moss, chance: 0.25, share: 0.5, patch: 5.0, light: (0.0, 0.7), scale: (0.4, 0.9), lean: 1.0 },
];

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
        let heroes = (HEROES.iter().enumerate())
            .filter(|_| !shapes.is_empty())
            .map(|(i, &(ahead, aside, shape, scale))| {
                let dir = (landing + (to_landmark * ahead + right * aside) / PLANET_RADIUS).normalize();
                let (face, u, v) = cube_uv(dir, LAYERS[CANOPY].lattice);
                Hero { dir, face, square: (u as u32, v as u32), shape: shapes[shape % shapes.len()], scale, yaw: i as f32 * 2.4 }
            })
            .collect();
        Placement { plants, heroes, by_kind, landing, to_landmark }
    }

    fn shapes(&self, kind: Kind) -> &[usize] {
        self.by_kind.iter().find(|(k, _)| *k == kind).map_or(&[], |(_, l)| l)
    }

    /// Cells of `layer` that come within `range` metres of `eye`, with the distance to each.
    pub fn cells_near(&self, planet: &Planet, layer: usize, eye: DVec3, range: f64, out: &mut Vec<(CellId, f64)>) {
        let l = &LAYERS[layer];
        let dir = eye.normalize();
        // Higher than any mountain plus the range: nothing to look for.
        if eye.length() - PLANET_RADIUS - 9500.0 > range {
            return;
        }
        let n = 1i64 << l.cell;
        let (face, u, v) = cube_uv(dir, l.cell);
        let size = square_size(l.cell);
        // Squares shrink towards cube corners, to 0.7 at worst.
        let reach = (range / (size * 0.7)).ceil() as i64 + 1;
        let (cu, cv) = (u.floor() as i64, v.floor() as i64);
        for y in cv - reach..=cv + reach {
            for x in cu - reach..=cu + reach {
                let mid = cube_dir(face, l.cell, x as f64 + 0.5, y as f64 + 0.5);
                if mid.distance(dir) * PLANET_RADIUS - size * 0.72 > range {
                    continue;
                }
                let ground = mid * (PLANET_RADIUS + planet.height(mid, size.max(60.0)));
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
    /// `view` is half the width of the gap towards the ridge, 0 for none.
    fn wild(&self, dir: DVec3, clear: f64, grown: f64, view: f64) -> f32 {
        let off = (dir - self.landing) * PLANET_RADIUS;
        let d = off.length();
        if d > 900.0 {
            return 1.0;
        }
        let mut wild = smooth(clear as f32, grown as f32, d as f32);
        if view > 0.0 {
            // Keep a view of the ridge through the trees from the landing spot.
            let along = off.dot(self.to_landmark);
            let across = (off - self.to_landmark * along).length();
            if along > 0.0 && along < 420.0 {
                let half = view + along * 0.07;
                let closed = smooth(half as f32 * 0.75, half as f32 * 1.25, across as f32);
                wild *= closed.max(smooth(280.0, 420.0, along as f32));
            }
        }
        wild
    }

    fn giant(&self, planet: &Planet, face: u8, x: u32, y: u32) -> Option<Giant> {
        let level = LAYERS[CANOPY].lattice;
        let mut rng = Rng::at(1, face, level, x, y);
        if let Some(h) = self.heroes.iter().find(|h| h.face == face && h.square == (x, y)) {
            let s = planet.surface(h.dir, 0.0);
            let slope = slope_at(planet, h.dir, 6.0).1;
            let sink = (self.plants[h.shape].trunk_radius * h.scale * slope).min(2.5) as f64 + 0.15;
            return (s.height > s.water.max(0.0) + 0.4).then(|| Giant {
                base: h.dir * (PLANET_RADIUS + s.height - sink),
                dir: h.dir,
                shape: h.shape,
                scale: h.scale,
                yaw: h.yaw,
                hash: rng.bits(),
                slope,
                up: h.dir.as_vec3(),
            });
        }
        // Stay off the square's edges, so two giants never share a trunk.
        let (ju, jv) = (rng.range(0.14, 0.86), rng.range(0.14, 0.86));
        let dir = cube_dir(face, level, x as f64 + ju as f64, y as f64 + jv as f64);
        let shapes = self.shapes(Kind::Canopy);
        if shapes.is_empty() {
            return None;
        }
        if self.heroes.iter().any(|h| (h.dir - dir).length() * PLANET_RADIUS < HERO_ROOM) {
            return None;
        }
        // Dense stands, thin places between them, and gaps where a giant fell and light comes in.
        let stand = 0.42 + 0.58 * smooth(0.36, 0.56, patches(dir, 130.0, 13));
        let gap = smooth(0.24, 0.36, patches(dir, 62.0, 11));
        let chance = rng.unit();
        let keep = gap * stand * self.wild(dir, 30.0, 46.0, 15.0) * 0.98;
        if chance >= keep {
            return None;
        }
        let s = planet.surface(dir, 0.0);
        if s.height < s.water.max(0.0) + 0.4 || chance >= keep * smooth(0.08, 0.6, s.forest) {
            return None;
        }
        let slope = slope_at(planet, dir, 6.0).1;
        let grove = patches(dir, 420.0, 12);
        let shape = shapes[(((grove * 1.4 + rng.unit() * 0.9) / 2.3 * shapes.len() as f32) as usize).min(shapes.len() - 1)];
        let p = &self.plants[shape];
        if slope > p.max_slope {
            return None;
        }
        let emergent = if rng.unit() < 0.06 { 1.22 } else { 1.0 };
        // Trees at the thin edge of a forest and high on slopes stay smaller.
        let vigour = 0.6 + 0.4 * smooth(0.3, 0.9, s.forest) * smooth(p.max_slope, p.max_slope * 0.4, slope);
        let scale = rng.range(0.85, 1.2) * emergent * vigour;
        let lean = Vec3::new(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)) * 0.035;
        // Sink the base by what the slope drops across the trunk.
        let sink = (p.trunk_radius * scale * slope).min(2.5) as f64 + 0.15;
        Some(Giant {
            base: dir * (PLANET_RADIUS + s.height - sink),
            dir,
            shape,
            scale,
            yaw: rng.range(0.0, std::f32::consts::TAU),
            hash: rng.bits(),
            slope,
            up: (dir.as_vec3() + lean).normalize(),
        })
    }

    /// Giants whose crown may reach the square region `lo..hi` of `level` squares.
    fn giants_over(&self, planet: &Planet, face: u8, level: u32, lo: (u32, u32), hi: (u32, u32), margin: f64) -> Vec<Giant> {
        let canopy = LAYERS[CANOPY].lattice;
        let k = 0.5f64.powi(level as i32 - canopy as i32);
        let pad = margin / (square_size(canopy) * 0.75);
        let n = (1i64 << canopy) - 1;
        let from = |v: u32| ((v as f64 * k - pad).floor() as i64).clamp(0, n) as u32;
        let to = |v: u32| ((v as f64 * k + pad).ceil() as i64 - 1).clamp(0, n) as u32;
        let mut out = Vec::new();
        for y in from(lo.1)..=to(hi.1) {
            for x in from(lo.0)..=to(hi.0) {
                out.extend(self.giant(planet, face, x, y));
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
        self.giants_over(planet, face, level, at, (at.0 + 1, at.1 + 1), radius)
            .iter()
            .filter(|g| near(g))
            .map(|g| {
                let p = &self.plants[g.shape];
                Trunk { base: g.base, radius: p.trunk_radius * g.scale, height: p.height * g.scale }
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
                for by in (0..steps).step_by(8) {
                    for bx in (0..steps).step_by(8) {
                        for y in by..by + 8 {
                            for x in bx..bx + 8 {
                                if let Some(g) = self.giant(planet, id.face, lo.0 + x, lo.1 + y) {
                                    plants.push(self.giant_instance(&g, origin));
                                }
                            }
                        }
                    }
                }
            }
            HANGING => {
                for g in self.giants_over(planet, id.face, l.lattice, lo, hi, 0.0) {
                    self.hang(&g, origin, &mut plants);
                }
            }
            _ => {
                let giants = self.giants_over(planet, id.face, l.lattice, lo, hi, 22.0);
                let rules = match layer {
                    MID => MID_RULES,
                    SHRUB => SHRUB_RULES,
                    HERB => HERB_RULES,
                    _ => GRASS_RULES,
                };
                let block = steps.min(8);
                for by in (0..steps).step_by(block as usize) {
                    for bx in (0..steps).step_by(block as usize) {
                        for y in by..by + block {
                            for x in bx..bx + block {
                                let at = (lo.0 + x, lo.1 + y);
                                plants.extend(self.sprout(planet, layer, rules, id.face, at, &giants, origin));
                            }
                        }
                    }
                }
            }
        }
        let radius = plants
            .iter()
            .map(|p| Vec3::from(p.pos).length() as f64)
            .fold(0.0, f64::max)
            + l.tallest;
        Patch { id, origin, radius, plants }
    }

    fn giant_instance(&self, g: &Giant, origin: DVec3) -> Instance {
        let mut rng = Rng(g.hash);
        // A rainforest canopy is a mosaic: neighbours differ, and groves differ from groves.
        let grove = patches(g.dir, 300.0, 21) - 0.5;
        let warm = grove * 0.3 + rng.range(-0.2, 0.2);
        let light = 1.0 + rng.range(-0.2, 0.2);
        let tint = Vec3::new(1.0 + warm, 1.0 + warm * 0.25, 1.0 - warm * 0.7) * light;
        instance((g.base - origin).as_vec3(), g.up, g.yaw, g.scale, g.shape, 1.0, tint, 1.0, &mut rng)
    }

    fn hang(&self, g: &Giant, origin: DVec3, out: &mut Vec<Instance>) {
        let shapes = self.shapes(Kind::Vine);
        let p = &self.plants[g.shape];
        if shapes.is_empty() || p.attach.is_empty() || g.slope > 1.2 {
            return;
        }
        let mut rng = Rng(g.hash ^ 0x5bd1_e995);
        // Some giants are heavy with vines, most carry a few.
        let laden = rng.unit();
        let count = (p.attach.len() as f32 * (0.12 + 0.75 * laden * laden)) as usize;
        let up = g.dir.as_vec3();
        let turn = plant_rotation(g.up, g.yaw);
        for _ in 0..count {
            let at = p.attach[(rng.bits() % p.attach.len() as u64) as usize] * g.scale;
            let shape = shapes[(rng.bits() % shapes.len() as u64) as usize];
            let pos = g.base + (turn * at).as_dvec3();
            // Never longer than the drop to the ground.
            let drop = (at.y - 0.4) / self.plants[shape].height;
            let scale = rng.range(0.5, 1.3).min(drop);
            if scale < 0.2 {
                continue;
            }
            let yaw = rng.range(0.0, std::f32::consts::TAU);
            out.push(instance((pos - origin).as_vec3(), up, yaw, scale, shape, 0.55, Vec3::splat(rng.range(0.8, 1.2)), 1.0, &mut rng));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn sprout(&self, planet: &Planet, layer: usize, rules: &[Rule], face: u8, at: (u32, u32), giants: &[Giant], origin: DVec3) -> Option<Instance> {
        let level = LAYERS[layer].lattice;
        let mut rng = Rng::at(100 + layer as u64, face, level, at.0, at.1);
        let dir = cube_dir(face, level, at.0 as f64 + rng.unit() as f64, at.1 as f64 + rng.unit() as f64);
        let (clear, grown, view) = match layer {
            MID => (19.0, 36.0, 9.0),
            SHRUB => (8.0, 18.0, 0.0),
            HERB => (4.5, 13.0, 0.0),
            _ => (0.0, 3.5, 0.0),
        };
        let wild = self.wild(dir, clear, grown, view);
        if wild <= 0.0 {
            return None;
        }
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
        let sky = 0.25 + 0.75 * sky;
        let roll = rng.unit();
        let mut weights = [0.0f32; 8];
        let mut total = 0.0;
        for (i, r) in rules.iter().enumerate() {
            let patch = patches(dir, r.patch, 40 + layer as u64 * 8 + i as u64);
            let cover = if r.share >= 1.0 { 1.0 } else { smooth(1.0 - r.share - 0.12, 1.0 - r.share + 0.12, patch) };
            let light = smooth(r.light.0 - 0.15, r.light.0 + 0.1, sky) * smooth(r.light.1 + 0.25, r.light.1 - 0.05, sky);
            weights[i] = r.chance * cover * light * wild;
            total += weights[i];
        }
        if roll >= total {
            return None;
        }
        let s = planet.surface(dir, 0.0);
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
            let bare = (1.0 - s.sand) * (1.0 - s.snow);
            let fits = match r.kind {
                Kind::Boulder => (0.4 + 1.6 * s.rock).min(1.6),
                Kind::Moss => bare * (0.3 + 0.7 * s.moisture),
                Kind::Grass => bare * (1.0 - s.rock * 0.9),
                Kind::Midstorey | Kind::TreeFern | Kind::Log => s.forest * bare,
                _ => bare * (1.0 - s.rock * 0.8) * (0.25 + 0.75 * s.forest) * (0.5 + 0.5 * s.moisture),
            };
            let w = weights[i] * fits;
            if left >= w {
                left -= w;
                continue;
            }
            let pick = patches(dir, r.patch * 1.7, 90 + layer as u64 * 8 + i as u64);
            let k = ((pick * 0.8 + rng.unit() * 0.9) / 1.7 * shapes.len() as f32) as usize;
            let shape = shapes[k.min(shapes.len() - 1)];
            let p = &self.plants[shape];
            // Bigger towards the middle of a patch, which gives clumps a rounded outline.
            let scale = r.scale.0 + (r.scale.1 - r.scale.0) * (0.35 * pick + 0.65 * rng.unit()) * wild.max(0.35);
            let foot = (p.trunk_radius * scale).max(0.05);
            if slope > p.max_slope || (!stone && trunk < foot + 0.1) || (r.kind == Kind::Log && trunk < 2.5) {
                return None;
            }
            let up = dir.as_vec3().lerp(normal, r.lean).normalize();
            let sink = (foot * slope * (1.0 - r.lean)).min(1.0) + 0.02 * scale;
            let pos = dir * (PLANET_RADIUS + s.height - sink as f64);
            let warm = patches(dir, 40.0, 31) * 0.24 - 0.12 + rng.range(-0.1, 0.1);
            let light = 1.0 + rng.range(-0.16, 0.16);
            let tint = Vec3::new(1.0 + warm, 1.0 + warm * 0.2, 1.0 - warm * 0.6) * light;
            let yaw = rng.range(0.0, std::f32::consts::TAU);
            let reach = (LAYERS[layer].range / kind_range(r.kind)) as f32;
            return Some(instance((pos - origin).as_vec3(), up, yaw, scale, shape, sky, tint, reach, &mut rng));
        }
        None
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

/// Ground normal and slope (rise over run) from heights `step` metres apart.
fn slope_at(planet: &Planet, dir: DVec3, step: f64) -> (Vec3, f32) {
    let (east, north, up) = east_north_up(dir);
    let here = planet.height(dir, step * 0.5);
    let h = |axis: DVec3| planet.height((dir + axis * (step / PLANET_RADIUS)).normalize(), step * 0.5) - here;
    let g = DVec2::new(h(east), h(north)) / step;
    let n = (up - east * g.x - north * g.y).normalize();
    (n.as_vec3(), g.length() as f32)
}
