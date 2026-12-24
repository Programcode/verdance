//! The shape of the moon.
//!
//! `shaders/moon.wgsl` paints the same moon in the sky. Both build it from the same numbers, crater by crater, so what is
//! seen from the planet is really there. The shader works in slopes, this file in the heights that have those slopes. Below
//! the smallest craters of the picture this file goes on alone, down to the size of a boot.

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
const DEPTH: f32 = 0.17;
const CHANCE: f32 = 0.85;
/// How far a crater's skirt reaches, in its own radii.
const SKIRT: f32 = 1.6;
/// Two young craters whose bright dust shot out in long rays: middle and radius.
const STARS: [(Vec3, f32); 2] = [(Vec3::new(0.02, 0.69, 0.72353), 0.022), (Vec3::new(-0.5571, 0.7428, 0.3714), 0.011)];

pub struct MoonGround {
    moon: Moon,
    /// The moon's own axes, along which its face is painted. The basin lies along the third.
    axes: [DVec3; 3],
    landing: DVec3,
    /// Height of the ground at the landing.
    pad: f64,
    /// The crater you land beside is younger and deeper than its neighbours.
    young: Option<Young>,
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
    let i = p.floor();
    let f = p - i;
    let i = i.as_vec3();
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let h = |x: f32, y: f32, z: f32| moon_hash(i + Vec3::new(x, y, z)).x as f64;
    let near = blend(blend(h(0., 0., 0.), h(1., 0., 0.), u.x), blend(h(0., 1., 0.), h(1., 1., 0.), u.x), u.y);
    let far = blend(blend(h(0., 0., 1.), h(1., 0., 1.), u.x), blend(h(0., 1., 1.), h(1., 1., 1.), u.x), u.y);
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

impl MoonGround {
    /// `sun` is the direction to the sun when you get there.
    pub fn new(moon: Moon, sun: DVec3) -> Self {
        // The same turn as in the shader: one face always looks at the planet, the basin off to one side.
        let home = (-moon.center).normalize();
        let east = DVec3::Y.cross(home).normalize();
        let north = home.cross(east);
        let a = DVec3::new(0.914, 0.0, -0.406);
        let c = DVec3::new(-0.20, -0.26, 0.945).normalize();
        let b = c.cross(a).normalize();
        let axes = [b.cross(c).normalize(), b, c].map(|v| east * v.x + north * v.y + home * v.z);
        let mut ground = Self { moon, axes, landing: home, pad: f64::NAN, young: None };
        let (landing, metres) = ground.find_landing(home, sun);
        ground.landing = landing;
        ground.pad = ground.wild(landing, 60.0).height;
        let onward = home.reject_from(landing).normalize();
        let middle = (landing + onward * (metres * 1.002 / ground.moon.radius)).normalize();
        ground.young = Some(Young { middle, onward, right: onward.cross(landing), landing, radius: metres });
        ground
    }

    /// The rim of a wide bowl, with the planet standing over the far side and the sun low. Then the bowl's radius in metres.
    fn find_landing(&self, home: DVec3, sun: DVec3) -> (DVec3, f64) {
        let world = |n: Vec3| (0..3).map(|i| self.axes[i] * n[i] as f64).sum::<DVec3>().normalize();
        let face = |d: DVec3| Vec3::new(d.dot(self.axes[0]) as f32, d.dot(self.axes[1]) as f32, d.dot(self.axes[2]) as f32);
        let side = home.any_orthonormal_vector();
        let across = home.cross(side);
        let mut found: Vec<(f64, DVec3, f64)> = Vec::new();
        for class in [4, 5, 6] {
            let cells = (0..class).fold(FIRST, |cells, _| cells * FINER);
            for i in 0..12_000 {
                // Spots from which the planet stands 15 to 32 degrees up.
                let (turn, tilt) = (i as f64 * 2.399_963, (58.0 + 17.0 * (i as f64 * 0.618_034).fract()).to_radians());
                let look = home * tilt.cos() + (side * turn.cos() + across * turn.sin()) * tilt.sin();
                let low_sun = (look.dot(sun).asin().to_degrees() - 13.0).abs();
                if low_sun > 7.0 {
                    continue;
                }
                for (centre, radius, _) in corners(face(look) * cells).filter_map(|cell| crater(cell, cells, None)) {
                    let metres = (radius / cells) as f64 * self.moon.radius;
                    if !(3_000.0..9_000.0).contains(&metres) {
                        continue;
                    }
                    let middle = world(centre);
                    let onward = home.reject_from(middle).normalize();
                    // On the crest, on the side away from the planet.
                    let spot = (middle - onward * (metres * 1.002 / self.moon.radius)).normalize();
                    let score = low_sun / 7.0 + (metres - 5_500.0).abs() / 4_000.0 + (home.dot(spot).asin().to_degrees() - 22.0).abs() / 8.0;
                    found.push((score, spot, metres));
                }
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.x.total_cmp(&b.1.x)));
        found.dedup_by(|a, b| a.1.distance(b.1) < 1e-6);
        // Of the best, the one that is flat enough and has nothing standing in front of the planet.
        let judged = found.iter().take(80).map(|(score, spot, wide)| (score + self.trouble(*spot, home, *wide), *spot, *wide));
        judged.min_by(|a, b| a.0.total_cmp(&b.0)).map_or((home, 5_000.0), |f| (f.1, f.2))
    }

    fn trouble(&self, spot: DVec3, home: DVec3, wide: f64) -> f64 {
        let onward = home.reject_from(spot).normalize();
        let right = onward.cross(spot);
        let at = |along: f64, aside: f64| self.height((spot + (onward * along + right * aside) / self.moon.radius).normalize(), 30.0);
        let here = at(0.0, 0.0);
        let steep = [(70.0, 0.0), (-70.0, 0.0), (0.0, 70.0), (0.0, -70.0)].map(|(a, b)| (at(a, b) - here).abs() / 70.0);
        let skyline = (1..60)
            .map(|i| {
                let d = 40.0 * 1.12f64.powi(i);
                ((at(d, 0.0) - here - 2.0 - d * d / (2.0 * self.moon.radius)) / d).atan().to_degrees()
            })
            .fold(-90.0, f64::max);
        let bright = 1.0 - self.dust(spot, 300.0).low as f64;
        // The bowl should fall away right in front, evenly to both sides.
        let deep = (here - at(wide, 0.0)) / wide;
        let lean = (at(wide, wide) - at(wide, -wide)).abs() / wide;
        (0.11 - deep).max(0.0) * 25.0 + lean * 8.0 + steep.into_iter().fold(0.0, f64::max) * 6.0 + (skyline - 6.0).max(0.0) * 0.4 + (1.0 - bright) * 1.5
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
        let (wide, mid, fine) = (moon_noise(n * 1.7 + 4.0), moon_noise(n * 4.1 + 9.0), moon_noise(n * 11.0 + 2.0));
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
        out.low = low;
        out.rust = 0.55 * (1.0 - step(0.0, 0.06, (d - 0.43).abs())) * step(-0.1, 0.5, fine + mid);

        // Lowland lava has buried most of the old craters.
        let rough = 1.0 - 0.72 * out.low;
        let size = (min_wavelength * 0.5 / radius) as f32;
        let mut cells = FIRST;
        let mut metres = h * radius;
        for class in 0..CLASSES {
            let fade = 1.0 - step(0.2, 0.7, size * cells);
            if fade <= 0.0 {
                break;
            }
            // Small craters are in every ground, buried or not.
            let rough = mix(rough, 1.0, ((class as f32 - 8.0) / 5.0).clamp(0.0, 1.0));
            let (h, slope, fresh) = if class < PICTURE { painted(n, cells) } else { small(n, cells as f64, class as u32) };
            // The widest craters are shallow for their size, as real ones are.
            let k = DEPTH * fade * rough * [0.35, 0.45, 0.6, 0.8].get(class).copied().unwrap_or(1.0);
            metres += h * k as f64 * radius / cells as f64;
            out.slope += slope * k;
            out.fresh = out.fresh.max(fresh * fade);
            cells *= FINER;
        }

        for star in STARS {
            let (h, slope, fresh) = star_at(n, star, size);
            metres += h * radius;
            out.slope += slope;
            out.fresh = out.fresh.max(fresh);
        }

        // Soft, trodden-looking dust between them.
        let p = n * radius;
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
/// when the last is over 0.86. With `near`, only a crater that could reach that point.
fn crater(cell: Vec3, cells: f32, near: Option<Vec3>) -> Option<(Vec3, f32, Vec3)> {
    // Most cells away from the ground can be told without any random numbers.
    if ((cell + 0.5).length() - cells).abs() > 0.35 + 0.21 {
        return None;
    }
    if let Some(p) = near {
        let (away, up) = (cell + 0.5 - p, p / cells);
        if (away - up * away.dot(up)).length_squared() > 0.77 * 0.77 {
            return None;
        }
    }
    let spot = cell + 0.38 + moon_hash(cell + cells * 7.3) * 0.24;
    if (spot.length() - cells).abs() > 0.35 {
        return None;
    }
    let centre = spot.normalize() * cells;
    if near.is_some_and(|p| p.distance_squared(centre) > 0.49 * 0.49) {
        return None;
    }
    let s = moon_hash(Vec3::new(cell.z, cell.x, cell.y) + cells * 3.1 + 11.0);
    (s.x <= CHANCE).then(|| (centre, mix(0.10, 0.30, s.y * s.y * s.y), s))
}

fn corners(p: Vec3) -> impl Iterator<Item = Vec3> {
    let base = (p - 0.5).floor();
    (0..8).map(move |c| base + Vec3::new((c & 1) as f32, ((c >> 1) & 1) as f32, (c >> 2) as f32))
}

/// Craters of the picture near a point: height in cells, slope and fresh dust.
fn painted(n: DVec3, cells: f32) -> (f64, Vec3, f32) {
    let p = n * cells as f64;
    let mut out = (0.0, Vec3::ZERO, 0.0f32);
    for (centre, radius, s) in corners(p.as_vec3()).filter_map(|cell| crater(cell, cells, Some(p.as_vec3()))) {
        let away = p - centre.as_dvec3();
        let d = away.length() / radius as f64;
        if d > SKIRT as f64 {
            continue;
        }
        let (h, fall) = bowl(d);
        let way = (away / (d * radius as f64).max(1e-5)).as_vec3();
        out.0 += h * radius as f64;
        out.1 += way * fall as f32;
        if s.z >= 0.86 {
            // Thrown out in streaks.
            let turn = |v: Vec3, start: f32| (way.dot(v) + start).sin();
            let streak = 0.5 + 0.5 * turn(Vec3::new(5.1, -3.7, 4.3), s.x * 40.0) * turn(Vec3::new(-6.7, 5.9, 7.1), s.y * 50.0);
            let d = d as f32;
            out.2 = out.2.max(0.7 * (-d * mix(2.6, 0.9, streak)).exp() * (1.0 - step(1.0, SKIRT, d)));
        }
    }
    out
}

/// A young crater and its rays: height over the moon's radius, slope and fresh dust.
fn star_at(n: DVec3, (middle, wide): (Vec3, f32), size: f32) -> (f64, Vec3, f32) {
    const DEEP: f32 = 0.085;
    let away = n - middle.as_dvec3();
    let d = away.length() / wide as f64;
    if d > 26.0 {
        return (0.0, Vec3::ZERO, 0.0);
    }
    let fade = 1.0 - step(0.2, 0.7, size / wide);
    let way = (away / (d * wide as f64).max(1e-6)).as_vec3();
    let (h, fall) = bowl(d);
    let d = d as f32;
    let streak = (moon_noise((way * 7.0 + middle * 40.0).as_dvec3()) + 0.55 * moon_noise((way * 17.0 + Vec3::new(middle.z, middle.x, middle.y) * 30.0).as_dvec3())) as f32;
    let broken = 0.75 + 0.5 * moon_noise(n * 60.0) as f32;
    let reach = (-d * mix(0.30, 0.085, step(0.0, 0.8, streak))).exp();
    let ray = step(0.10, 0.75, streak) * reach * broken * step(0.9, 1.6, d);
    (h * (wide * DEEP * fade) as f64, way * fall as f32 * DEEP * fade, ray.max(0.95 * (-(d - 1.0).max(0.0) * 1.5).exp()) * (1.0 - step(16.0, 26.0, d)))
}

/// Craters too small for the picture. Most are worn soft, a few are sharp and bright.
///
/// At this size the ground across one crater is flat, so the work happens on the plane touching it.
fn small(n: DVec3, cells: f64, class: u32) -> (f64, Vec3, f32) {
    let p = n * cells;
    let base = (p - 0.5).floor();
    let corner = IVec3::new(base.x as i32, base.y as i32, base.z as i32);
    let up = n.as_vec3();
    let bend = 0.5 / cells as f32;
    let from = (base - p).as_vec3();
    let mut out = (0.0f64, Vec3::ZERO, 0.0f32);
    for c in 0..8 {
        let o = IVec3::new(c & 1, (c >> 1) & 1, c >> 2);
        let cell = from + o.as_vec3();
        // Most cells away from the ground can be told without any random numbers.
        let above = (cell + 0.5).dot(up);
        if above.abs() > 0.35 + 0.22 || (cell + 0.5 - up * above).length_squared() > 0.70 * 0.70 {
            continue;
        }
        let h = hash(corner.x + o.x, corner.y + o.y, corner.z + o.z, 900 + class);
        let more = h.wrapping_mul(0x9e37_79b1);
        let last = more.wrapping_mul(0x85eb_ca6b);
        let part = |h: u32, k: u32| ((h >> (k * 10)) & 1023) as f32 / 1023.0;
        if part(h, 0) > CHANCE {
            continue;
        }
        let spot = cell + 0.38 + Vec3::new(part(h, 1), part(h, 2), part(more, 0)) * 0.24;
        let above = spot.dot(up);
        let flat = spot - up * above;
        // Fades out where the shader's rule drops a crater, so a rounding error never cuts one.
        let there = 1.0 - step(0.31, 0.35, (above + flat.length_squared() * bend).abs());
        let size = part(more, 1);
        let radius = mix(0.10, 0.30, size * size * size);
        let d = flat.length() / radius;
        if d > SKIRT || there == 0.0 {
            continue;
        }
        let age = part(last, 1);
        let (h, fall) = bowl(d as f64);
        let (h, fall) = (h as f32, fall as f32);
        // Old bowls have slumped to a dish without a rim.
        let worn = (1.0 - (d / 1.3) * (d / 1.3)).max(0.0);
        let (dish, dish_fall) = (-0.33 * worn * worn, 4.0 * 0.33 * worn * d / (1.3 * 1.3));
        let sharp = step(0.55, 0.95, age);
        out.0 += (mix(dish, h, sharp) * radius * there) as f64;
        out.1 -= flat / (d * radius).max(1e-5) * mix(dish_fall, fall, sharp) * there;
        out.2 = out.2.max(step(0.9, 0.97, age) * 0.6 * (-d * 1.3).exp() * (1.0 - step(1.0, SKIRT, d)) * there);
    }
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
        MoonGround::new(Moon { center, radius: 1_737_000.0 }, center.any_orthonormal_vector())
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
