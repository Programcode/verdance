//! Still views of the snowy range: a second place to land, for anyone who does not go to the horn.

use std::sync::Arc;

use glam::{DQuat, DVec3};

use crate::flight::{tangent, walk_over};
use crate::planet::{PLANET_RADIUS, Planet};
use crate::trip::{Script, Sun};
use crate::view::View;

pub const SHOTS: [&str; 5] = ["range-far", "range-falling", "range-near", "range-landed", "range-lake"];

/// Seconds on the trip's clock at which all of them are taken.
const WHEN: f64 = 105.0;

pub struct RangeViews {
    planet: Arc<Planet>,
    pass: DVec3,
    sun: DVec3,
    /// Eye and the point it looks at.
    eyes: Vec<(DVec3, DVec3)>,
}

impl RangeViews {
    pub fn new(planet: Arc<Planet>) -> Self {
        let (pass, look) = planet.pass();
        let right = look.cross(pass);
        let above = |dir: DVec3, metres: f64| {
            let s = planet.surface(dir, 0.0);
            dir * (PLANET_RADIUS + s.height.max(s.water) + metres)
        };
        let at = |ahead: f64, aside: f64| (pass + (look * ahead + right * aside) / PLANET_RADIUS).normalize();
        let high = |ahead: f64, aside: f64, metres: f64| at(ahead, aside) * (PLANET_RADIUS + metres);
        // Where the saddle begins to fall away.
        let brink = (0..60).map(|k| at(k as f64 * 5.0, 0.0)).find(|d| planet.height(*d, 8.0) < planet.height(pass, 8.0) - 2.5).unwrap_or(pass);
        // Coming from the horn's side.
        let from_home = tangent(planet.site().valley, pass) * 0.86 + tangent(planet.site().valley, pass).cross(pass) * 0.5;
        let back = |metres: f64, up: f64| walk_over(pass, from_home.normalize(), metres) * (PLANET_RADIUS + up);
        let mut eyes = vec![
            (back(95_000.0, 100_000.0), above(pass, 0.0)),
            (back(34_000.0, 30_000.0), above(pass, 0.0)),
            (high(-4_200.0, 1_500.0, planet.height(pass, 0.0) + 2_300.0), high(1_500.0, 0.0, planet.height(pass, 0.0) - 200.0)),
            (above(brink, 1.7), high(6_000.0, 0.0, planet.height(pass, 0.0) - 550.0)),
        ];
        // The highest lake that lies in the sun, across the water towards the higher side.
        let sun = Sun::new(&planet).at(WHEN);
        let level = |d: DVec3| planet.surface(d, 0.0).water;
        let lit = |d: &DVec3| {
            let from = *d * (PLANET_RADIUS + level(*d) + 2.0);
            (1..150).all(|k| {
                let p = from + sun * (k as f64 * 100.0);
                p.length() - PLANET_RADIUS > planet.height(p.normalize(), 100.0)
            })
        };
        let lake = planet.lakes().into_iter().filter(lit).max_by(|a, b| level(*a).total_cmp(&level(*b))).unwrap_or(pass);
        let ways = (0..24).map(|k| DQuat::from_axis_angle(lake, k as f64 * std::f64::consts::TAU / 24.0) * tangent(pass, lake));
        let way = ways.max_by(|a, b| planet.height(walk_over(lake, *a, 1_200.0), 30.0).total_cmp(&planet.height(walk_over(lake, *b, 1_200.0), 30.0))).unwrap();
        let shore = (0..300).map(|k| walk_over(lake, -way, k as f64 * 3.0)).find(|d| {
            let s = planet.surface(*d, 0.0);
            s.height > s.water + 0.3
        });
        eyes.push((above(shore.unwrap_or(lake), 1.7), walk_over(lake, way, 900.0) * (PLANET_RADIUS + level(lake) + 130.0)));
        Self { planet, pass, sun, eyes }
    }
}

/// One second for each view, in the order of `SHOTS`.
impl Script for RangeViews {
    fn duration(&self) -> f64 {
        SHOTS.len() as f64
    }
    fn shot_time(&self, name: &str) -> Option<f64> {
        SHOTS.iter().position(|s| *s == name).map(|i| i as f64)
    }
    fn view(&self, time: f64) -> View {
        let (eye, target) = self.eyes[(time as usize).min(self.eyes.len() - 1)];
        View { eye, rotation: View::look_at(eye, target, eye.normalize()), fov_y: 0.95, sun_dir: self.sun.as_vec3(), time: WHEN }
    }
    fn lander(&self, _: f64) -> Option<(DVec3, DQuat)> {
        None
    }
    fn chapter(&self, time: f64) -> &'static str {
        SHOTS[(time as usize).min(SHOTS.len() - 1)]
    }
    fn clearance(&self, eye: DVec3) -> f64 {
        eye.length() - PLANET_RADIUS - self.ground(eye).2
    }
    fn ground(&self, eye: DVec3) -> (usize, DVec3, f64) {
        let dir = eye.normalize();
        (0, dir, self.planet.height(dir, 0.0))
    }
    fn distance(&self, eye: DVec3) -> f64 {
        eye.angle_between(self.pass) * PLANET_RADIUS
    }
    fn on_foot(&self, time: f64) -> bool {
        time >= 3.0
    }
}
