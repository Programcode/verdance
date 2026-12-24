//! A bay on the horn's own coast, shaped like a sickle: the third place on the planet made for landing.
//!
//! The sea has eaten a round bite out of the land. A long claw of rock guards it from the north and a short one from the west,
//! with stacks standing off it. Sand lies in between, where the bay is calm enough to keep it. Metres east and north of the
//! middle of the coast it replaces.

use super::PLANET_RADIUS;
use super::noise::{at, fbm, lerp, smoothstep};
use glam::{DVec2, DVec3};

/// On the flat map of `Local`.
const MIDDLE: DVec2 = DVec2::new(-62_000.0, 139_000.0);
/// From here on out the coast is the one the grids hold.
const REACH: f64 = 9_500.0;

/// Middle and radius of the bite.
const BAY: DVec2 = DVec2::new(300.0, 1_200.0);
const WIDE: f64 = 3_600.0;
/// The coast as the grids have it, from north to south. Land lies to the east.
const COAST: [DVec2; 7] = [
    DVec2::new(-600.0, 30_000.0),
    DVec2::new(-600.0, 8_000.0),
    DVec2::new(400.0, 4_300.0),
    DVec2::new(1_000.0, 1_800.0),
    DVec2::new(-2_500.0, -2_000.0),
    DVec2::new(-6_000.0, -8_000.0),
    DVec2::new(-20_000.0, -30_000.0),
];
/// Degrees around the bay, from east over north, between which the shore is sand.
const SAND: (f64, f64) = (-121.0, 38.0);
/// Where you land, seen from the middle of the bay.
const LANDING: f64 = -116.0;
/// Metres it lies inland of the water's edge.
const DRY: f64 = 34.0;

/// Rocks standing in the water: where, how wide at the foot, how tall.
const STACKS: [(f64, f64, f64, f64); 9] = [
    (-1_560.0, -1_180.0, 96.0, 178.0),
    (-1_765.0, -1_130.0, 50.0, 92.0),
    (-1_420.0, -1_020.0, 30.0, 38.0),
    (-2_080.0, -930.0, 96.0, 84.0),
    (-2_300.0, -640.0, 58.0, 52.0),
    (-1_640.0, -1_610.0, 24.0, 19.0),
    (-1_520.0, -1_690.0, 13.0, 9.0),
    (-3_250.0, 2_250.0, 120.0, 105.0),
    (-3_020.0, 1_860.0, 64.0, 48.0),
];

pub struct Cove {
    /// How much of the ground here belongs to it, 0 to 1.
    pub own: f64,
    pub height: f64,
    /// Rise over run, east and north.
    pub slope: DVec2,
    /// 1 on the beach, up to where plants take hold.
    pub sand: f64,
    /// 1 where the shore is rock instead.
    pub rocky: f64,
    /// Metres inland of the water's edge.
    pub inland: f64,
    /// Whether this is a rock standing in the sea.
    pub stack: bool,
}

/// Union of two shapes given by how far inside they are, rounded where they meet.
fn join(a: f64, b: f64, soft: f64) -> f64 {
    let t = (0.5 + 0.5 * (a - b) / soft).clamp(0.0, 1.0);
    lerp(b, a, t) + soft * t * (1.0 - t)
}

/// Metres inside a line of rounded pieces that starts `a` wide and ends `b` wide.
fn claw(p: DVec2, line: impl Iterator<Item = DVec2>, a: f64, b: f64, count: usize) -> f64 {
    let mut best = f64::MIN;
    let mut last: Option<DVec2> = None;
    for (i, to) in line.enumerate() {
        if let Some(from) = last {
            let way = to - from;
            let t = ((p - from).dot(way) / way.length_squared()).clamp(0.0, 1.0);
            let along = (i as f64 - 1.0 + t) / (count - 1) as f64;
            best = best.max(lerp(a, b, along) - p.distance(from + way * t));
        }
        last = Some(to);
    }
    best
}

fn around(degrees: f64, far: f64) -> DVec2 {
    BAY + DVec2::from_angle(degrees.to_radians()) * far
}

/// Metres inland of the water's edge, negative at sea, and how rocky the shore is.
fn shore(q: DVec2, p: DVec3, min_wavelength: f64, seed: u32) -> (f64, f64) {
    let seen = |w: f64| (w / min_wavelength.max(1e-9) - 1.0).clamp(0.0, 1.0);
    let mut coast = f64::MAX;
    let mut land = 1.0;
    for pair in COAST.windows(2) {
        let way = pair[1] - pair[0];
        let t = ((q - pair[0]).dot(way) / way.length_squared()).clamp(0.0, 1.0);
        let off = q - pair[0] - way * t;
        if off.length() < coast {
            coast = off.length();
            land = way.perp_dot(off).signum();
        }
    }
    let from = q - BAY;
    // Not quite round.
    let bite = from.length() - WIDE - 230.0 * at(p, 3_400.0, seed + 401);
    let main = -join(-land * coast, -bite, 500.0);
    let north = claw(q, (0..9).map(|i| around(72.0 + 10.0 * i as f64, 4_350.0 - 14.0 * (i * i) as f64)), 720.0, 210.0, 9);
    let west = claw(q, [DVec2::new(-2_350.0, -2_300.0), DVec2::new(-2_900.0, -1_650.0), DVec2::new(-3_250.0, -900.0)].into_iter(), 560.0, 190.0, 3);
    let mut inland = join(join(main, north, 260.0), west, 260.0);

    let turn = from.y.atan2(from.x).to_degrees();
    // A rib of rock runs out through the sand half way round.
    let rib = (-((turn + 52.0) / 1.5).powi(2)).exp();
    let bay = smoothstep(SAND.0 - 2.5, SAND.0 + 2.0, turn) * smoothstep(SAND.1 + 8.0, SAND.1 - 6.0, turn) * smoothstep(1_500.0, 700.0, bite.abs());
    let rocky = (1.0 - bay).max(rib);
    inland += 150.0 * rib * smoothstep(-700.0, -100.0, inland);
    // Rock breaks along its cracks, sand lies in one long curve with little horns.
    let ragged = 105.0 * fbm(p, 780.0, 2, 0.5, seed + 400) + 24.0 * seen(150.0) * at(p, 150.0, seed + 402) + 4.5 * seen(38.0) * at(p, 38.0, seed + 403);
    let even = 16.0 * at(p, 900.0, seed + 404) + 2.2 * seen(31.0) * at(p, 31.0, seed + 405);
    inland += lerp(even, ragged, rocky) * smoothstep(-900.0, -200.0, inland);
    (inland, rocky)
}

/// Height of the ground, given the height the grids have here.
fn height(q: DVec2, p: DVec3, old: f64, min_wavelength: f64, seed: u32) -> (f64, f64, f64, bool) {
    let (s, mut rocky) = shore(q, p, min_wavelength, seed);
    let deep = -s;
    let sand = if s < 0.0 {
        // Steep where the waves run up, then a long shallow, a bar where they break, and deep water.
        let bar = 0.75 * (-((deep - 105.0) / 34.0).powi(2)).exp();
        -(0.085 * deep.min(14.0) + 0.021 * (deep - 14.0).clamp(0.0, 330.0) + 0.012 * (deep - 344.0).max(0.0)) + bar
    } else {
        // Up to the line the highest waves reach, a flat of dry sand, then the first plants.
        0.085 * s.min(26.0) + 0.018 * (s - 26.0).clamp(0.0, 34.0) + 0.09 * (s - 60.0).max(0.0)
    };
    let rock = if rocky > 0.0 {
        let tall = 26.0 + 34.0 * at(p, 640.0, seed + 406) + 0.10 * s.clamp(0.0, 500.0);
        let foot = -(1.4 + 0.075 * deep.max(0.0)).min(12.0 + 0.012 * deep.max(0.0));
        // A shelf at the foot, washed by every wave, then the wall.
        let shelf = smoothstep(-34.0, 2.0, s);
        let wall = smoothstep(2.0, 56.0 + 18.0 * at(p, 90.0, seed + 407), s);
        lerp(lerp(foot, 0.7, shelf), tall.max(9.0), wall)
    } else {
        0.0
    };
    let mut h = lerp(sand, rock, smoothstep(0.25, 0.75, rocky));
    // Further in, the land that was there before.
    let climb = h.max(0.0) + (0.17 + 0.07 * at(p, 1_300.0, seed + 413)) * s.max(0.0);
    let hill = -join(-old.max(9.0), -climb, 60.0);
    h = lerp(h, hill, smoothstep(60.0, 700.0, s));
    h = lerp(h, old.max(9.0), smoothstep(1_500.0, 3_000.0, s));
    // The floor of the open sea.
    h = lerp(h, old.min(-4.0), smoothstep(700.0, 2_200.0, deep));
    let mut stack = false;
    if s < 60.0 && min_wavelength < 200.0 {
        for (x, y, wide, tall) in STACKS {
            let off = q - DVec2::new(x, y);
            let d = off.length();
            if d < 1.8 * wide {
                let d = d + wide * (0.20 * at(p, wide * 1.3, seed + 408) + 0.09 * at(p, wide * 0.42, seed + 409));
                let top = tall * (0.86 + 0.14 * at(p, wide * 0.8, seed + 410));
                let foot = -14.0 + 14.6 * smoothstep(1.55 * wide, 1.0 * wide, d);
                let body = foot + (top - foot) * (0.16 * smoothstep(1.02 * wide, 0.86 * wide, d) + 0.84 * smoothstep(0.90 * wide, 0.48 * wide, d));
                if body > h {
                    (h, rocky, stack) = (body, 1.0, true);
                }
            }
        }
    }
    (h, s, rocky, stack)
}

/// The shallow shelf of sand and reef along this coast, with the bay in its middle. From far above it is the one bright
/// spot on a dark shore. shelf.wgsl draws the same shape.
pub struct Shelf {
    east: DVec3,
    north: DVec3,
}

impl Shelf {
    /// `up` is the way to `MIDDLE`, `east` points along the flat map there.
    pub fn new(to_dir: impl Fn(DVec2) -> DVec3) -> Self {
        let up = to_dir(MIDDLE);
        let east = (to_dir(MIDDLE + DVec2::X * 1_000.0) - up).reject_from(up).normalize();
        Self { east, north: up.cross(east) }
    }

    /// What shelf.wgsl needs to know of it.
    pub fn shader(&self) -> String {
        let v = |name: &str, v: DVec3| format!("const SHELF_{name}: vec3f = vec3f({:?}, {:?}, {:?});\n", v.x as f32, v.y as f32, v.z as f32);
        v("EAST", self.east) + &v("NORTH", self.north) + &v("UP", self.east.cross(self.north))
    }

    /// The sea floor, given what it would be without this, and how much of it is the shelf's own, 0 to 1.
    pub fn floor(&self, dir: DVec3, old: f64) -> (f64, f64) {
        let q = DVec2::new(dir.dot(self.east), dir.dot(self.north)) * PLANET_RADIUS;
        if old >= 0.0 || (q.x + 4_000.0).abs().max(q.y.abs()) > 14_000.0 {
            return (old, 0.0);
        }
        let coast = -200.0 - 0.32 * ((q.y * q.y + 9.0e6).sqrt() - q.y);
        let u = (q.y - 700.0) / 12_600.0;
        let reach = 7_200.0 * (1.0 - u * u) + 560.0 * (q.y / 2_900.0 + 0.4).sin() + 250.0 * (q.y / 1_130.0 + 2.1 + 1.5 * (q.y / 2_300.0).sin()).sin() + 80.0 * (q.y / 310.0 + 1.0).sin();
        let inside = (q.x - coast + reach) * 0.86;
        let gap = [-5_200.0, 2_100.0, 6_900.0].into_iter().map(|c| (-((q.y - c) / 190.0f64).powi(2)).exp()).fold(0.0, f64::max);
        let patches = (q.x / 410.0 + 1.3 * (q.y / 530.0).sin()).sin() * (q.y / 370.0 + 1.1 * (q.x / 620.0).sin()).sin();
        // A crest where the swell breaks, with channels through it, a wall outside and still water behind.
        let crest = 1.4 + 9.0 * gap;
        let depth = if inside < 0.0 { crest - 0.11 * inside } else { lerp(crest, 3.6 + 1.6 * patches, smoothstep(180.0, 900.0, inside)) };
        let bowl = smoothstep(3_300.0, 4_500.0, q.distance(DVec2::new(-600.0, -300.0)));
        let own = bowl * (1.0 - smoothstep(2_500.0, 5_000.0, q.x - coast)) * smoothstep(0.0, 3.0, -old - depth);
        (lerp(old, -depth, own), own)
    }
}

/// The bay at a point of the flat map, or nothing far from it. `old` is the height of the grids there.
pub fn cove(map: DVec2, p: DVec3, axes: (DVec3, DVec3), old: f64, min_wavelength: f64, seed: u32) -> Option<Cove> {
    let q = map - MIDDLE;
    let far = q.length();
    if far > REACH {
        return None;
    }
    let (h, s, rocky, stack) = height(q, p, old, min_wavelength, seed);
    let step = min_wavelength.clamp(0.5, 60.0);
    let next = |east: f64, north: f64| (height(q + DVec2::new(east, north), p + axes.0 * east + axes.1 * north, old, min_wavelength, seed).0 - h) / step;
    let slope = DVec2::new(next(step, 0.0), next(0.0, step));
    let edge = 58.0 + 14.0 * at(p, 45.0, seed + 411) + 5.0 * at(p, 13.0, seed + 412);
    let sand = (1.0 - smoothstep(0.3, 0.6, rocky)) * smoothstep(edge + 8.0, edge - 6.0, s);
    Some(Cove { own: smoothstep(REACH, 0.72 * REACH, far), height: h, slope, sand, rocky, inland: s, stack })
}

/// Metres of water at a distance from the edge, as waves feel it: the sand's own profile, without the rocks lying on it.
/// The shader turns it back into the distance.
pub fn shoal(off: f64) -> f64 {
    0.085 * off.clamp(0.0, 14.0) + 0.021 * (off - 14.0).max(0.0)
}

/// Where to land and the tallest stack, on the flat map.
pub fn places(seed: u32, to_dir: impl Fn(DVec2) -> DVec3) -> (DVec2, DVec2) {
    let way = DVec2::from_angle(LANDING.to_radians());
    let edge = (0..800).map(|i| WIDE - 400.0 + i as f64).find(|far| {
        let q = BAY + way * *far;
        shore(q, to_dir(MIDDLE + q) * PLANET_RADIUS, 0.0, seed).0 > DRY
    });
    (MIDDLE + BAY + way * edge.unwrap_or(WIDE), MIDDLE + DVec2::new(STACKS[0].0, STACKS[0].1))
}
