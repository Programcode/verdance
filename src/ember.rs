//! The burning world: small, black and cracked by fire.
//!
//! In one place the cracks have opened into a lake of fire with a crown of black rock standing in it. From space it is an
//! eye, from the shore a burning horizon. You land in its night, where the light comes from below. The lake, the crown and
//! every crack are plain functions of the place, so what is picked from space is what is stood beside.

use glam::{DVec2, DVec3, dvec2};

use crate::body::Ground;
use crate::planet::noise::{at, fbm, hash, simplex, smoothstep, unit};
use crate::planet::{PLANET_RADIUS, Planet, Surface};

/// Metres from the planet's centre. A little over a degree across from there: the one point of light that is not a star.
const DISTANCE: f64 = 75_000_000.0;
const RADIUS: f64 = 600_000.0;
/// Where it stands over the landing spot in the jungle: degrees up, and right of the landmark.
const ABOVE: f64 = 56.0;
const ASIDE: f64 = -152.0;

/// How high the planet and the sun stand over the lake, degrees. The sun is just down, and still lights the highest tips.
const HOME_UP: f64 = 37.0;
const SUN_UP: f64 = -5.0;

/// Metres from the middle of the lake to its shore, give or take its bays.
pub const LAKE: f64 = 13_000.0;
const ISLAND: f64 = 4_000.0;
/// The ring the crown's teeth stand on.
const RING: f64 = 2_300.0;
/// The teeth: degrees round from the side you land on, height, half width, and how far off the ring. They grow on the way
/// round, from a stump to the great hook that bends back over the throat.
const TEETH: [(f64, f64, f64, f64); 7] = [
    (-58.0, 2_100.0, 430.0, 220.0),
    (-93.0, 3_500.0, 540.0, 120.0),
    (-131.0, 2_900.0, 520.0, 60.0),
    (-168.0, 4_300.0, 600.0, 0.0),
    (-207.0, 5_600.0, 680.0, 40.0),
    (-258.0, 8_600.0, 960.0, 150.0),
    (-303.0, 2_600.0, 460.0, 330.0),
];
/// Metres up where the teeth start to lean, and the most they close over the throat.
const CURL: f64 = 1_300.0;
const CLOSED: f64 = 0.8;
/// Rifts that run out from the lake when seen from space, a star with the eye in it: degrees round and metres long.
const RIFTS: [(f64, f64); 6] = [(39.0, 210e3), (84.0, 130e3), (133.0, 330e3), (188.0, 170e3), (237.0, 290e3), (298.0, 240e3)];
/// Where fire runs over the rim of the crown and down to the lake: degrees round, like the teeth.
const SPILL: f64 = 3.0;
/// Around where you set down the ground is level for this many metres.
const PAD: f64 = 15.0;

pub struct EmberGround {
    center: DVec3,
    /// Middle of the lake.
    lake: DVec3,
    /// Along the ground there, towards the planet in the sky, and to the right of that.
    onward: DVec3,
    right: DVec3,
    landing: DVec3,
    /// Height of the ground at the landing.
    pad: f64,
    /// Mountains with fire in them: middle, height, and how far their foot reaches.
    cones: Vec<(DVec3, f64, f64)>,
}

/// What is where, before any heights.
struct Place {
    /// Metres to the nearest fire, negative in it.
    bank: f64,
    /// Half the width of that fire.
    wide: f64,
    /// The same for the lake alone, ignoring what stands in it.
    lake: f64,
    /// The same for the throat of the crown and the stream that spills from it.
    spill: f64,
    /// Metres from the middle of the lake, right of it and onward.
    away: f64,
    x: f64,
    z: f64,
}

impl EmberGround {
    /// `sun` is the direction to the sun when you get there.
    pub fn new(planet: &Planet, sun: DVec3) -> Self {
        let site = planet.site();
        let ahead = site.landmark.reject_from(site.landing).normalize();
        let right = ahead.cross(site.landing);
        let (rise, flat) = ABOVE.to_radians().sin_cos();
        let (side, on) = ASIDE.to_radians().sin_cos();
        let toward = site.landing * rise + (ahead * on + right * side) * flat;
        let eye = site.landing * PLANET_RADIUS;
        let b = eye.dot(toward);
        let center = eye + toward * (-b + (b * b + DISTANCE * DISTANCE - eye.length_squared()).sqrt());
        // The place from which the planet and the sun stand where they should.
        let home = -center.normalize();
        let (h, s, q) = (HOME_UP.to_radians().sin(), SUN_UP.to_radians().sin(), home.dot(sun));
        let (a, b) = ((h - s * q) / (1.0 - q * q), (s - h * q) / (1.0 - q * q));
        let flat = home * a + sun * b;
        let lake = (flat + home.cross(sun).normalize() * (1.0 - flat.length_squared()).max(0.0).sqrt()).normalize();
        let onward = home.reject_from(lake).normalize();
        let right = onward.cross(lake);
        let mut cones = vec![(walk(lake, (onward * 0.88 - right * 0.47).normalize(), 42_000.0), 7_400.0, 19_000.0)];
        for i in 0..16 {
            let z = 1.0 - 2.0 * (i as f64 + 0.5) / 16.0;
            let (s, c) = (i as f64 * 2.399_963 + 0.7).sin_cos();
            let dir = lake * z + (onward * c + right * s) * (1.0 - z * z).sqrt();
            let r = |k| unit(hash(i, k, 3, 71));
            if dir.distance(lake) * RADIUS > 160_000.0 {
                cones.push((dir, 4_500.0 + 5_500.0 * r(0), 34_000.0 + 40_000.0 * r(1)));
            }
        }
        let mut ground = Self { center, lake, onward, right, landing: lake, pad: f64::NAN, cones };
        ground.landing = ground.find_landing();
        ground.pad = ground.shape(ground.landing, 8.0).0;
        ground
    }

    /// Dry ground a few steps from the lake, on the side from which the crown stands under the planet.
    fn find_landing(&self) -> DVec3 {
        let spot = |turn: f64, far: f64| {
            let (s, c) = turn.to_radians().sin_cos();
            walk(self.lake, self.right * s - self.onward * c, far)
        };
        let judge = |turn: f64| {
            let dry = |far: &f64| self.place(spot(turn, *far), 0.0).bank > 44.0;
            let near = (0..60).map(|i| 8_000.0 + 200.0 * i as f64).find(dry)?;
            let far = (0..=20).map(|i| near - 200.0 + 10.0 * i as f64).find(dry)?;
            let here = spot(turn, far);
            let (ahead, h) = (self.lake.reject_from(here).normalize(), self.shape(here, 8.0).0);
            let side = ahead.cross(here);
            let steep = [ahead * 20.0, ahead * -30.0, side * 25.0, side * -25.0].map(|o| (self.shape((here + o / RADIUS).normalize(), 8.0).0 - h).abs() / 25.0);
            Some((turn.abs() * 0.02 + steep.into_iter().sum::<f64>(), here))
        };
        let found = (-14..=14).filter_map(|i| judge(i as f64 * 0.7));
        found.min_by(|a, b| a.0.total_cmp(&b.0)).expect("the lake has a shore").1
    }

    fn place(&self, dir: DVec3, min: f64) -> Place {
        let p = dir * RADIUS;
        let from = (dir - self.lake) * RADIUS;
        let away = from.length();
        let (x, z) = (from.dot(self.right), from.dot(self.onward));
        // Cracks: lines along which wide noise changes sign.
        let bend = DVec3::new(at(p, 90e3, 3), at(p, 90e3, 4), at(p, 90e3, 5)) * 26e3;
        let line = |wave: f64, seed: u32| {
            let (n, slope) = simplex((p + bend) / wave, seed);
            n.abs() as f64 / (slope.length() as f64).max(0.35) * wave
        };
        // Where the nearest fire begins, and half its width.
        let nearer = |a: (f64, f64), middle: f64, half: f64| if middle - half < a.0 { (middle - half, half) } else { a };
        // `open` runs from about -1 to 1. Below 0 a crack is closed, and leaves no mark on the ground.
        let half = |widest: f64, open: f64| open * if open > 0.0 { widest } else { 70e3 };
        let mut fire = nearer((f64::MAX, 0.0), line(330e3, 10), half(1_170.0, 0.2 + at(p, 120e3, 12)));
        fire = nearer(fire, line(120e3, 11), half(620.0, at(p, 160e3, 13)));
        let small = seen(9e3, min);
        if small > 0.0 {
            fire = nearer(fire, line(17e3, 14), half(130.0, at(p, 30e3, 15)) - 40e3 * (1.0 - small));
        }
        for (middle, tall, _) in &self.cones {
            fire = nearer(fire, dir.distance(*middle) * RADIUS, tall * 0.24);
        }
        let mut rift = (f64::MAX, 0.0);
        if away < 380e3 {
            let wiggle = (8e3 * at(p, 64e3, 21) + 1_600.0 * at(p, 11e3, 22)) * smoothstep(0.0, 60e3, away);
            for (turn, long) in RIFTS {
                let (s, c) = turn.to_radians().sin_cos();
                let (across, out) = (x * c + z * s, x * s - z * c);
                if out > 0.0 {
                    rift = nearer(rift, (across + wiggle).abs(), if out < long { 760.0 * (1.0 - out / long) } else { 2.0 * (long - out) });
                }
            }
        }
        let (mut lake, mut spill) = (away - LAKE, f64::MAX);
        if away < LAKE * 2.0 {
            let mut edge = 2_300.0 * at(p, 17e3, 1) + 750.0 * at(p, 5_200.0, 2);
            for (wave, wide) in [(1_500.0, 190.0), (420.0, 60.0), (110.0, 17.0), (31.0, 4.5), (9.0, 1.2)] {
                edge += wide * seen(wave, min) * at(p, wave, 20 + wave as u32);
            }
            lake -= edge * smoothstep(LAKE * 2.0, LAKE * 1.5, away);
            let island = ISLAND + 420.0 * at(p, 2_300.0, 16) + 120.0 * at(p, 600.0, 17) * seen(600.0, min) - away;
            // Only the rifts reach the lake, and none where you land.
            fire.0 += 3_000.0 * smoothstep(9_000.0, 1_500.0, lake);
            fire = [fire, (rift.0.max(-lake), rift.1), (lake.max(island), LAKE)].into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            if away < ISLAND * 1.4 {
                // The throat, and the stream that spills from it.
                let throat = away - 1_050.0 - 160.0 * at(p, 900.0, 18);
                let (s, c) = SPILL.to_radians().sin_cos();
                let (across, down) = (x * c + z * s, x * s - z * c);
                let run = (across + 90.0 * at(p, 1_300.0, 19) * smoothstep(900.0, 1_700.0, down)).abs() - 55.0 - 45.0 * smoothstep(1_800.0, 3_600.0, down);
                spill = throat.min(if down > 0.0 { run } else { f64::MAX });
                fire = if spill < fire.0 { (spill, 100.0) } else { fire };
            }
        }
        if away >= LAKE * 2.0 {
            fire = [fire, rift, (lake, LAKE)].into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        }
        Place { bank: fire.0, wide: fire.1, lake, spill, away, x, z }
    }

    /// Metres above height 0, where the fire stands in cracks and lake, and what is there.
    fn shape(&self, dir: DVec3, min: f64) -> (f64, Place) {
        let p = dir * RADIUS;
        let here = self.place(dir, min);
        let bank = here.bank;
        let dry = bank.max(0.0);
        // Crust piles up beside the fire: a lip, then a slope, then country.
        let mut h = 2.4 * smoothstep(0.0, 9.0, dry) + 15.0 * smoothstep(8.0, 260.0, dry) + 160.0 * smoothstep(100.0, 1_400.0, dry);
        h += 1_300.0 * (1.0 - (-dry / 9_000.0).exp()) * (1.0 + 0.6 * fbm(p, 150e3, 2, 0.5, 30));
        for (middle, tall, wide) in &self.cones {
            let d = dir.distance(*middle) * RADIUS;
            if d < *wide {
                let u = d / wide * (1.0 + 0.10 * at(p, wide * 0.3, 31));
                let throat = tall * 0.24;
                h += tall * ((1.0 - u).max(0.0).powf(2.1) - 0.25 * smoothstep(throat * 2.2, throat * 0.8, d));
            }
        }
        if here.away < LAKE * 3.0 {
            // Ground thrown up around the lake when it opened. It stays clear of the shore you land on.
            let ring = (-((here.away - LAKE * 1.75) / 4_600.0).powi(2)).exp();
            h += 2_100.0 * ring * (0.65 + 0.6 * at(p, 8_200.0, 32)).max(0.05) * smoothstep(600.0, 5_000.0, here.lake) * smoothstep(0.0, 1_500.0, dry);
            if here.away < ISLAND * 1.4 {
                h = self.crown(p, &here, min);
            }
        }
        // Ridges pushed up where plates of crust met, at every size, and dying out towards the fire. The widest keep to some
        // stretches of country and leave others smooth.
        let country = smoothstep(-0.25, 0.6, at(p, 75e3, 33));
        for (i, wave) in [5.2e3, 1.9e3, 700.0, 260.0, 95.0, 34.0, 12.0, 4.3, 1.5].into_iter().enumerate() {
            let there = seen(wave, min);
            if there == 0.0 {
                break;
            }
            let n = at(p, wave, 40 + i as u32);
            let shape = if wave > 1e3 { n } else { 1.0 - 2.4 * n.abs() };
            let tall = if wave > 1e3 { 0.012 * country } else if wave > 100.0 { 0.055 } else { 0.026 };
            h += there * wave * tall * shape * smoothstep(0.0, 0.9, dry / wave);
        }
        // Slabs of broken crust along the shore, tilted this way and that, with gaps between them.
        let shelf = smoothstep(420.0, 60.0, dry) * smoothstep(1.0, 16.0, dry);
        if here.away < LAKE * 2.0 && shelf > 0.0 && min < 8.0 {
            for (size, tall) in [(13.0, 0.09), (3.6, 0.11)] {
                h += shelf * size * tall * seen(size, min) * slab(dvec2(here.x, here.z) / size, size as u32);
            }
        }
        (h, here)
    }

    /// A ring of black teeth around a throat of fire.
    fn crown(&self, p: DVec3, here: &Place, min: f64) -> f64 {
        let (x, z) = (here.x + 130.0 * at(p, 760.0, 50) * seen(760.0, min), here.z + 130.0 * at(p, 760.0, 51) * seen(760.0, min));
        let ribs = 1.0 + 0.13 * at(p, 330.0, 52) * seen(330.0, min) + 0.07 * at(p, 120.0, 53) * seen(120.0, min);
        let shore = here.bank.max(0.0);
        // The foot of it, and the wall between the teeth.
        let foot = 620.0 * smoothstep(ISLAND * 1.02, RING, here.away).powf(1.3) * smoothstep(0.0, 300.0, ISLAND * 1.12 - here.away);
        let wall = 300.0 * (-((here.away - RING) / 420.0).powi(2)).exp();
        let mut h = (foot + wall) * smoothstep(0.0, 260.0, shore) + 6.0 * smoothstep(0.0, 12.0, shore);
        for (turn, tall, wide, out) in TEETH {
            let (s, c) = turn.to_radians().sin_cos();
            let (dx, dz) = (x - (RING + out) * s, z + (RING + out) * c);
            // Wider along the ring than across it.
            let d = dvec2((dx * c + dz * s) / 1.25, dx * s - dz * c).length() * ribs / wide;
            if d < 1.5 {
                let blade = (1.0 - d / 1.5).powf(1.35);
                h = h.max(h * 0.4 + tall * blade);
            }
        }
        // Fire stands high in the throat, and falls away along the spill.
        let (s, c) = SPILL.to_radians().sin_cos();
        let down = here.x * s - here.z * c;
        if here.spill < 440.0 && here.away < ISLAND * 1.02 {
            let level = 520.0 * smoothstep(ISLAND * 0.98, RING * 0.78, down.max(here.away.min(1_100.0)));
            // Its walls rise ever steeper. Where the ground beside it is lower, it runs between banks of its own.
            let beside = here.spill.max(0.0);
            h = h.min(level + 0.6 * beside + 0.05 * beside * beside).max(level - 3.0 - 1.5 * beside);
        }
        h
    }

    fn levelled(&self, dir: DVec3, min: f64) -> (f64, Place) {
        let (mut h, here) = self.shape(dir, min);
        let near = dir.distance(self.landing) * RADIUS;
        if near < PAD * 2.4 && self.pad.is_finite() {
            let small = h - self.shape(dir, min.max(8.0)).0;
            h += (self.pad + small * 0.3 - h) * smoothstep(PAD * 2.4, PAD, near) * smoothstep(0.0, 8.0, here.bank);
        }
        (h, here)
    }

    /// Middle of the lake of fire, in planet space.
    pub fn fire(&self) -> DVec3 {
        self.center + self.lake * RADIUS
    }
}

/// Tilted slabs with gaps between them. About -1..1, one slab to a unit.
fn slab(p: DVec2, seed: u32) -> f64 {
    let base = p.floor();
    let mut near = [(f64::MAX, 0u32, DVec2::ZERO); 2];
    for i in 0..9 {
        let cell = base + dvec2((i % 3) as f64 - 1.0, (i / 3) as f64 - 1.0);
        let h = hash(cell.x as i32, cell.y as i32, seed as i32, 77);
        let part = |k: u32| (h >> (k * 8) & 255) as f64 / 255.0;
        let away = p - cell - dvec2(0.12 + 0.76 * part(0), 0.12 + 0.76 * part(1));
        let d = away.length();
        if d < near[0].0 {
            near = [(d, h, away), near[0]];
        } else if d < near[1].0 {
            near[1] = (d, h, away);
        }
    }
    let (d, h, away) = near[0];
    let (s, c) = ((h >> 16 & 255) as f64 / 255.0 * std::f64::consts::TAU).sin_cos();
    let top = 0.7 * ((h >> 24) as f64 / 255.0 - 0.5) + 0.9 * (away.x * c + away.y * s);
    let gap = smoothstep(0.0, 0.2, near[1].0 - d);
    top * gap - 0.9 * (1.0 - gap)
}

/// How far the teeth of the crown lean in at a height, metres.
fn curl(height: f64) -> f64 {
    1_500.0 * ((height - CURL).max(0.0) / 5_600.0).powf(1.9)
}

fn walk(dir: DVec3, heading: DVec3, metres: f64) -> DVec3 {
    (dir + heading * (metres / RADIUS)).normalize()
}

/// How much of a feature this wide is kept when finer detail than `min` is left out.
fn seen(wave: f64, min: f64) -> f64 {
    (wave / min.max(1e-9) - 1.0).clamp(0.0, 1.0)
}

impl Ground for EmberGround {
    fn center(&self) -> DVec3 {
        self.center
    }
    fn radius(&self) -> f64 {
        RADIUS
    }
    fn height(&self, dir: DVec3, min_wavelength: f64) -> f64 {
        self.levelled(dir, min_wavelength).0
    }
    /// The same fields as on the planet carry this world's materials: `sand` is fire, `rock` bare rock, `snow` sulphur and
    /// `forest` ash. `bank` is metres to the nearest fire. Where there is fire it counts as too deep to stand in.
    fn surface(&self, dir: DVec3, min_wavelength: f64) -> Surface {
        let (height, here) = self.levelled(dir, min_wavelength);
        let p = dir * RADIUS;
        // Cracks thinner than the detail asked for are spread out and dimmed, so from space they stay whole lines.
        let soft = (min_wavelength * 0.3).max(0.15);
        let sulphur = smoothstep(0.02, 0.5, fbm(p, 260e3, 4, 0.6, 60)) + 0.7 * smoothstep(0.35, 0.8, at(p, 5_200.0, 61));
        let steep = simplex(p / 900.0, 62).0 as f64;
        Surface {
            height,
            water: if here.bank < 0.0 { height + 1.5 } else { f64::MIN },
            bank: here.bank as f32,
            river: if here.bank < 1_000.0 { height - here.bank.max(0.0) } else { f64::MIN },
            rock: smoothstep(-0.2, 0.7, steep) as f32,
            snow: (sulphur * smoothstep(60.0, 1_400.0, here.bank)).min(1.0) as f32,
            cold: 0.0,
            sand: (smoothstep(soft, -soft, here.bank) * (2.5 * here.wide / soft).clamp(0.0, 1.0)) as f32,
            forest: smoothstep(-0.35, 0.45, fbm(p, 1_900.0, 3, 0.55, 63)) as f32,
            moisture: 0.0,
            salt: 0.0,
            shoal: 0.0,
        }
    }
    /// The crown's teeth curl in over the throat like fingers closing.
    fn overhang(&self, dir: DVec3, height: f64) -> DVec3 {
        let from = (dir - self.lake) * RADIUS;
        let away = from.length();
        if height < CURL || !(1.0..ISLAND).contains(&away) {
            return DVec3::ZERO;
        }
        let inward = -from.reject_from(dir) / away;
        inward * curl(height).min(away * CLOSED)
    }
    fn leaning(&self, dir: DVec3, height: f64) -> Option<DVec3> {
        let away = dir.distance(self.lake) * RADIUS;
        if !(1.0..ISLAND).contains(&away) {
            return None;
        }
        // Shifted rock stands a little further from the centre than it is high.
        let flat = RADIUS / (RADIUS + height);
        let shift = curl(height).min(away * CLOSED / (1.0 - CLOSED));
        let shift = curl(height - shift * shift / (2.0 * RADIUS)) * flat;
        let own = (away + shift).min(away / (1.0 - CLOSED * flat));
        Some(walk(self.lake, dir.reject_from(self.lake).normalize(), own))
    }
    fn has_air(&self) -> bool {
        false
    }
    fn gravity(&self) -> f64 {
        2.4
    }
    fn landing(&self) -> DVec3 {
        self.landing
    }
    fn landmark(&self) -> DVec3 {
        self.lake
    }
    /// The crown stands on the straight way in.
    fn swing_out(&self) -> f64 {
        12_500.0
    }
    fn detail_from_afar(&self) -> f64 {
        3.0
    }
    fn lowest(&self) -> f64 {
        500.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flight::test_bodies;

    fn beside(ground: &EmberGround, onward: f64, right: f64) -> DVec3 {
        let ahead = tangent(ground);
        (ground.landing + (ahead * onward + ahead.cross(ground.landing) * right) / RADIUS).normalize()
    }

    fn tangent(ground: &EmberGround) -> DVec3 {
        ground.lake.reject_from(ground.landing).normalize()
    }

    /// Half a millimetre along, only a break climbs this much, even on the crown.
    #[test]
    fn crust_never_breaks_underfoot() {
        let ground = &*test_bodies().ember;
        let spots = (0..30_000).map(|i| {
            let (s, c) = (i as f64 * 2.399_963).sin_cos();
            match i % 3 {
                // All over the world, all over the lake, and where people walk.
                0 => {
                    let z = 1.0 - 2.0 * (i as f64 + 0.5) / 30_000.0;
                    let r = (1.0 - z * z).sqrt();
                    DVec3::new(r * c, z, r * s)
                }
                1 => (ground.lake + (ground.onward * c + ground.right * s) * (i as f64 / RADIUS)).normalize(),
                _ => beside(ground, c * i as f64 * 0.01, s * i as f64 * 0.01),
            }
        });
        for dir in spots {
            let h = ground.height(dir, 0.0);
            assert!(h > -ground.lowest() && h < 14_000.0, "{h}");
            let next = (dir + dir.any_orthonormal_vector() * (0.0005 / RADIUS)).normalize();
            assert!((ground.height(next, 0.0) - h).abs() < 0.03, "a break at {dir}, {h} m up, {} m", ground.height(next, 0.0) - h);
        }
    }

    /// What makes the place: level dry ground, fire a short walk ahead, the crown behind it, and over that the planet, with
    /// the sun just down.
    #[test]
    fn you_land_by_the_fire_under_the_planet() {
        let bodies = test_bodies();
        let ground = &*bodies.ember;
        let spot = ground.landing;
        let h = ground.height(spot, 0.0);
        for i in 0..8 {
            let (s, c) = (i as f64 * 0.785).sin_cos();
            assert!((ground.height(beside(ground, c * 6.0, s * 6.0), 0.0) - h).abs() < 1.0);
        }
        let shore = (10..80).find(|m| ground.surface(beside(ground, *m as f64, 0.0), 0.0).water > 0.0);
        assert!(shore.is_some_and(|m| m > 25), "fire {shore:?} m ahead");
        let up = |to: DVec3| to.normalize().dot(spot).asin().to_degrees();
        let home = up(-(ground.center + spot * RADIUS));
        assert!((28.0..38.0).contains(&home), "the planet stands {home} degrees up");
        let eye = spot * (RADIUS + h + 2.0);
        let crown = (0..4_000).map(|i| {
            let (s, c) = (i as f64 * 2.399_963).sin_cos();
            let dir = (ground.lake + (ground.onward * c + ground.right * s) * (i as f64 / RADIUS)).normalize();
            let height = ground.height(dir, 60.0);
            up(dir * (RADIUS + height) + ground.overhang(dir, height) - eye)
        });
        let crown = crown.fold(0.0, f64::max);
        assert!((20.0..34.0).contains(&crown), "the crown stands {crown} degrees up");
        let sun = up(crate::trip::Sun::new(&bodies.planet).at(240.0));
        assert!((-8.0..-2.0).contains(&sun), "the sun stands {sun} degrees up");
    }

    /// What stops you is the rock you see, also where it hangs over.
    #[test]
    fn leaning_undoes_the_overhang() {
        let ground = &*test_bodies().ember;
        for i in 0..2_000 {
            let (s, c) = (i as f64 * 2.4).sin_cos();
            let dir = walk(ground.lake, ground.onward * c + ground.right * s, 2.0 * i as f64);
            let height = 9_000.0 * (i as f64 * 0.618).fract();
            let drawn = dir * (RADIUS + height) + ground.overhang(dir, height);
            if let Some(back) = ground.leaning(drawn.normalize(), drawn.length() - RADIUS) {
                let off = back.distance(dir) * RADIUS;
                assert!(off < 0.5, "{off} m off, {i} at {height}");
            }
        }
    }

    #[test]
    fn far_and_near_show_the_same_shore() {
        let ground = &*test_bodies().ember;
        for min in [40.0, 600.0, 6_000.0] {
            for i in 0..400 {
                let (s, c) = (i as f64 * 2.4).sin_cos();
                let dir = (ground.lake + (ground.onward * c + ground.right * s) * (i as f64 * 50.0 / RADIUS)).normalize();
                let off = ground.place(dir, min).lake - ground.place(dir, 0.0).lake;
                assert!(off.abs() < 1.2 * min.min(400.0), "the shore moves {off} m at detail {min}");
            }
        }
    }
}
