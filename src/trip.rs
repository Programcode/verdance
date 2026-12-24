//! The scripted trip: orbit, down to the ridge, a walk, and back up.
//!
//! The camera is a pure function of the clock and the planet, so the same frame
//! number is always the same picture. Places are measured from the landing spot
//! towards the landmark, so the trip follows the site if the planet changes.

use std::sync::Mutex;

use glam::{DQuat, DVec2, DVec3, Vec3, dvec2};

use crate::bowback::Bowbacks;
use crate::flora::Kind;
use crate::forest::{Placement, Trunk, place};
use crate::flight::{Ground, arc, parked, surface_point, tangent, walk_over};
use crate::gpu::Gpu;
use crate::planet::{PLANET_RADIUS, Planet};
use crate::renderer::Renderer;
use crate::sound::Stance;
use crate::view::View;

pub const SHOTS: [&str; 8] = ["orbit", "break", "descent", "approach", "landing", "canopy", "walk", "takeoff"];
/// When each shot is best framed, in seconds.
const SHOT_TIMES: [f64; 8] = [7.0, 26.0, 52.0, 80.0, 105.0, 131.0, 144.0, 184.0];

/// About when a trip to the moon gets there.
const VISIT: f64 = 240.0;

const TOUCHDOWN: f64 = 100.0;
const STEP_OUT: f64 = 108.0;
/// When the walk turns to the river.
const TO_THE_SHORE: f64 = 135.0;
const LIFT_OFF: f64 = 170.0;
pub const DURATION: f64 = 214.0;

const COCKPIT: f64 = 2.6;
const EYE: f64 = 1.68;
/// Metres from one footfall to the next.
const STRIDE: f64 = 0.92;
/// Pictures are composed for this shape.
const ASPECT: f64 = 16.0 / 9.0;

/// A trip that plays by itself.
pub trait Script: Send + Sync {
    /// Seconds.
    fn duration(&self) -> f64;
    fn shot_time(&self, name: &str) -> Option<f64>;
    fn view(&self, time: f64) -> View;
    /// Where the lander stands, when it is not the one the camera rides in.
    fn lander(&self, time: f64) -> Option<(DVec3, DQuat)>;
    /// What the ship is doing.
    fn ship(&self, _time: f64) -> crate::ship::State {
        crate::ship::State::default()
    }
    /// Let `dt` seconds pass for the animals of this trip.
    fn live(&self, _gpu: &Gpu, _renderer: &mut Renderer, _time: f64, _dt: f64) {}
    fn chapter(&self, time: f64) -> &'static str;
    /// Metres above the ground straight below.
    fn clearance(&self, eye: DVec3) -> f64;
    /// Which body is below, by its place in `Bodies::list`, the way up from it, and the
    /// height of its ground.
    fn ground(&self, eye: DVec3) -> (usize, DVec3, f64);
    /// Metres along the ground to the landing.
    fn distance(&self, eye: DVec3) -> f64;
    fn on_foot(&self, time: f64) -> bool;
    /// How the one who travels sits or stands, for the ear.
    fn stance(&self, time: f64) -> Stance {
        let foot = self.on_foot(time);
        Stance { aloft: !foot, out: foot as u32 as f64, ..Default::default() }
    }
    /// Metres from the eye to the nearest bark.
    fn nearest_trunk(&self, _eye: DVec3) -> Option<f64> {
        None
    }
}

impl Script for Trip<'_> {
    fn duration(&self) -> f64 {
        DURATION
    }
    fn shot_time(&self, name: &str) -> Option<f64> {
        shot_time(name)
    }
    fn view(&self, time: f64) -> View {
        self.view(time)
    }
    fn lander(&self, time: f64) -> Option<(DVec3, DQuat)> {
        self.lander(time)
    }
    fn live(&self, gpu: &Gpu, renderer: &mut Renderer, time: f64, dt: f64) {
        self.live(gpu, renderer, time, dt);
    }
    fn chapter(&self, time: f64) -> &'static str {
        Trip::chapter(time)
    }
    fn clearance(&self, eye: DVec3) -> f64 {
        self.clearance(eye)
    }
    fn ground(&self, eye: DVec3) -> (usize, DVec3, f64) {
        let dir = eye.normalize();
        (0, dir, self.planet.height(dir, 0.0))
    }
    fn distance(&self, eye: DVec3) -> f64 {
        self.distance(eye)
    }
    fn on_foot(&self, time: f64) -> bool {
        Trip::on_foot(time)
    }
    fn stance(&self, time: f64) -> Stance {
        let leg = self.legs.iter().rfind(|l| time >= l.start);
        let steps = leg.map_or(0.0, |l| (l.before + l.walked(time).0) / STRIDE) as u32;
        Stance { aloft: !(TOUCHDOWN..LIFT_OFF).contains(&time), out: outside(time), steps, force: 0.9 }
    }
    fn nearest_trunk(&self, eye: DVec3) -> Option<f64> {
        self.nearest_trunk(eye)
    }
}

/// Camera in the air. Distances in metres: behind the landing (away from the
/// landmark), to the right, and above the landing.
struct AirKey {
    time: f64,
    back: f64,
    side: f64,
    height: f64,
}

const fn air(time: f64, back: f64, side: f64, height: f64) -> AirKey {
    AirKey { time, back, side, height }
}

const DOWN: [AirKey; 11] = [
    air(0.0, 900_000.0, -190_000.0, 560_000.0),
    air(12.0, 560_000.0, -100_000.0, 400_000.0),
    air(26.0, 82_000.0, -16_000.0, 98_000.0),
    air(52.0, 40_000.0, -10_500.0, 21_000.0),
    air(68.0, 13_000.0, -5_600.0, 5_400.0),
    air(80.0, 4_200.0, -900.0, 1_150.0),
    air(91.0, 364.0, -30.0, 172.0),
    air(92.5, 234.0, -15.0, 135.0),
    air(96.8, 42.0, 0.0, 37.0),
    air(98.2, 11.6, 0.0, 13.0),
    air(TOUCHDOWN, 0.0, 0.0, COCKPIT),
];

/// The way in swings out to the open side, over the tallest trees and down along
/// the river, so nothing stands between the eye and the summit. Seconds, then
/// metres onward and towards the open side, on top of `DOWN`.
const SWING: [(f64, f64, f64); 6] = [
    (80.0, 0.0, 0.0),
    (92.2, 103.0, 122.0),
    (96.8, 47.0, 36.5),
    (98.2, 16.5, 14.0),
    (99.2, 3.4, 3.2),
    (TOUCHDOWN, 0.0, 0.0),
];

const UP: [AirKey; 7] = [
    air(LIFT_OFF, 0.0, 0.0, COCKPIT),
    air(174.0, 14.0, -3.0, 40.0),
    air(180.0, 420.0, -160.0, 420.0),
    air(187.0, 4_800.0, -1_900.0, 3_600.0),
    air(196.0, 48_000.0, -15_000.0, 38_000.0),
    air(205.0, 330_000.0, -80_000.0, 210_000.0),
    air(DURATION, 760_000.0, -160_000.0, 480_000.0),
];

#[derive(Clone, Copy)]
enum Subject {
    /// The summit.
    Ridge,
    /// The way the feet are going, or towards the ridge when still.
    Path,
    /// The low sun, level with the ground.
    Sun,
}

/// What the camera looks at and where that sits in the picture: 0 is the
/// middle, 1 the right or top edge.
struct LookKey {
    time: f64,
    subject: Subject,
    across: f64,
    rise: f64,
    fov: f64,
}

const fn look(time: f64, subject: Subject, across: f64, rise: f64, fov: f64) -> LookKey {
    LookKey { time, subject, across, rise, fov }
}

/// From the break in the clouds to the landing the summit keeps the same side
/// of the picture, with the rest of the ridge falling away on the other. That
/// is what makes the place on the ground the place seen from space.
const SIDE: f64 = -0.34;

const LOOKS: [LookKey; 20] = [
    look(0.0, Subject::Ridge, SIDE * 0.5, -0.10, 0.80),
    look(9.0, Subject::Ridge, SIDE, 0.02, 0.62),
    look(26.0, Subject::Ridge, SIDE * 0.4, 0.16, 0.24),
    look(45.0, Subject::Ridge, SIDE, 0.20, 0.78),
    look(80.0, Subject::Ridge, SIDE, 0.45, 0.95),
    look(94.0, Subject::Ridge, SIDE, 0.66, 1.08),
    look(101.0, Subject::Ridge, SIDE, 0.74, 1.12),
    look(107.0, Subject::Ridge, SIDE, 0.74, 1.12),
    look(112.0, Subject::Path, 0.0, -0.10, 1.0),
    look(123.0, Subject::Path, 0.0, -0.22, 1.0),
    look(129.0, Subject::Ridge, SIDE * 0.3, 0.02, 1.22),
    look(134.0, Subject::Ridge, SIDE * 0.3, -0.06, 1.22),
    look(139.0, Subject::Path, 0.0, -0.10, 1.0),
    look(143.5, Subject::Sun, 0.5, 0.05, 1.0),
    look(147.0, Subject::Sun, 0.42, 0.0, 1.0),
    look(153.0, Subject::Ridge, SIDE, 0.50, 1.05),
    look(158.5, Subject::Path, 0.0, 0.02, 0.92),
    look(164.0, Subject::Path, 0.0, -0.04, 0.92),
    look(172.0, Subject::Ridge, SIDE, 0.70, 1.08),
    look(DURATION, Subject::Ridge, 0.0, -0.18, 0.87),
];

/// One stretch of walking, resting at both ends.
struct Leg {
    start: f64,
    end: f64,
    from: DVec2,
    to: DVec2,
    /// Sideways bulge of the path, metres.
    bend: f64,
    /// Walked before this leg, so footsteps carry on in rhythm.
    before: f64,
    /// Ground along the path every tenth of a metre, as smooth as a body
    /// carries it: knees take up ledges and stones.
    level: Vec<f64>,
}

impl Leg {
    fn length(&self) -> f64 {
        // Close enough for a gentle bend.
        self.from.distance(self.to) + 8.0 / 3.0 * self.bend * self.bend / self.from.distance(self.to)
    }

    /// Metres walked and current speed.
    fn walked(&self, time: f64) -> (f64, f64) {
        const RAMP: f64 = 1.1;
        let whole = self.end - self.start;
        let top = self.length() / (whole - RAMP);
        let t = (time - self.start).clamp(0.0, whole);
        let ease = |t: f64| {
            let x = (t / RAMP).clamp(0.0, 1.0);
            // Integral of a smoothstep speed ramp.
            (RAMP * (x * x * x - 0.5 * x * x * x * x) + (t - RAMP).max(0.0), x * x * (3.0 - 2.0 * x))
        };
        if t < whole * 0.5 {
            let (d, v) = ease(t);
            (d * top, v * top)
        } else {
            let (d, v) = ease(whole - t);
            (self.length() - d * top, v * top)
        }
    }

    fn at(&self, metres: f64) -> DVec2 {
        let t = (metres / self.length()).clamp(0.0, 1.0);
        let across = (self.to - self.from).normalize().perp();
        self.from.lerp(self.to, t) + across * self.bend * 4.0 * t * (1.0 - t)
    }

    fn ground(&self, metres: f64) -> f64 {
        let x = (metres * 10.0).clamp(0.0, self.level.len() as f64 - 1.001);
        let i = x as usize;
        self.level[i] + (self.level[i + 1] - self.level[i]) * x.fract()
    }

    fn heading(&self, metres: f64) -> DVec2 {
        let t = (metres / self.length()).clamp(0.0, 1.0);
        let whole = self.to - self.from;
        (whole + whole.normalize().perp() * self.bend * 4.0 * (1.0 - 2.0 * t)).normalize()
    }
}

/// A tree as something that hides what is behind it.
#[derive(Clone, Copy)]
struct Crown {
    base: DVec3,
    /// Lowest leaves and top, metres above sea level.
    low: f64,
    top: f64,
    radius: f64,
    /// Rock or fallen wood: hides everything down to the ground and can't be walked through.
    solid: bool,
}

/// Trees and small trees within sight of a place.
fn crowns(planet: &Planet, forest: &Placement, around: DVec3) -> Vec<Crown> {
    let mut out = Vec::new();
    for (layer, bare) in [(place::CANOPY, 0.45), (place::MID, 0.2), (place::SHRUB, 0.2)] {
        let mut cells = Vec::new();
        let range = if layer == place::SHRUB { 60.0 } else { 260.0 };
        forest.cells_near(planet, layer, around, range, &mut Default::default(), &mut cells);
        for (id, _) in cells {
            let patch = forest.grow(planet, id);
            out.extend(patch.plants.iter().filter_map(|p| {
                let base = patch.origin + Vec3::from(p.pos).as_dvec3();
                let shape = &forest.plants[(p.shape_sky_random & 0xfff) as usize];
                let scale = (p.yaw_scale >> 16) as f64 / 4096.0;
                let (ground, height) = (base.length() - PLANET_RADIUS, shape.height as f64 * scale);
                let solid = matches!(shape.kind, Kind::Boulder | Kind::Log | Kind::Giant);
                let seen = height > if solid { 0.7 } else { 2.0 };
                (seen && base.distance(around) < range).then(|| Crown {
                    base,
                    low: if solid { ground - 1.0 } else { ground + height * bare },
                    top: ground + height,
                    radius: shape.crown_radius as f64 * scale,
                    solid,
                })
            }));
        }
    }
    out
}

pub struct Trip<'a> {
    planet: &'a Planet,
    landing: DVec3,
    /// Along the ground from the landing towards the landmark, and to the right.
    onward: DVec3,
    right: DVec3,
    base: f64,
    summit: DVec3,
    /// +1 if the ridge falls away to the right of the summit, -1 if to the left.
    open: f64,
    legs: Vec<Leg>,
    /// Trunks around the landing: place and radius.
    trees: Vec<(DVec2, f64)>,
    /// Everything tall enough to hide the summit: place, and what stands there.
    crowns: Vec<(DVec2, Crown)>,
    sun: Sun,
    lander: (DVec3, DQuat),
    /// Extra height that keeps the flight clear of hills, ten a second.
    lift: Vec<f64>,
    /// A pair that drinks far off, against the light, once the walk comes out by the water.
    bowbacks: Mutex<Option<Bowbacks>>,
}

impl<'a> Trip<'a> {
    pub fn new(planet: &'a Planet) -> Self {
        Self::among(planet, &[], &[])
    }

    /// The trip through the forest as it grows, led round its trees.
    pub fn through(planet: &'a Planet, forest: &Placement) -> Self {
        let landing = surface_point(planet, planet.site().landing);
        let crowns = crowns(planet, forest, landing);
        Self::among(planet, &forest.trunks_near(planet, landing, 90.0), &crowns)
    }

    /// The trip with its walk led round these trees.
    fn among(planet: &'a Planet, trees: &[Trunk], crowns: &[Crown]) -> Self {
        let site = planet.site();
        let landing = site.landing;
        let onward = tangent(site.landmark, landing);
        let right = onward.cross(landing);
        let mut trip = Self {
            planet,
            landing,
            onward,
            right,
            base: planet.height(landing, 0.0),
            summit: surface_point(planet, site.landmark),
            open: 1.0,
            legs: Vec::new(),
            trees: Vec::new(),
            crowns: Vec::new(),
            sun: Sun::new(planet),
            lander: parked(&Ground::of(planet), landing, onward),
            lift: Vec::new(),
            bowbacks: Mutex::new(None),
        };
        trip.open = if trip.depth_beside(1.0) >= trip.depth_beside(-1.0) { 1.0 } else { -1.0 };
        let middle = landing * (PLANET_RADIUS + trip.base);
        trip.trees = (trees.iter())
            .map(|t| (dvec2((t.base - middle).dot(onward), (t.base - middle).dot(right)), t.radius as f64))
            .collect();
        trip.crowns = (crowns.iter())
            .map(|c| (dvec2((c.base - middle).dot(onward), (c.base - middle).dot(right)), *c))
            .collect();
        trip.plan_walk();
        trip.plan_lift();
        trip
    }

    fn live(&self, gpu: &Gpu, renderer: &mut Renderer, time: f64, dt: f64) {
        let mut known = self.bowbacks.lock().unwrap();
        if time < TO_THE_SHORE {
            // The trip has started over.
            if known.take().is_some() {
                renderer.props.list.clear();
            }
            return;
        }
        let eye = self.view(time).eye;
        let fresh = known.is_none();
        let pair = known.get_or_insert_with(|| {
            let mut pair = Bowbacks::new(renderer.forest.planet().clone(), renderer.forest.placement.clone());
            let at = self.view(shot_time("walk").expect("one of the shots"));
            pair.against(at.eye, at.sun_dir.as_dvec3());
            pair
        });
        // They have been there since the walk turned to the shore, wherever the trip is first looked at.
        let steps = if fresh { ((time - TO_THE_SHORE) * 10.0) as usize } else { 0 };
        for dt in std::iter::repeat_n(0.1, steps).chain([dt]) {
            pair.live(gpu, &mut renderer.props, &renderer.forest, eye, self.landing * PLANET_RADIUS, false, dt);
        }
    }

    /// How far the skyline leads the eye away on one side of the summit.
    fn depth_beside(&self, side: f64) -> f64 {
        let eye = self.landing * (PLANET_RADIUS + self.base + EYE);
        (2..12)
            .map(|i| {
                let turn = DVec2::from_angle(side * i as f64 * 0.09);
                let (angle, far) = (0..40)
                    .map(|j| 600.0 * 1.09_f64.powi(j))
                    .map(|far| {
                        let dir = self.spot(turn * far);
                        let to = dir * (PLANET_RADIUS + self.planet.height(dir, 200.0)) - eye;
                        ((to.dot(self.landing) / to.length()).asin(), far)
                    })
                    .max_by(|a, b| a.0.total_cmp(&b.0))
                    .unwrap();
                if angle > 0.05 { (far / 600.0).ln() } else { 0.0 }
            })
            .sum()
    }

    /// Door, then in under the trees with a view of the ridge, then the river
    /// bank in the low sun, then home.
    fn plan_walk(&mut self) {
        let door = dvec2(2.6, -1.6 * self.open);
        // Into the picture: a little to the open side of the summit.
        let into = DVec2::from_angle(0.45 * self.open);
        let level = |a: DVec2, b: DVec2| (self.worst_step(a, b) - 0.3).clamp(0.0, 0.6) * 3.0;
        let trees = self.pick(|p, s| {
            let clear = if self.sees_summit(p) { 0.0 } else { 3.0 };
            s.forest as f64 * 1.5 - clear - (p.length() - 32.0).abs() / 25.0 + p.normalize().dot(into) * 1.2
                - level(door, p)
                - self.blocked(door, p, 1.6)
                + self.framed(p) * 8.0
                + self.summit_shows(p).min(0.9) * 8.0
                + self.under_leaves(p) * 2.5
                - self.crowded(p) * 3.0
        });
        // Then the water's edge, where the low sun comes across the river.
        let sun = self.sun.at(140.0);
        let sun = dvec2(sun.dot(self.onward), sun.dot(self.right)).normalize();
        let shore = self.pick(|p, s| {
            let edge = (1..=12)
                .map(|i| i as f64)
                .find(|far| {
                    let s = self.planet.surface(self.spot(p + sun * *far), 0.0);
                    s.water > s.height + 0.1
                })
                .map_or(-3.0, |far| 3.0 - (far - 5.0).abs() * 0.4);
            edge + self.sun_shows(p, sun) * 4.0 - (s.height - self.base).abs() * 0.3
                - (p.distance(trees) - 24.0).abs() / 8.0
                + self.summit_shows(p) * 2.0
                - level(trees, p)
                - level(p, door)
                - self.blocked(trees, p, -1.2)
                - self.blocked(p, door, 1.5)
        });
        let stops = [(door, 110.5, trees, 128.0, 1.6), (trees, TO_THE_SHORE, shore, 146.5, -1.2), (shore, 150.5, door, 166.5, 1.5)];
        let mut before = 0.0;
        for (from, start, to, end, bend) in stops {
            let mut leg = Leg { start, end, from, to, bend, before, level: Vec::new() };
            leg.level = self.carried(&leg);
            before += leg.length();
            self.legs.push(leg);
        }
    }

    /// Ground under a path after a body has smoothed it.
    fn carried(&self, leg: &Leg) -> Vec<f64> {
        let n = (leg.length() * 10.0) as usize + 2;
        let raw: Vec<f64> = (0..n).map(|i| self.planet.height(self.spot(leg.at(i as f64 * 0.1)), 0.0)).collect();
        (0..n)
            .map(|i| {
                // Exact at both ends, where someone stands still and legs meet.
                let width = ((i.min(n - 1 - i) as f64 - 2.0) * 0.4).clamp(0.2, 9.0);
                let (mut sum, mut weight) = (0.0, 0.0);
                for d in -24i64..=24 {
                    let w = (-(d as f64 / width).powi(2)).exp();
                    sum += raw[(i as i64 + d).clamp(0, n as i64 - 1) as usize] * w;
                    weight += w;
                }
                sum / weight
            })
            .collect()
    }

    /// A large number if a walk between two places brushes a tree.
    fn blocked(&self, from: DVec2, to: DVec2, bend: f64) -> f64 {
        let leg = Leg { start: 0.0, end: 1.0, from, to, bend, before: 0.0, level: Vec::new() };
        // Long things are about as wide as a third of their length.
        let stones = self.crowns.iter().filter(|(_, c)| c.solid).map(|(at, c)| (*at, c.radius * 0.6));
        let solid: Vec<_> = self.trees.iter().copied().chain(stones).filter(|(t, _)| t.length() < 70.0).collect();
        let near = |p: DVec2| solid.iter().map(|(t, r)| t.distance(p) - r).fold(f64::MAX, f64::min);
        let worst = (0..=60).map(|i| near(leg.at(leg.length() * i as f64 / 60.0))).fold(f64::MAX, f64::min);
        if worst < 1.6 { 20.0 } else { 0.0 }
    }

    /// How much of the summit and the wall under it can be seen past the trees, 0 to 1.
    fn summit_shows(&self, p: DVec2) -> f64 {
        self.summit_shows_from(p, self.planet.height(self.spot(p), 0.0) + EYE)
    }

    /// The same from an eye that many metres above sea level.
    fn summit_shows_from(&self, p: DVec2, eye: f64) -> f64 {
        let dir = self.spot(p);
        let to = self.summit - dir * (PLANET_RADIUS + eye);
        let rise = to.dot(dir) / (to - dir * to.dot(dir)).length();
        let middle = dvec2(to.dot(self.onward), to.dot(self.right)).normalize();
        let rays = [-0.10, -0.05, 0.0, 0.05, 0.10].iter().flat_map(|turn| [0.45, 0.65, 0.82, 0.98].map(|up| (*turn, up)));
        let clear = rays.filter(|(turn, up)| {
            let ray = DVec2::from_angle(*turn).rotate(middle);
            !self.crowns.iter().any(|(at, c)| {
                let d = *at - p;
                let (along, aside) = (d.dot(ray), d.perp_dot(ray).abs());
                // Fallen giants stand tallest at one end, which may be the near one.
                let reach = if c.solid { (along - c.radius).max(1.0) } else { along };
                let height = eye + reach * rise * up;
                along > 1.0 && ((aside < c.radius * 0.75 && height > c.low && height < c.top) || (aside < 0.8 && height < c.low))
            })
        });
        clear.count() as f64 / 20.0
    }

    /// How much of the way to the low sun is free of trees, 0 to 1.
    fn sun_shows(&self, p: DVec2, sun: DVec2) -> f64 {
        let eye = self.planet.height(self.spot(p), 0.0) + EYE;
        let rays = (-3..=3).flat_map(|turn| [0.10, 0.18, 0.26].map(|rise| (turn as f64 * 0.05, rise)));
        let clear = rays.filter(|(turn, rise)| {
            let ray = DVec2::from_angle(*turn).rotate(sun);
            !self.crowns.iter().any(|(at, c)| {
                let d = *at - p;
                let (along, aside) = (d.dot(ray), d.perp_dot(ray).abs());
                along > 1.0 && aside < c.radius * 0.75 && eye + along * rise < c.top
            })
        });
        clear.count() as f64 / 21.0
    }

    /// 1 with a trunk so close it fills the view, 0 with room to look.
    fn crowded(&self, p: DVec2) -> f64 {
        self.trees.iter().map(|(t, r)| smooth((6.5 - (t.distance(p) - r)) / 2.5)).fold(0.0, f64::max)
    }

    /// 1 with branches overhead, 0 in the open.
    fn under_leaves(&self, p: DVec2) -> f64 {
        let over = |(at, c): &(DVec2, Crown)| smooth((c.radius - at.distance(p)) / 3.0) * smooth((c.top - self.base - 15.0) / 10.0) * if c.solid { 0.0 } else { 1.0 };
        self.crowns.iter().map(over).fold(0.0, f64::max)
    }

    /// How well trunks close by stand either side of the summit, 0 to 1.
    fn framed(&self, p: DVec2) -> f64 {
        let (mut left, mut right) = (0.0f64, 0.0f64);
        for (tree, _) in &self.trees {
            let d = *tree - p;
            let (far, turn) = (d.length(), d.y.atan2(d.x));
            let good = smooth((far - 4.5) / 3.0) * smooth((32.0 - far) / 14.0) * smooth((0.9 - turn.abs()) / 0.2) * smooth((turn.abs() - 0.12) / 0.1);
            if turn < 0.0 {
                left = left.max(good);
            } else {
                right = right.max(good);
            }
        }
        left.min(right) + 0.2 * left.max(right)
    }

    /// How rough a straight walk between two places is: the worst rise in a step.
    fn worst_step(&self, from: DVec2, to: DVec2) -> f64 {
        let n = (from.distance(to) * 1.5).ceil() as usize + 1;
        let h: Vec<f64> =
            (0..=n).map(|i| self.planet.height(self.spot(from.lerp(to, i as f64 / n as f64)), 0.0)).collect();
        h.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max)
    }

    /// Best dry, walkable spot within reach of the landing.
    fn pick(&self, score: impl Fn(DVec2, &crate::planet::Surface) -> f64) -> DVec2 {
        let judge = |p: DVec2| {
            let s = self.planet.surface(self.spot(p), 0.0);
            let wet = if s.water > s.height { 50.0 } else { 0.0 };
            let climb = ((s.height - self.base).abs() / p.length() - 0.25).max(0.0) * 8.0;
            score(p, &s) - wet - climb
        };
        let spiral = |i: usize| DVec2::from_angle(i as f64 * 2.399_963);
        let best_of = |spots: &mut dyn Iterator<Item = DVec2>| {
            spots.map(|p| (judge(p), p)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1
        };
        // Look everywhere, then shuffle a few steps for the better view.
        let rough = best_of(&mut (0..300).map(|i| spiral(i) * (14.0 + 28.0 * i as f64 / 300.0)));
        best_of(&mut (0..100).map(|i| rough + spiral(i) * 0.4 * (i as f64).sqrt()))
    }

    fn sees_summit(&self, p: DVec2) -> bool {
        let dir = self.spot(p);
        let eye = dir * (PLANET_RADIUS + self.planet.height(dir, 0.0) + EYE);
        (1..24).all(|i| {
            let at = eye.lerp(self.summit, (i as f64 / 24.0).powi(2));
            at.length() > PLANET_RADIUS + self.planet.height(at.normalize(), 20.0) - 5.0
        })
    }

    /// Unit direction of a point given as metres onward and to the right.
    fn spot(&self, p: DVec2) -> DVec3 {
        let far = p.length();
        if far < 1e-9 {
            return self.landing;
        }
        walk_over(self.landing, (self.onward * p.x + self.right * p.y) / far, far)
    }

    fn along(&self, heading: DVec2, up: DVec3) -> DVec3 {
        tangent(self.onward * heading.x + self.right * heading.y, up)
    }

    /// Walk the whole flight once and note where hills would come too close,
    /// then spread each correction out so the camera never notices.
    fn plan_lift(&mut self) {
        const RATE: usize = 10;
        let n = DURATION as usize * RATE + 1;
        let need: Vec<f64> = (0..n)
            .map(|i| {
                let Some((dir, height)) = self.air(i as f64 / RATE as f64) else { return 0.0 };
                let over = height + self.base;
                let hill = self.planet.height(dir, height * 0.2).max(0.0);
                (hill + (height * 0.25).min(400.0) * smooth(height / 60.0 - 0.2) - over).max(0.0)
            })
            .collect();
        let reach = 2 * RATE;
        let window = |v: &[f64], i: usize| i.saturating_sub(reach)..(i + reach + 1).min(v.len());
        let wide: Vec<f64> = (0..n).map(|i| need[window(&need, i)].iter().copied().fold(0.0, f64::max)).collect();
        let mut soft = wide;
        for _ in 0..3 {
            soft = (0..n)
                .map(|i| {
                    let w = &soft[i.saturating_sub(RATE)..(i + RATE + 1).min(n)];
                    w.iter().sum::<f64>() / w.len() as f64
                })
                .collect();
        }
        self.lift = soft;
    }

    fn air(&self, time: f64) -> Option<(DVec3, f64)> {
        let keys: &[AirKey] = if time <= TOUCHDOWN {
            &DOWN
        } else if time >= LIFT_OFF {
            &UP
        } else {
            return None;
        };
        // Distances run on a scale that is even near zero and logarithmic far
        // away, so a kilometre and a thousand kilometres pass at the same pace.
        let far = |get: fn(&AirKey) -> f64| {
            curve(keys.iter().map(|k| (k.time, (get(k) / 6.0).asinh())), time).sinh() * 6.0
        };
        let mut p = dvec2(-far(|k| k.back), far(|k| k.side));
        if time <= TOUCHDOWN {
            p.x += curve(SWING.iter().map(|k| (k.0, k.1)), time);
            p.y += curve(SWING.iter().map(|k| (k.0, k.2)), time) * self.open;
        }
        Some((self.spot(p), far(|k| k.height)))
    }

    /// Eye position, walking direction and head roll.
    fn place(&self, time: f64) -> (DVec3, DVec3, f64) {
        if let Some((dir, height)) = self.air(time) {
            let i = time.clamp(0.0, DURATION) * 10.0;
            let (a, b) = (i as usize, (i as usize + 1).min(self.lift.len() - 1));
            let lift = self.lift.get(a).map_or(0.0, |v| v + (self.lift[b] - v) * i.fract());
            let floor = self.planet.height(dir, 0.0).max(0.0) + EYE;
            let r = PLANET_RADIUS + (self.base + height + lift).max(floor);
            // Still facing the way the last step went, until the view turns away.
            let heading = match self.legs.last() {
                Some(leg) if time >= LIFT_OFF => self.along(leg.heading(leg.length()), dir),
                _ => self.onward,
            };
            return (dir * r, heading, 0.0);
        }
        let i = self.legs.iter().rposition(|l| time >= l.start).unwrap_or(0);
        let leg = &self.legs[i];
        let (walked, speed) = leg.walked(time);
        let here = leg.at(walked);
        let mut heading = leg.heading(walked);
        // Turn on the spot between legs.
        if let Some(next) = self.legs.get(i + 1)
            && time > leg.end
        {
            let turn = heading.angle_to(next.heading(0.0));
            heading = DVec2::from_angle(turn * smooth((time - leg.end) / (next.start - leg.end))).rotate(heading);
        }
        let heading = self.along(heading, self.spot(here));

        let step = (leg.before + walked) / STRIDE;
        let w = smooth(speed / 1.4);
        // One full sway every two steps, two dips: no corners anywhere.
        let sway = (step * std::f64::consts::PI).sin() * w;
        let bob = -(step * std::f64::consts::TAU).cos() * 0.021 * w;
        let dir = self.spot(here);
        let mut eye = dir * (PLANET_RADIUS + leg.ground(walked) + EYE + bob + (time * 1.5).sin() * 0.004);
        eye += heading.cross(dir) * sway * 0.017;

        // Out of the cockpit at the start of the walk and back in at the end.
        let seat = self.landing * (PLANET_RADIUS + self.base + COCKPIT);
        (seat.lerp(eye, outside(time)), heading, sway * 0.004)
    }

    pub fn view(&self, time: f64) -> View {
        let time = time.clamp(0.0, DURATION);
        let (eye, heading, roll) = self.place(time);
        let up = eye.normalize();
        let i = LOOKS.partition_point(|k| k.time <= time).clamp(1, LOOKS.len() - 1);
        let (a, b) = (&LOOKS[i - 1], &LOOKS[i]);
        // Between a path and something else, follow only the leg the path is on.
        // A walker turning on the spot must not swing the view about.
        let steady = matches!((a.subject, b.subject), (Subject::Path, Subject::Path));
        let aim = |k: &LookKey| match k.subject {
            Subject::Ridge => (self.summit - eye).normalize(),
            Subject::Path if steady => heading,
            Subject::Path => {
                let leg = self.legs.iter().rfind(|l| k.time >= l.start).unwrap_or(&self.legs[0]);
                tangent(self.place(time.clamp(leg.start, leg.end)).1, up)
            }
            Subject::Sun => tangent(self.sun.at(time), up),
        };
        // Heads turn level: blend heading and height apart, the short way round.
        let (from, to) = (aim(a), aim(b));
        let t = smooth((time - a.time) / (b.time - a.time));
        let (ahead, then) = (tangent(from, up), tangent(to, up));
        let turn = ahead.cross(then).dot(up).atan2(ahead.dot(then));
        // A turn right round always goes past the open side.
        let turn = if turn * self.open > 2.3 { turn - std::f64::consts::TAU * self.open } else { turn };
        let height = from.dot(up).asin();
        let height = height + (to.dot(up).asin() - height) * t;
        let of = |get: fn(&LookKey) -> f64| curve(LOOKS.iter().map(|k| (k.time, get(k))), time);
        let fov = of(|k| k.fov);
        let edge = (fov * 0.5).tan();
        let yaw = (of(|k| k.across) * self.open * edge * ASPECT).atan();
        let ahead = DQuat::from_axis_angle(up, turn * t + yaw) * ahead;
        let pitch = (height - (of(|k| k.rise) * edge).atan()).clamp(-1.5, 1.4);
        let forward = ahead * pitch.cos() + up * pitch.sin();
        View {
            eye,
            rotation: View::look_at(DVec3::ZERO, forward, up) * DQuat::from_rotation_z(-roll),
            fov_y: fov as f32,
            sun_dir: self.sun.at(time).as_vec3(),
            time,
        }
    }

    /// The parked lander, or None while the camera flies in it.
    pub fn lander(&self, time: f64) -> Option<(DVec3, DQuat)> {
        let parked = (TOUCHDOWN..LIFT_OFF).contains(&time);
        parked.then(|| self.lander)
    }

    pub fn summit(&self) -> DVec3 {
        self.summit
    }

    /// True while the camera is on foot rather than in the lander.
    pub fn on_foot(time: f64) -> bool {
        (STEP_OUT + 2.2..167.2).contains(&time)
    }

    /// The named stretch a moment belongs to.
    pub fn chapter(time: f64) -> &'static str {
        let nearest = (0..SHOTS.len()).min_by(|a, b| {
            (SHOT_TIMES[*a] - time).abs().total_cmp(&(SHOT_TIMES[*b] - time).abs())
        });
        SHOTS[nearest.unwrap()]
    }

    /// Metres from an eye to the bark of the nearest tree near the landing.
    pub fn nearest_trunk(&self, eye: DVec3) -> Option<f64> {
        let d = eye - self.landing * eye.length();
        let p = dvec2(d.dot(self.onward), d.dot(self.right));
        self.trees.iter().map(|(t, r)| t.distance(p) - r).min_by(f64::total_cmp)
    }

    /// Height above the ground straight below.
    pub fn clearance(&self, eye: DVec3) -> f64 {
        eye.length() - PLANET_RADIUS - self.planet.height(eye.normalize(), 0.0)
    }

    /// Distance over the ground to the landing.
    pub fn distance(&self, eye: DVec3) -> f64 {
        arc(eye.normalize(), self.landing)
    }
}

/// 0 in the lander, 1 out of it.
fn outside(time: f64) -> f64 {
    smooth((time - STEP_OUT) / 2.2) * (1.0 - smooth((time - 167.2) / 2.2))
}

/// The sun as seen from the site, moving as fast as Earth's.
pub struct Sun(DVec3);

impl Sun {
    pub fn new(planet: &Planet) -> Self {
        let site = planet.site();
        let onward = tangent(site.landmark, site.landing);
        let right = onward.cross(site.landing);
        // Low and warm, just behind the right shoulder of someone facing the
        // landmark. It rakes across the ribs of the wall and throws long shadows.
        Self((site.landing * 0.26 + right * 0.955 - onward * 0.13).normalize())
    }

    /// Everything to fly to, with the moon's landing picked for the light at a visit.
    pub fn bodies(planet: std::sync::Arc<Planet>) -> crate::body::Bodies {
        let sun = Self::new(&planet).at(VISIT);
        crate::body::Bodies::new(planet, sun)
    }

    /// Only the burning world, which is quick to make.
    pub fn ember(planet: &Planet) -> crate::ember::EmberGround {
        crate::ember::EmberGround::new(planet, Self::new(planet).at(VISIT))
    }

    /// Direction to the sun, `seconds` into the trip.
    pub fn at(&self, seconds: f64) -> DVec3 {
        DQuat::from_rotation_y(-seconds * std::f64::consts::TAU / 86_400.0) * self.0
    }
}

pub fn shot_time(name: &str) -> Option<f64> {
    SHOTS.iter().position(|s| *s == name).map(|i| SHOT_TIMES[i])
}

/// One named camera position.
pub fn shot(planet: &Planet, name: &str) -> Option<View> {
    Some(Trip::new(planet).view(shot_time(name)?))
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A smooth curve through keys that never overshoots them. It rests at both
/// ends and wherever the keys turn round.
fn curve(keys: impl Iterator<Item = (f64, f64)>, time: f64) -> f64 {
    let k: Vec<(f64, f64)> = keys.collect();
    let i = k.partition_point(|p| p.0 <= time).clamp(1, k.len() - 1);
    let slope = |i: usize| (k[i + 1].1 - k[i].1) / (k[i + 1].0 - k[i].0);
    let tangent = |i: usize| {
        if i == 0 || i == k.len() - 1 {
            return 0.0;
        }
        let (a, b) = (slope(i - 1), slope(i));
        if a * b <= 0.0 {
            return 0.0;
        }
        let (ha, hb) = (k[i].0 - k[i - 1].0, k[i + 1].0 - k[i].0);
        let (wa, wb) = (2.0 * hb + ha, hb + 2.0 * ha);
        (wa + wb) / (wa / a + wb / b)
    };
    let ((t0, v0), (t1, v1)) = (k[i - 1], k[i]);
    let h = t1 - t0;
    let t = ((time - t0) / h).clamp(0.0, 1.0);
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * v0
        + (t3 - 2.0 * t2 + t) * h * tangent(i - 1)
        + (3.0 * t2 - 2.0 * t3) * v1
        + (t3 - t2) * h * tangent(i)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The forest as it really grows, so no test misses what it does to the route.
    pub(crate) fn test_forest() -> &'static Placement {
        static FOREST: std::sync::LazyLock<Placement> = std::sync::LazyLock::new(|| {
            Placement::new(test_planet(), crate::forest::plants(&crate::flora::Flora::build(1)))
        });
        &FOREST
    }
    use crate::flight::test_planet;

    /// The camera must move like something with weight, stay above ground and
    /// keep the ridge on screen all the way down.
    #[test]
    fn camera_is_steady() {
        let planet = test_planet();
        let trip = Trip::through(planet, test_forest());
        println!("open side {}", trip.open);
        println!("{:?}", trip.legs.iter().map(|l| (l.from, l.to)).collect::<Vec<_>>());
        const DT: f64 = 1.0 / 60.0;
        let mut worst = (0.0, 0.0);
        let mut last: Option<(View, DVec3, DVec3)> = None;
        for i in 0..(DURATION / DT) as usize {
            let time = i as f64 * DT;
            let v = trip.view(time);
            let up = v.eye.normalize();
            let ground = planet.height(up, 0.0);
            let clear = v.eye.length() - PLANET_RADIUS - ground;
            assert!(clear > 1.1, "{clear} m above ground at {time}");
            if Trip::on_foot(time) {
                assert!(clear < 2.4, "eye {clear} m up at {time}");
            }
            if time < TOUCHDOWN {
                let off = v.forward().dot((trip.summit() - v.eye).normalize()).acos();
                assert!(off < 0.65, "ridge {off} rad off centre at {time}");
            }
            if let Some((old, step, turn)) = last {
                let new_step = v.eye - old.eye;
                let new_turn = v.forward() - old.forward();
                // Change of speed as a share of height, and change of turn rate.
                let jerk = (new_step - step).length() / DT / (clear + 2.0);
                let spin = (new_turn - turn).length() / DT;
                if i > 2 {
                    assert!(jerk < 0.12, "speed jumps by {jerk} at {time}");
                    assert!(spin < 0.05, "view kicks by {spin} at {time}");
                }
                if spin > worst.1 {
                    worst = (time, spin);
                }
                last = Some((v, new_step, new_turn));
            } else {
                last = Some((v, DVec3::ZERO, DVec3::ZERO));
            }
        }
        println!("sharpest view change {:.4} rad/s at {:.1} s", worst.1, worst.0);
    }

    /// From the descent to touchdown the ridge stays in sight past the forest as it really grows.
    #[test]
    fn trees_never_hide_the_ridge_on_the_way_in() {
        let trip = Trip::through(test_planet(), test_forest());
        let (mut least, mut near) = (1.0f64, f64::MAX);
        for i in 0..=200 {
            let time = 80.0 + i as f64 * 0.1;
            let (eye, _, _) = trip.place(time);
            let level = eye - trip.landing * eye.dot(trip.landing);
            let p = dvec2(level.dot(trip.onward), level.dot(trip.right));
            let height = eye.length() - PLANET_RADIUS;
            least = least.min(trip.summit_shows_from(p, height));
            for (at, c) in trip.crowns.iter().filter(|(_, c)| !c.solid) {
                let over = (height - c.top).max(c.low - height).max(0.0);
                near = near.min((at.distance(p) - c.radius).max(0.0).hypot(over));
            }
        }
        println!("ridge shows at least {least:.2}, nearest leaves {near:.1} m");
        assert!(least > 0.75, "trees hide the ridge: {least}");
        assert!(near > 3.0, "leaves {near} m from the eye");
    }

    /// The walk through the forest as it really grows keeps clear of every trunk.
    /// Logs, boulders and roots chosen for the river bank can't be walked through.
    #[test]
    fn driftwood_is_solid() {
        use crate::flight::{Player, World, test_bodies};
        use crate::input::Controls;
        let planet = test_planet();
        let landing = surface_point(planet, planet.site().landing);
        let trunks = test_forest().trunks_near(planet, landing, 45.0);
        let low: Vec<_> = trunks.iter().filter(|t| t.height < 4.0).collect();
        assert!(low.len() > 20, "only {} low pieces by the landing", low.len());
        let world = World { trunks: &trunks, ..World::of(test_bodies()) };
        for t in low {
            let start = (landing + (t.base - landing) * (1.0 - 4.0 / t.base.distance(landing))).normalize();
            let mut p = Player::on_foot(planet, start, tangent(t.base.normalize(), start));
            for _ in 0..90 {
                p.step(&world, &Controls { travel: dvec2(0.0, 1.0), ..Default::default() }, 1.0 / 30.0);
            }
            let (up, away) = (t.base.normalize(), p.eye().position - t.base);
            assert!((away - up * away.dot(up)).length() > t.radius as f64, "stood inside a log or stone");
        }
    }

    #[test]
    fn the_walk_goes_round_trees() {
        let planet = test_planet();
        let trip = Trip::through(planet, test_forest());
        println!("{} trees, walk {:?}", trip.trees.len(), trip.legs.iter().map(|l| (l.from, l.to)).collect::<Vec<_>>());
        let shows = |i: usize| trip.summit_shows(trip.legs[i].to);
        println!("summit shows {:.2} from under the canopy, {:.2} on the walk, {:.2} from the landing", shows(0), shows(1), trip.summit_shows(DVec2::ZERO));
        println!("leaves {:.2}, frame {:.2}", trip.under_leaves(trip.legs[0].to), trip.framed(trip.legs[0].to));
        let sun = trip.sun.at(140.0);
        let sun = dvec2(sun.dot(trip.onward), sun.dot(trip.right)).normalize();
        println!("sun shows {:.2} from the bank", trip.sun_shows(trip.legs[1].to, sun));
        assert!(shows(0) > 0.5, "trees hide the summit from the canopy shot");
        assert!(trip.trees.len() > 5, "found {} trees round the landing", trip.trees.len());
        for i in 0..600 {
            let time = STEP_OUT + 2.3 + i as f64 * 0.09;
            let gap = trip.nearest_trunk(trip.view(time).eye).unwrap();
            assert!(gap > 1.2, "{gap:.2} m from a trunk at {time:.1} s");
        }
    }
}
