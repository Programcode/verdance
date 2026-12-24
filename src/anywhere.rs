//! Twelve spots spread over the whole planet, none of them near a place that was made for landing: what someone finds who
//! comes down just anywhere. Each from 120 km, from 2 km and from the ground at eye height. The same spots every time.

use std::sync::Arc;

use glam::{DQuat, DVec3};

use crate::flight::{arc, tangent, walk_over};
use crate::planet::{PLANET_RADIUS, Planet, east_north_up};
use crate::trip::{Script, Sun};
use crate::view::View;

const SPOTS: usize = 12;
/// Seconds each view lasts, long enough to time it.
const STAY: f64 = 60.0;

#[rustfmt::skip]
pub const SHOTS: [&str; 3 * SPOTS] = [
    "spot-1-orbit", "spot-1-air", "spot-1-ground", "spot-2-orbit", "spot-2-air", "spot-2-ground",
    "spot-3-orbit", "spot-3-air", "spot-3-ground", "spot-4-orbit", "spot-4-air", "spot-4-ground",
    "spot-5-orbit", "spot-5-air", "spot-5-ground", "spot-6-orbit", "spot-6-air", "spot-6-ground",
    "spot-7-orbit", "spot-7-air", "spot-7-ground", "spot-8-orbit", "spot-8-air", "spot-8-ground",
    "spot-9-orbit", "spot-9-air", "spot-9-ground", "spot-10-orbit", "spot-10-air", "spot-10-ground",
    "spot-11-orbit", "spot-11-air", "spot-11-ground", "spot-12-orbit", "spot-12-air", "spot-12-ground",
];

/// Evenly over the sphere, turned by a fixed amount, then the first dry land near each point.
fn spots(planet: &Planet) -> Vec<DVec3> {
    let site = planet.site();
    let known = [site.landmark, planet.range(), planet.meadow(), planet.beach().0, crate::storm::middle()];
    let turn = DQuat::from_euler(glam::EulerRot::XYZ, 1.234, 0.567, 2.345);
    let point = |i: usize| {
        let y = 1.0 - (2.0 * i as f64 + 1.0) / 40.0;
        let (s, c) = (i as f64 * 2.399_963).sin_cos();
        turn * DVec3::new((1.0 - y * y).sqrt() * c, y, (1.0 - y * y).sqrt() * s)
    };
    let all: Vec<DVec3> = (0..40)
        .map(point)
        .filter(|d| planet.height(*d, 1_000.0) > 15.0 && known.iter().all(|k| arc(*d, *k) > 700_000.0))
        .map(|d| landing(planet, d))
        .collect();
    (0..SPOTS).map(|i| all[i * all.len() / SPOTS]).collect()
}

/// The flattest dry ground within 2 km, as the lander picks it.
fn landing(planet: &Planet, goal: DVec3) -> DVec3 {
    let (east, north, _) = east_north_up(goal);
    let score = |d: DVec3, far: f64| {
        let s = planet.surface(d, 0.0);
        let h = |v: DVec3| planet.height(walk_over(d, v, 6.0), 0.0);
        let slope = f64::hypot(h(east) - h(-east), h(north) - h(-north)) / 12.0;
        60.0 * (1.0 - 1.0 / (1.0 + slope * slope).sqrt()) + s.forest as f64 + far / 3_000.0 + if s.water > s.height - 0.5 { 1e3 } else { 0.0 }
    };
    let tries = (0..240).map(|i| (12.0 * i as f64, i as f64 * 2.399_963)).map(|(far, a)| (walk_over(goal, east * a.cos() + north * a.sin(), far), far));
    tries.map(|(d, far)| (score(d, far), d)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1
}

pub struct Anywhere {
    planet: Arc<Planet>,
    /// Eye, the point it looks at and the way to the sun, in the order of `SHOTS`.
    views: Vec<(DVec3, DVec3, DVec3)>,
}

impl Anywhere {
    pub fn new(planet: Arc<Planet>) -> Self {
        let clock = Sun::new(&planet);
        let mut views = Vec::new();
        for (i, spot) in spots(&planet).into_iter().enumerate() {
            // The hour of the day when the sun is closest to 30 degrees up.
            let up = |s: &DVec3| (s.dot(spot).asin() - 0.52).abs();
            let sun = (0..96).map(|k| clock.at(k as f64 * 900.0)).min_by(|a, b| up(a).total_cmp(&up(b))).unwrap();
            // Towards the highest ground in sight that the sun is not behind.
            let here = planet.height(spot, 0.0);
            let rise = |way: DVec3| (2..60).map(|k| k as f64 * 200.0).map(|r| (planet.height(walk_over(spot, way, r), 100.0) - here) / r).fold(0.0, f64::max);
            let ways = (0..24).map(|k| DQuat::from_axis_angle(spot, k as f64 * std::f64::consts::TAU / 24.0) * tangent(DVec3::Y, spot));
            let ahead = ways.map(|w| (rise(w) - 0.10 * w.dot(tangent(sun, spot)), w)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
            let point = |metres: f64, high: f64| walk_over(spot, ahead, metres) * (PLANET_RADIUS + here + high);
            views.push((point(-90_000.0, 120_000.0), point(0.0, 0.0), sun));
            views.push((point(-5_500.0, 2_000.0), point(1_500.0, 0.0), sun));
            views.push((point(0.0, 1.7), point(300.0, 14.0), sun));
            // How much the land rises and falls around here.
            let range = |reach: f64| {
                let (east, north, _) = east_north_up(spot);
                let all = (0..200).map(|k| (reach * (k as f64 / 200.0).sqrt(), k as f64 * 2.399_963)).map(|(r, a)| planet.height(walk_over(spot, east * a.cos() + north * a.sin(), r), 30.0));
                let (low, high) = all.fold((f64::MAX, f64::MIN), |(a, b), h| (a.min(h), b.max(h)));
                high - low
            };
            let s = planet.surface(spot, 0.0);
            eprintln!(
                "spot {}: latitude {:.0}, {:.0} km from the horn, {here:.0} m up, relief {:.0} m in 1 km, {:.0} in 5, {:.0} in 20, forest {:.2}, damp {:.2}, dry {:.2}, sun {:.0} degrees up",
                i + 1, spot.y.asin().to_degrees(), arc(spot, planet.site().landmark) / 1000.0, range(1_000.0), range(5_000.0), range(20_000.0), s.forest, s.moisture, s.dry, sun.dot(spot).asin().to_degrees()
            );
        }
        Self { planet, views }
    }
}

impl Script for Anywhere {
    fn duration(&self) -> f64 {
        SHOTS.len() as f64 * STAY
    }
    fn shot_time(&self, name: &str) -> Option<f64> {
        SHOTS.iter().position(|s| *s == name).map(|i| i as f64 * STAY)
    }
    fn view(&self, time: f64) -> View {
        let (eye, target, sun) = self.views[((time / STAY) as usize).min(self.views.len() - 1)];
        View { eye, rotation: View::look_at(eye, target, eye.normalize()), fov_y: 0.95, sun_dir: sun.as_vec3(), time: 105.0 }
    }
    fn lander(&self, _: f64) -> Option<(DVec3, DQuat)> {
        None
    }
    fn chapter(&self, time: f64) -> &'static str {
        SHOTS[((time / STAY) as usize).min(SHOTS.len() - 1)]
    }
    fn clearance(&self, eye: DVec3) -> f64 {
        eye.length() - PLANET_RADIUS - self.ground(eye).2
    }
    fn ground(&self, eye: DVec3) -> (usize, DVec3, f64) {
        let dir = eye.normalize();
        (0, dir, self.planet.height(dir, 0.0))
    }
    fn distance(&self, _: DVec3) -> f64 {
        0.0
    }
    fn on_foot(&self, time: f64) -> bool {
        (time / STAY) as usize % 3 == 2
    }
}
