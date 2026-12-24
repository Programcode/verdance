//! Still views of the snowy range and of the beach on the horn's coast: the second and third places to land.

use std::sync::Arc;

use glam::{DQuat, DVec3};

use crate::flight::{tangent, walk_over};
use crate::planet::{PLANET_RADIUS, Planet};
use crate::trip::{Script, Sun};
use crate::view::View;

pub const SHOTS: [&str; 10] =
    ["range-far", "range-falling", "range-near", "range-landed", "range-lake", "coast-far", "coast-falling", "coast-air", "coast-landed", "coast-surf"];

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
        // By the lake, a little nearer to the water than where the lander sets down.
        let (landing, wall) = planet.haven();
        let ahead = tangent(wall, landing);
        eyes.push((above(walk_over(landing, ahead, 12.0), 1.7), walk_over(landing, ahead, 900.0) * (PLANET_RADIUS + planet.height(landing, 0.0) + 130.0)));
        // Out over the sea and down to the beach, then to the edge of the water.
        let (beach, stack) = planet.beach();
        let (out, side) = (tangent(stack, beach), tangent(stack, beach).cross(beach));
        let off = |ahead: f64, aside: f64| (beach + (out * ahead + side * aside) / PLANET_RADIUS).normalize();
        eyes.extend([
            (off(150_000.0, 60_000.0) * (PLANET_RADIUS + 190_000.0), above(beach, 0.0)),
            (off(17_000.0, -9_000.0) * (PLANET_RADIUS + 26_000.0), above(off(2_500.0, 1_500.0), 0.0)),
            (off(-260.0, 420.0) * (PLANET_RADIUS + 190.0), above(off(700.0, -120.0), 0.0)),
            (above(beach, 1.7), above(off(900.0, 260.0), 40.0)),
            (above(off(20.0, 0.0), 1.7), above(off(150.0, 260.0), -4.0)),
        ]);
        let sun = Sun::new(&planet).at(WHEN);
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
        matches!(time as usize, 3 | 4 | 8 | 9)
    }
}
