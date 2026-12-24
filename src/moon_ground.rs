//! The shape of the moon.
//!
//! `shaders/moon.wgsl` paints the same moon in the sky. Both build it from the same numbers, crater by crater, so what is
//! seen from the planet is really there. The shader works in slopes, this file in heights. Those craters keep their place and
//! width here, but get the depth, worn edges, terraces and peaks real ones have. Between and below them this file goes on
//! alone, down to the size of a boot.
//!
//! Around the landing the older, softer shapes stay, with one great crater laid out by hand.

use std::cell::{Cell, RefCell};

use glam::{DVec3, IVec3, Vec3};

use crate::body::Ground;
use crate::moon::Moon;
use crate::planet::Surface;
use crate::planet::noise::{at, hash, simplex, smoothstep};

/// Size classes of craters in the sky's picture, and the first class's cells per radius.
const PICTURE: usize = 8;
const FIRST: f32 = 5.0;
const FINER: f32 = 1.7;
/// All size classes. The last has craters about a boot across.
const CLASSES: usize = 25;
/// Where the second lattices of small craters start counting.
const SECOND: usize = 40;
const DEPTH: f32 = 0.17;
const CHANCE: f32 = 0.85;
/// How far a crater's skirt reaches, in its own radii.
const SKIRT: f32 = 1.6;
/// The great fresh crater you fly over on the way down: metres from the landing towards the planet and to the right, and radius.
const OVERFLOWN: (f64, f64, f64) = (70_000.0, 31_000.0, 15_500.0);
/// Two young craters whose bright dust shot out in long rays: middle and radius.
const STARS: [(Vec3, f32); 2] = [(Vec3::new(0.02, 0.69, 0.72353), 0.022), (Vec3::new(-0.5571, 0.7428, 0.3714), 0.011)];

/// Where you land, along the moon's own axes: the rim of a wide bowl, with the planet standing over the far side and the sun
/// low. Then the bowl's radius in metres.
const LANDING: [f64; 3] = [0.3441792091748807, 0.93837932303551, 0.031383404391041377];
const BESIDE: f64 = 5_969.528_849_003_836;

pub struct MoonGround {
    moon: Moon,
    /// The moon's own axes, along which its face is painted. The basin lies along the third.
    axes: [DVec3; 3],
    landing: DVec3,
    /// Height of the ground at the landing.
    pad: f64,
    /// The crater you land beside is younger and deeper than its neighbours.
    young: Option<Young>,
    /// Middle of the crater on the way down.
    overflown: DVec3,
}

/// A crater that has not had time to wear down. Its middle, and the way from the landing across it.
struct Young {
    middle: DVec3,
    onward: DVec3,
    right: DVec3,
    landing: DVec3,
    /// Metres from the middle to the crest.
    radius: f64,
}

/// The ground at one point.
#[derive(Default)]
struct Dust {
    height: f64,
    /// Rise over run of the craters and rings.
    slope: Vec3,
    /// Old dark lava.
    low: f32,
    /// Bright young dust.
    fresh: f32,
    rust: f32,
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn step(a: f32, b: f32, x: f32) -> f32 {
    smoothstep(a as f64, b as f64, x as f64) as f32
}

fn blend(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Faster than the library's on older processors.
fn floor(v: f32) -> f32 {
    let t = v as i32 as f32;
    if t > v { t - 1.0 } else { t }
}

fn fract(v: Vec3) -> Vec3 {
    v - v.map(floor)
}

/// As in the shader, number for number.
fn moon_hash(p: Vec3) -> Vec3 {
    let mut q = fract(p * Vec3::new(0.1031, 0.1030, 0.0973));
    q += Vec3::splat(q.dot(Vec3::new(q.y, q.x, q.z) + 33.33));
    fract((Vec3::new(q.x, q.x, q.y) + Vec3::new(q.y, q.x, q.x)) * Vec3::new(q.z, q.y, q.x))
}

/// Smooth noise around 0, as in the shader.
/// In doubles: a single holds a place on the moon only to a hand's width, and its heights to some millimetres.
fn moon_noise(p: DVec3) -> f64 {
    between(noise_corners(p.floor().as_vec3()), p)
}

/// The same for three wide waves. Neighbouring points mostly lie between the same corners, so the last ones are remembered.
fn wide_noise(places: [DVec3; 3]) -> [f64; 3] {
    thread_local!(static LAST: Cell<[(Vec3, [f64; 8]); 3]> = const { Cell::new([(Vec3::NAN, [0.0; 8]); 3]) });
    let mut last = LAST.get();
    let mut moved = false;
    let out = std::array::from_fn(|k| {
        let i = places[k].floor().as_vec3();
        if last[k].0 != i {
            (last[k], moved) = ((i, noise_corners(i)), true);
        }
        between(last[k].1, places[k])
    });
    if moved {
        LAST.set(last);
    }
    out
}

fn noise_corners(i: Vec3) -> [f64; 8] {
    std::array::from_fn(|c| moon_hash(i + Vec3::new((c & 1) as f32, (c >> 1 & 1) as f32, (c >> 2) as f32)).x as f64)
}

fn between(h: [f64; 8], p: DVec3) -> f64 {
    let f = p - p.floor();
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let near = blend(blend(h[0], h[1], u.x), blend(h[2], h[3], u.x), u.y);
    let far = blend(blend(h[4], h[5], u.x), blend(h[6], h[7], u.x), u.y);
    blend(near, far, u.z) * 2.0 - 1.0
}

/// One crater: height over radius and its slope along `d`, distance from the middle in radii.
/// A bowl with a flat floor, a sharp rim, then a skirt.
fn bowl(d: f64) -> (f64, f64) {
    const RIM: f64 = 0.28;
    if d < 1.0 {
        let d3 = d * d * d;
        (d3 * d - 1.0 + RIM, 4.0 * d3)
    } else {
        let skirt = (-(d - 1.0) * 5.0).exp() * (1.0 - smoothstep(1.3, SKIRT as f64, d));
        (RIM * skirt, -5.0 * RIM * skirt)
    }
}

/// A crater as impacts really leave them: height and slope over its radius at `d` radii from the middle.
///
/// Small ones are bowls. From some 9 km radius the walls slump into terraces around a flat floor, and the middle springs
/// back as a peak. `fresh` goes from 0, worn to a shallow dish, to 1, sharp and deep. `broken` is noise here, by size in radii.
fn impact(d: f32, way: Vec3, metres: f32, fresh: f32, seed: f32, broken: impl Fn(f64) -> f32) -> (f32, f32) {
    // Rims are never quite round.
    let turn = |v: Vec3, start: f32| (way.dot(v) + seed * start).sin();
    let (wide, narrow) = (turn(Vec3::new(2.3, -1.9, 2.7), 21.0), turn(Vec3::new(-6.1, 7.3, 5.2), 47.0));
    let large = step(6_500.0, 13_000.0, metres);
    let (slumps, crags) = if large > 0.0 { (large * broken(0.55), large * broken(0.17)) } else { (0.0, 0.0) };
    let ragged = 0.035 * wide + 0.030 * narrow * turn(Vec3::new(9.7, 8.3, -11.9), 63.0) * (1.0 - large) + 0.060 * slumps + 0.022 * crags;
    let d = d * (1.0 + ragged * step(0.3, 0.8, d));
    // Depth from rim to floor hardly grows any more once a crater is wide.
    let deep = mix(0.36, 0.21, large) * (14_000.0 / metres.max(14_000.0)).powf(0.62) * mix(0.34, 1.0, fresh);
    let rim = deep * mix(0.07, 0.23, fresh);
    if d >= 1.0 {
        let fall = mix(3.2, 5.5, fresh);
        let skirt = (-(d - 1.0) * fall).exp() * (1.0 - step(1.25, SKIRT, d));
        let hummocks = 1.0 + (0.45 * narrow * (1.0 - large) + 0.8 * crags + 0.5 * slumps) * fresh * step(1.0, 1.15, d);
        return (rim * skirt * hummocks, -fall * rim * skirt);
    }
    // A bowl, or a wall around a floor that is flatter the wider the crater.
    let floor = mix(0.12, 0.60, large);
    let t = ((d - floor) / (1.0 - floor)).max(0.0);
    let bend = mix(1.9, 1.35, large);
    // Slabs of the wall slid down and lie as steps.
    let slabs = large * fresh * 0.92 * step(0.0, 0.15, t) * step(1.0, 0.86, t) * (0.75 + 0.5 * slumps).min(1.0);
    let steps = 3.2 * std::f32::consts::TAU;
    let turn = t * steps + 1.6 * wide + 2.2 * slumps + 0.5 * crags;
    let slid = (t + slabs * turn.sin() / steps + 0.022 * crags * step(0.05, 0.25, t) * step(1.0, 0.9, t)).clamp(0.0, 1.0);
    // A worn rim is round, not edged.
    let slid = mix(slid, slid * slid * (3.0 - 2.0 * slid), 0.8 * (1.0 - fresh));
    let mut h = rim - deep * (1.0 - slid.powf(bend));
    let mut fall = deep * bend * slid.powf(bend - 1.0) / (1.0 - floor) * (1.0 + slabs * turn.cos());
    // Several summits share one broken foot.
    if large > 0.0 && d < 0.36 {
        let near = 1.0 - d / 0.36;
        let tall = large * mix(0.20, 0.62, fresh) * deep;
        let ridges = (1.10 - 0.75 * crags.abs() + 0.45 * slumps) * (1.0 - 0.22 * broken(0.08).abs());
        h += tall * near.powf(1.5) * mix(1.0, ridges, step(0.0, 0.05, d));
        fall -= tall * 1.5 * near.sqrt() / 0.36;
    }
    (h, fall)
}

/// Noise at a place in metres, by its size in radii of a crater. What is too small to see is left out.
fn broken(p: DVec3, radius: f64, min_wavelength: f64) -> impl Fn(f64) -> f32 {
    move |size| {
        let wave = size * radius;
        let seen = (wave / min_wavelength.max(1e-9) - 1.0).clamp(0.0, 1.0) as f32;
        if seen == 0.0 { 0.0 } else { seen * simplex(p / wave, 740).0 }
    }
}

/// Bright dust a young crater threw out, at `d` radii: a blanket round the rim and broken rays out to `reach` radii.
fn rays(d: f32, way: Vec3, seed: f32, reach: f32) -> f32 {
    let from = way.as_dvec3();
    let streak = (moon_noise(from * 4.3 + seed as f64 * 90.0) + 0.6 * moon_noise(from * 11.0 + seed as f64 * 70.0)) as f32;
    let broken = 0.65 + 0.5 * (d * 4.1 + seed * 60.0 + 3.0 * streak).sin() * (d * 1.7 + 5.0 * streak).sin();
    let out = (d - 1.0).max(0.0);
    let blanket = 0.8 * (-out * mix(3.6, 1.7, step(-0.5, 0.6, streak))).exp();
    let ray = step(0.02, 0.50, streak) * (-out * 0.36).exp() * broken * 1.15;
    // The floor is mostly dark melt.
    blanket.max(ray) * (1.0 - step(0.55 * reach, reach, d)) * mix(0.35, 1.0, step(0.40, 0.95, d))
}

impl MoonGround {
    pub fn new(moon: Moon) -> Self {
        // The same turn as in the shader: one face always looks at the planet, the basin off to one side.
        let home = (-moon.center).normalize();
        let east = DVec3::Y.cross(home).normalize();
        let north = home.cross(east);
        let a = DVec3::new(0.914, 0.0, -0.406);
        let c = DVec3::new(-0.20, -0.26, 0.945).normalize();
        let b = c.cross(a).normalize();
        let axes = [b.cross(c).normalize(), b, c].map(|v| east * v.x + north * v.y + home * v.z);
        let mut ground = Self { moon, axes, landing: home, pad: f64::NAN, young: None, overflown: DVec3::ZERO };
        let landing = (0..3).map(|i| axes[i] * LANDING[i]).sum::<DVec3>().normalize();
        let metres = BESIDE;
        ground.landing = landing;
        let onward = home.reject_from(landing).normalize();
        let middle = (landing + onward * (metres * 1.002 / ground.moon.radius)).normalize();
        ground.overflown = (landing + (onward * OVERFLOWN.0 + onward.cross(landing) * OVERFLOWN.1) / ground.moon.radius).normalize();
        ground.young = Some(Young { middle, onward, right: onward.cross(landing), landing, radius: metres });
        ground.pad = ground.wild(landing, 60.0).height;
        ground
    }

    fn dust(&self, dir: DVec3, min_wavelength: f64) -> Dust {
        let mut out = self.wild(dir, min_wavelength);
        // A level place to set down, with its small dents left in.
        let near = dir.distance(self.landing) * self.moon.radius;
        if near < 45.0 && self.pad.is_finite() {
            out.height += (self.pad - self.wild(dir, min_wavelength.max(60.0)).height) * smoothstep(45.0, 13.0, near);
        }
        out
    }

    /// The ground before anything was levelled.
    fn wild(&self, dir: DVec3, min_wavelength: f64) -> Dust {
        let radius = self.moon.radius;
        let n = DVec3::new(dir.dot(self.axes[0]), dir.dot(self.axes[1]), dir.dot(self.axes[2]));
        let [wide, mid, fine] = wide_noise([n * 1.7 + 4.0, n * 4.1 + 9.0, n * 11.0 + 2.0]);
        let mut out = Dust::default();
        // Broad swells. The picture's slopes would add up to 50 km here, too much for a round moon and too gentle to miss.
        let mut h = wide * 0.0025 + mid * 0.0018 + fine * 0.0014;

        // The basin: a dark floor inside three broken rings.
        let d = n.z.clamp(-1.0, 1.0).acos() + mid * 0.035 + fine * 0.012;
        // The picture draws the rings steeper than rock could stand. Here they keep their places and rise six to eight kilometres.
        let inward = Vec3::new(-n.x as f32, -n.y as f32, 0.0).normalize_or_zero();
        for (at, wide, steep) in [(0.27, 0.030, 26.0), (0.41, 0.034, 17.0), (0.60, 0.042, 9.0)] {
            let steep = steep * 0.4;
            let off = (d - at) / wide;
            if off.abs() < 5.0 {
                let ridge = (-off * off).exp() * steep * (0.75 + 0.6 * mid);
                h += ridge * wide * wide * 0.5;
                out.slope += inward * (ridge * off * wide) as f32;
            }
        }
        // Lava lies a little lower than the highlands.
        let floor = 1.0 - smoothstep(0.24, 0.29, d);
        let lava = smoothstep(0.02, 0.34, wide + 0.35 * mid + 0.12 * fine) * smoothstep(0.42, 0.62, d);
        let moat = 0.75 * (1.0 - smoothstep(0.0, 0.035, (d - 0.345).abs())) * smoothstep(-0.2, 0.3, mid);
        let low = lava.max(floor).max(moat);
        h -= 0.0014 * low;
        let (d, mid, fine, low) = (d as f32, mid as f32, fine as f32, low as f32);
        // Around the landing everything stays as it was laid out by hand.
        let calm = self.young.as_ref().map_or(1.0, |y| {
            let d = dir.distance(y.middle) * radius / y.radius;
            smoothstep(1.12, 2.0, d) as f32
        });
        // Lava ran into every bay, so its shore is sharp and ragged.
        let between = low * (1.0 - low);
        let low = if calm * between > 0.001 {
            let shore = low + calm * 1.2 * between * (simplex(n * radius / 41_000.0, 720).0 + 0.6 * simplex(n * radius / 12_500.0, 721).0);
            mix(low, step(0.34, 0.62, shore), calm * 0.85)
        } else {
            low
        };
        out.low = low;
        out.rust = 0.55 * (1.0 - step(0.0, 0.06, (d - 0.43).abs())) * step(-0.1, 0.5, fine + mid);

        // Lowland lava has buried most of the old craters.
        let rough = 1.0 - 0.72 * out.low;
        let size = (min_wavelength * 0.5 / radius) as f32;
        let mut cells = FIRST;
        let mut metres = h * radius;
        let turned = turn(n);
        // Inside a young crater, 1.
        let mut swept = 0.0f32;
        let away = dir - self.overflown;
        let d = (away.length() * radius / OVERFLOWN.2) as f32;
        if d < 7.0 {
            let way = away.normalize_or_zero();
            let own = |v: DVec3| Vec3::new(v.dot(self.axes[0]) as f32, v.dot(self.axes[1]) as f32, v.dot(self.axes[2]) as f32);
            let way = own(way);
            if d < SKIRT {
                let (h, fall) = impact(d, way, OVERFLOWN.2 as f32, 1.0, 0.37, broken(dir * radius, OVERFLOWN.2, min_wavelength));
                metres += h as f64 * OVERFLOWN.2;
                out.slope += way * fall;
                swept = 1.0 - step(0.95, 1.5, d);
            }
            out.fresh = rays(d, way, 0.37, 7.0);
        }
        for class in 0..CLASSES {
            let fade = 1.0 - step(0.2, 0.7, size * cells);
            if fade <= 0.0 {
                break;
            }
            // Small craters are in every ground, buried or not.
            let rough = mix(rough, 1.0, ((class as f32 - 8.0) / 5.0).clamp(0.0, 1.0));
            // No old small craters inside a young large one.
            let rough = rough * (1.0 - 0.8 * swept);
            let mut add = |(h, slope, fresh): (f64, Vec3, f32), k: f32, cells: f32| {
                metres += h * k as f64 * radius / cells as f64;
                out.slope += slope * k;
                out.fresh = out.fresh.max(fresh * fade);
            };
            if class < PICTURE {
                let wide = radius as f32 / cells;
                if calm < 1.0 {
                    // The widest craters are shallow for their size, as real ones are.
                    let k = DEPTH * fade * rough * [0.35, 0.45, 0.6, 0.8].get(class).copied().unwrap_or(1.0);
                    add(painted(n, cells, class, None, min_wavelength).0, k * (1.0 - calm), cells);
                }
                if calm > 0.0 {
                    let (crater, clean) = painted(n, cells, class, Some(wide), min_wavelength);
                    add(crater, fade * rough * calm, cells);
                    swept = swept.max(clean * calm);
                    // More of them between the picture's, on a lattice turned so that the two never line up.
                    if class >= 3 {
                        let (more, clean) = painted(turned, cells * 1.31, PICTURE + class, Some(wide / 1.31), min_wavelength);
                        let (h, slope, fresh) = more;
                        add((h, turn_back(slope), fresh), fade * rough * calm, cells * 1.31);
                        swept = swept.max(clean * calm);
                    }
                }
            } else {
                // The wider of these are as deep as real ones. Underfoot they are gentler, or nobody could walk.
                let k = DEPTH * fade * rough * (1.0 + 1.1 * calm * step(300.0, 2_500.0, radius as f32 / cells));
                add(small(n, cells as f64, class), k, cells);
                if calm > 0.0 && class < 12 {
                    let (h, slope, fresh) = small(turned, cells as f64 * 1.31, SECOND + class);
                    add((h, turn_back(slope), fresh), k * calm, cells * 1.31);
                }
            }
            cells *= FINER;
        }

        for star in STARS {
            let (h, slope, fresh) = star_at(n, star, size, radius);
            metres += h * radius;
            out.slope += slope;
            out.fresh = out.fresh.max(fresh);
        }

        let p = n * radius;
        // Four billion years of thrown-out rubble: highlands are rough at every size, lava plains nearly level.
        let hills = calm * mix(1.0, 0.16, out.low) * (1.0 - 0.6 * swept);
        if hills > 0.0 {
            for (i, (wave, steep)) in [(31_000.0, 0.030), (11_500.0, 0.034), (4_700.0, 0.036), (1_900.0, 0.036), (780.0, 0.034), (330.0, 0.028)].into_iter().enumerate() {
                let fade = (wave / min_wavelength.max(1e-9) - 1.0).clamp(0.0, 1.0) as f32;
                if fade == 0.0 {
                    break;
                }
                let (v, s) = simplex(p / wave, 730 + i as u32);
                // Folded a little, so hills have crests.
                let bent = (v * v + 0.03).sqrt();
                let k = fade * hills * steep;
                metres += ((v * 0.45 - bent * 0.9) * k) as f64 * wave;
                out.slope += s * ((0.45 - 0.9 * v / bent) * k);
            }
        }
        // Soft, trodden-looking dust between them.
        for (i, wave) in [900.0, 210.0, 47.0, 11.0, 2.6].into_iter().enumerate() {
            let fade = (wave / min_wavelength.max(1e-9) - 1.0).clamp(0.0, 1.0) as f32;
            if fade == 0.0 {
                break;
            }
            let (v, s) = simplex(p / wave, 700 + i as u32);
            metres += (v * fade * 0.022) as f64 * wave;
            out.slope += s * fade * 0.022;
        }
        if let Some(young) = &self.young
            && dir.distance_squared(young.middle) < (young.radius * 1.7 / radius).powi(2)
        {
            let (h, slope, fresh) = young.at(dir, radius, min_wavelength);
            metres += h;
            let slope = DVec3::new(slope.dot(self.axes[0]), slope.dot(self.axes[1]), slope.dot(self.axes[2]));
            out.slope += slope.as_vec3();
            out.fresh = out.fresh.max(fresh);
        }
        out.height = metres;
        out
    }
}

/// Summits on the far rim as seen from the landing: degrees right of the planet, height, and how far their foot reaches.
/// The gap in the middle is the planet's.
const SUMMITS: [(f64, f64, f64); 8] =
    [(-57.0, 260.0, 900.0), (-41.0, 340.0, 1_250.0), (-26.0, 520.0, 1_500.0), (-17.5, 230.0, 800.0), (19.0, 300.0, 1_000.0), (30.0, 470.0, 1_450.0), (38.5, 280.0, 850.0), (54.0, 380.0, 1_200.0)];

/// The peaks in the middle: metres right of it and onward, height, foot, and how much longer than wide.
const PEAKS: [(f64, f64, f64, f64, f64); 3] = [(-260.0, 120.0, 960.0, 1_150.0, 1.35), (760.0, 330.0, 610.0, 850.0, 1.2), (-1_150.0, -160.0, 330.0, 620.0, 1.3)];

impl Young {
    /// What this crater adds to the ground: height, rise over run in world axes, and bright dust.
    fn at(&self, dir: DVec3, moon: f64, min_wavelength: f64) -> (f64, DVec3, f32) {
        let seen = |wave: f64| (wave / min_wavelength.max(1e-9) - 1.0).clamp(0.0, 1.0);
        let p = dir * moon;
        let away = (dir - self.middle) * moon;
        let dist = away.length();
        let out = away / dist.max(1.0);
        let from_pad = dir.distance(self.landing) * moon;
        // The crest wanders, except where you land.
        let free = smoothstep(150.0, 1_800.0, from_pad);
        let wander = free * (190.0 * at(p, 3_100.0, 760) + 70.0 * at(p, 1_050.0, 761) * seen(1_000.0));
        let inward = self.radius + wander - dist;
        let (mut height, mut slope) = (0.0, 0.0);

        // The wall gives way gently at the crest, then falls at some 30 degrees. Slabs of it have slid and lie as terraces.
        const DEEP: f64 = 1_320.0;
        const WIDE: f64 = 3_700.0;
        let t = inward - 10.0;
        if t > 0.0 {
            let (t, soft) = if t < 60.0 { (t * t / 120.0, t / 60.0) } else { (t - 30.0, 1.0) };
            let u = t / WIDE;
            let slabs = smoothstep(0.06, 0.20, u) * smoothstep(1.0, 0.75, u) * smoothstep(-0.35, 0.35, at(p, 2_600.0, 762)) * seen(900.0);
            let turn = std::f64::consts::TAU * (u * 3.6 + 0.35 * at(p, 4_200.0, 763));
            let u2 = (u + 0.72 * slabs * turn.sin() / (std::f64::consts::TAU * 3.6)).clamp(0.0, 1.0);
            let left = 1.0 - u2;
            height -= DEEP * (1.0 - left.powf(1.25));
            slope += DEEP / WIDE * 1.25 * left.powf(0.25) * (1.0 + 0.72 * slabs * turn.cos()) * soft;
        }
        let mut lean = DVec3::ZERO;
        // Rock that sprang back in the middle: a sharp peak and a lower one beside it, tall enough to catch the sun while the
        // floor lies in the shadow of the wall. They share a ridge, so the higher ground wins instead of adding up.
        let mut middle = 0.0;
        for (right, onward, tall, wide, long) in PEAKS {
            let from = away - self.right * right - self.onward * onward;
            let (along, across) = (from.dot(self.right) * 0.94 + from.dot(self.onward) * 0.34, from.dot(self.onward) * 0.94 - from.dot(self.right) * 0.34);
            let r = (along / long).hypot(across) / wide;
            if r < 1.0 {
                let rough = smoothstep(0.02, 0.35, r) * (0.34 * at(p, 640.0, 764).abs() * seen(640.0) + 0.13 * at(p, 230.0, 768).abs() * seen(230.0));
                let left = 1.0 - r;
                let h = tall * ((left * left + 0.0002).sqrt() - 0.014).max(0.0).powf(1.2) * (1.0 - rough);
                if h > middle {
                    middle = h;
                    lean = from / -from.length().max(1.0) * (tall / wide * 1.2 * left.powf(0.2));
                }
            }
        }
        height += middle;
        // The rim: low waves all round, and summits left and right of the planet.
        let crest = smoothstep(-1_500.0, -150.0, inward) * smoothstep(900.0, 100.0, inward) * free;
        height += crest * (70.0 * at(p, 1_700.0, 765) + 30.0 * at(p, 560.0, 766) * seen(560.0));
        for (degrees, tall, wide) in SUMMITS {
            let (s, c) = f64::to_radians(degrees).sin_cos();
            // Along that line of sight to where it meets the rim again.
            let far = 2.0 * self.radius * c * 1.04;
            let from = (dir - self.landing) * moon - (self.onward * c + self.right * s) * far;
            let from = from - dir * from.dot(dir);
            let r = from.length();
            if r < wide {
                // Ridges run down from the top.
                let ribs = 1.0 - 0.28 * (at(p, 620.0, 767) * seen(620.0)).abs() * smoothstep(0.0, 0.4, r / wide) * 2.0;
                let left = 1.0 - r / wide;
                let blunt = (left * left + 0.0004).sqrt() - 0.02;
                height += tall * blunt.max(0.0).powf(1.35) * ribs;
                lean -= from / r.max(1.0) * (tall / wide * 1.35 * left.powf(0.35));
            }
        }
        let bright = 0.42 * smoothstep(-0.35, 0.0, inward / self.radius) * smoothstep(0.55, 0.15, inward / self.radius);
        (height, out * slope + lean, bright as f32 * free as f32)
    }
}

/// The crater in one cell of the picture, if it has one: middle and radius in cells, and its three random numbers. It is young
/// when the last is over 0.86.
fn crater(cell: Vec3, cells: f32) -> Option<(Vec3, f32, Vec3)> {
    // Most cells away from the ground can be told without any random numbers.
    if ((cell + 0.5).length() - cells).abs() > 0.35 + 0.21 {
        return None;
    }
    let spot = cell + 0.38 + moon_hash(cell + cells * 7.3) * 0.24;
    if (spot.length() - cells).abs() > 0.35 {
        return None;
    }
    let centre = spot.normalize() * cells;
    let s = moon_hash(Vec3::new(cell.z, cell.x, cell.y) + cells * 3.1 + 11.0);
    (s.x <= CHANCE).then(|| (centre, mix(0.10, 0.30, s.y * s.y * s.y), s))
}

/// Do something with the picture's craters around a point. Neighbouring points mostly share them, so the last ones of every
/// lattice are remembered.
fn craters(p: Vec3, cells: f32, lattice: usize, each: impl FnMut(&(Vec3, f32, Vec3))) {
    type Last = RefCell<(Vec3, Vec<(Vec3, f32, Vec3)>)>;
    thread_local!(static LAST: [Last; 2 * PICTURE] = const { [const { RefCell::new((Vec3::NAN, Vec::new())) }; 2 * PICTURE] });
    let base = (p - 0.5).floor();
    LAST.with(|last| {
        let (at, found) = &mut *last[lattice].borrow_mut();
        if *at != base {
            *at = base;
            found.clear();
            found.extend((0..8).filter_map(|c| crater(base + Vec3::new((c & 1) as f32, (c >> 1 & 1) as f32, (c >> 2) as f32), cells)));
        }
        found.iter().for_each(each);
    })
}

/// Craters of the picture near a point: height in cells, slope and fresh dust, then how far this is inside a young one. With
/// the metres of a cell they have the shape of real ones, without it that of the picture.
fn painted(n: DVec3, cells: f32, lattice: usize, metres: Option<f32>, min_wavelength: f64) -> ((f64, Vec3, f32), f32) {
    let p = n * cells as f64;
    let mut out = (0.0, Vec3::ZERO, 0.0f32);
    let mut swept = 0.0f32;
    craters(p.as_vec3(), cells, lattice, |&(centre, radius, s)| {
        let away = p - centre.as_dvec3();
        let d = away.length() / radius as f64;
        let young = s.z >= 0.86;
        let reach = if metres.is_some() && young { 0.47 / radius } else { SKIRT };
        if d > reach as f64 {
            return;
        }
        let way = (away / (d * radius as f64).max(1e-5)).as_vec3();
        let near = d as f32;
        if let Some(cell) = metres {
            let fresh = step(0.25, 0.95, s.z);
            if near < SKIRT {
                let (h, fall) = impact(near, way, radius * cell, fresh, s.x, broken(p * cell as f64, (radius * cell) as f64, min_wavelength));
                out.0 += (h * radius) as f64;
                out.1 += way * fall;
                swept = swept.max(step(0.6, 0.95, fresh) * (1.0 - step(0.9, 1.4, near)));
            }
            if young {
                // Dust darkens with age. Only the last few still shine.
                out.2 = out.2.max(mix(0.20, 1.0, step(0.92, 0.985, s.z)) * rays(near, way, s.x, reach));
            }
            return;
        }
        let (h, fall) = bowl(d);
        out.0 += h * radius as f64;
        out.1 += way * fall as f32;
        if young {
            // Thrown out in streaks.
            let turn = |v: Vec3, start: f32| (way.dot(v) + start).sin();
            let streak = 0.5 + 0.5 * turn(Vec3::new(5.1, -3.7, 4.3), s.x * 40.0) * turn(Vec3::new(-6.7, 5.9, 7.1), s.y * 50.0);
            out.2 = out.2.max(0.7 * (-near * mix(2.6, 0.9, streak)).exp() * (1.0 - step(1.0, SKIRT, near)));
        }
    });
    (out, swept)
}

/// The moon turned about a slanting axis, for a second set of craters.
const TURN: glam::DMat3 = glam::DMat3::from_cols_array(&[0.36, 0.48, -0.8, -0.8, 0.60, 0.0, 0.48, 0.64, 0.60]);

fn turn(n: DVec3) -> DVec3 {
    TURN * n
}

fn turn_back(slope: Vec3) -> Vec3 {
    (TURN.transpose() * slope.as_dvec3()).as_vec3()
}

/// A young crater and its rays: height over the moon's radius, slope and fresh dust.
fn star_at(n: DVec3, (middle, wide): (Vec3, f32), size: f32, moon: f64) -> (f64, Vec3, f32) {
    let away = n - middle.as_dvec3();
    let d = away.length() / wide as f64;
    if d > 26.0 {
        return (0.0, Vec3::ZERO, 0.0);
    }
    let fade = 1.0 - step(0.2, 0.7, size / wide);
    let way = (away / (d * wide as f64).max(1e-6)).as_vec3();
    let d = d as f32;
    let (h, fall) = if d < SKIRT { impact(d, way, wide * moon as f32, 1.0, middle.x, broken(n * moon, wide as f64 * moon, 2.0 * size as f64 * moon)) } else { (0.0, 0.0) };
    let streak = (moon_noise((way * 7.0 + middle * 40.0).as_dvec3()) + 0.55 * moon_noise((way * 17.0 + Vec3::new(middle.z, middle.x, middle.y) * 30.0).as_dvec3())) as f32;
    let broken = 0.75 + 0.5 * moon_noise(n * 60.0) as f32;
    let reach = (-d * mix(0.30, 0.085, step(0.0, 0.8, streak))).exp();
    let ray = step(0.10, 0.75, streak) * reach * broken * step(0.9, 1.6, d);
    ((h * wide * fade) as f64, way * fall * fade, ray.max(0.95 * (-(d - 1.0).max(0.0) * 1.5).exp()) * (1.0 - step(16.0, 26.0, d)))
}

/// One of the small craters: the corner of its cell beside the first, its place in there, and its radius in cells.
struct Pit {
    corner: Vec3,
    within: Vec3,
    radius: f32,
    age: f32,
}

/// Do something with the small craters in the eight cells from `base` on. As in `craters`, the last of every lattice are
/// remembered.
fn pits(base: DVec3, cells: f64, lattice: usize, each: impl FnMut(&Pit)) {
    type Last = RefCell<(DVec3, Vec<Pit>)>;
    thread_local!(static LAST: [Last; SECOND + CLASSES] = const { [const { RefCell::new((DVec3::NAN, Vec::new())) }; SECOND + CLASSES] });
    LAST.with(|last| {
        let (at, found) = &mut *last[lattice].borrow_mut();
        if *at != base {
            *at = base;
            found.clear();
            for c in 0..8 {
                let o = IVec3::new(c & 1, (c >> 1) & 1, c >> 2);
                let cell = base.as_ivec3() + o;
                let h = hash(cell.x, cell.y, cell.z, 900 + lattice as u32);
                let more = h.wrapping_mul(0x9e37_79b1);
                let last = more.wrapping_mul(0x85eb_ca6b);
                let part = |h: u32, k: u32| ((h >> (k * 10)) & 1023) as f32 / 1023.0;
                let within = Vec3::new(part(h, 1), part(h, 2), part(more, 0)) * 0.24;
                // Only cells the ground passes through the middle of have one.
                if part(h, 0) > CHANCE || ((cell.as_dvec3() + 0.38 + within.as_dvec3()).length() - cells).abs() > 0.36 {
                    continue;
                }
                let size = part(more, 1);
                found.push(Pit { corner: o.as_vec3(), within, radius: mix(0.10, 0.30, size * size * size), age: part(last, 1) });
            }
        }
        found.iter().for_each(each);
    })
}

/// Craters too small for the picture. Most are worn soft, a few are sharp and bright.
///
/// At this size the ground across one crater is flat, so the work happens on the plane touching it.
fn small(n: DVec3, cells: f64, lattice: usize) -> (f64, Vec3, f32) {
    let p = n * cells;
    let base = (p - 0.5).floor();
    let up = n.as_vec3();
    let bend = 0.5 / cells as f32;
    let from = (base - p).as_vec3();
    let mut out = (0.0f64, Vec3::ZERO, 0.0f32);
    pits(base, cells, lattice, |&Pit { corner, within, radius, age }| {
        let spot = from + corner + 0.38 + within;
        let above = spot.dot(up);
        let flat = spot - up * above;
        // Fades out where the shader's rule drops a crater, so a rounding error never cuts one.
        let there = 1.0 - step(0.31, 0.35, (above + flat.length_squared() * bend).abs());
        let d = flat.length() / radius;
        if d > SKIRT || there == 0.0 {
            return;
        }
        let (h, fall) = bowl(d as f64);
        let (h, fall) = (h as f32, fall as f32);
        // Old bowls have slumped to a dish without a rim.
        let worn = (1.0 - (d / 1.3) * (d / 1.3)).max(0.0);
        let (dish, dish_fall) = (-0.33 * worn * worn, 4.0 * 0.33 * worn * d / (1.3 * 1.3));
        let sharp = step(0.55, 0.95, age);
        out.0 += (mix(dish, h, sharp) * radius * there) as f64;
        out.1 -= flat / (d * radius).max(1e-5) * mix(dish_fall, fall, sharp) * there;
        out.2 = out.2.max(step(0.9, 0.97, age) * 0.6 * (-d * 1.3).exp() * (1.0 - step(1.0, SKIRT, d)) * there);
    });
    out
}

impl Ground for MoonGround {
    fn center(&self) -> DVec3 {
        self.moon.center
    }
    fn radius(&self) -> f64 {
        self.moon.radius
    }
    fn height(&self, dir: DVec3, min_wavelength: f64) -> f64 {
        self.dust(dir, min_wavelength).height
    }
    /// The same fields as on the planet carry moon materials: `rock` bare rock, `snow` bright young dust thrown out by
    /// craters, `sand` dark old lava, `forest` rust. What is left is grey highland dust. Never wet.
    fn surface(&self, dir: DVec3, min_wavelength: f64) -> Surface {
        let g = self.dust(dir, min_wavelength);
        Surface {
            height: g.height,
            water: f64::MIN,
            bank: f32::MAX,
            river: f64::MIN,
            rock: step(0.42, 0.75, g.slope.length()),
            snow: g.fresh.min(0.8),
            cold: 0.0,
            sand: g.low,
            forest: g.rust,
            moisture: 0.0,
            salt: 0.0,
            shoal: 0.0,
            climb: 0.0,
        }
    }
    fn has_air(&self) -> bool {
        false
    }
    fn gravity(&self) -> f64 {
        1.62
    }
    /// The planet in the sky.
    fn facing(&self) -> DVec3 {
        -self.moon.center
    }
    fn painted(&self) -> bool {
        true
    }
    fn landing(&self) -> DVec3 {
        self.landing
    }
    fn lowest(&self) -> f64 {
        28_000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moon() -> MoonGround {
        let center = DVec3::new(2.1e7, 1.3e7, -3.3e7);
        MoonGround::new(Moon { center, radius: 1_737_000.0 })
    }

    #[test]
    fn dust_never_breaks_underfoot_and_stays_above_its_lowest() {
        let m = moon();
        for i in 0..40_000 {
            let z = 1.0 - 2.0 * (i as f64 + 0.5) / 40_000.0;
            let (s, c) = (i as f64 * 2.399_963).sin_cos();
            let r = (1.0 - z * z).sqrt();
            let dir = DVec3::new(r * c, z, r * s);
            let h = m.height(dir, 0.0);
            assert!(h > -m.lowest() && h < 28_000.0, "{h}");
            // Half a millimetre along, only a break climbs this much.
            let next = (dir + dir.any_orthonormal_vector() * (0.0005 / m.radius())).normalize();
            assert!((m.height(next, 0.0) - h).abs() < 0.004, "a break at {dir}");
        }
    }

    #[test]
    fn far_and_near_show_the_same_craters() {
        let m = moon();
        let (e, n) = (m.landing().any_orthonormal_vector(), m.landing().cross(m.landing().any_orthonormal_vector()));
        // The young crater is half as deep as the coarsest detail is wide, so a point there says less about its surroundings.
        for (min, allowed) in [(40.0, 8.0), (600.0, 90.0), (6_000.0, 900.0)] {
            for i in 0..60 {
                let at = |x: f64, y: f64| (m.landing() + (e * x + n * y) / m.radius()).normalize();
                let (s, c) = (i as f64 * 2.4).sin_cos();
                let (x, y) = (c * i as f64 * 900.0, s * i as f64 * 900.0);
                let mut mean = 0.0;
                for k in 0..100 {
                    let o = |k: i32| (k as f64 / 10.0 - 0.45) * min;
                    mean += m.height(at(x + o(k % 10), y + o(k / 10)), 0.0) / 100.0;
                }
                let d = m.height(at(x, y), min) - mean;
                assert!(d.abs() < allowed, "{d} m off at detail {min}");
            }
        }
    }

    #[test]
    fn you_land_level_with_the_planet_in_the_sky() {
        let m = moon();
        let spot = m.landing();
        let up = (-m.center()).normalize().dot(spot).asin().to_degrees();
        assert!((12.0..35.0).contains(&up), "the planet stands {up} degrees up");
        let side = spot.any_orthonormal_vector();
        for k in 0..8 {
            let turn = glam::DQuat::from_axis_angle(spot, k as f64 * 0.785) * side;
            let h = m.height((spot + turn * (12.0 / m.radius())).normalize(), 0.0);
            assert!((h - m.height(spot, 0.0)).abs() < 1.5);
        }
    }

    /// Flight stands just over the crest for the look back at the planet.
    #[test]
    fn the_young_crater_is_deep_and_its_crest_can_be_walked() {
        // The very place the trip lands.
        let m = crate::trip::Sun::bodies(std::sync::Arc::new(crate::planet::Planet::new(1))).moon;
        let spot = m.landing();
        let onward = (-m.center()).normalize().reject_from(spot).normalize();
        let right = onward.cross(spot);
        let at = |ahead: f64, aside: f64| m.height((spot + (onward * ahead + right * aside) / m.radius()).normalize(), 0.5) - m.height(spot, 0.0);
        let deepest = (20..80).map(|i| at(i as f64 * 100.0, 0.0)).fold(0.0, f64::min);
        assert!((-2_300.0..-1_300.0).contains(&deepest), "{deepest} m deep");
        for side in [-10.0, 0.0, 10.0] {
            for i in 0..35 {
                let step = at(i as f64 * 2.0 + 2.0, side) - at(i as f64 * 2.0, side);
                assert!(step.abs() / 2.0 < 1.0, "a step of {step} m over 2 m, {} m out", i * 2);
            }
        }
    }
}
