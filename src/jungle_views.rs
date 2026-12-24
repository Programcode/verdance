//! Still views from inside the jungle, where nobody but a wanderer goes: a dim hall under giants, a gap where one
//! fell with the horn behind it, the thickest growth on the walks around the landing, and the shore where the bowbacks
//! drink, before they come and with them.

use std::sync::{Arc, Mutex};

use glam::{DQuat, DVec3};

use crate::bowback::Bowbacks;
use crate::flight::{tangent, walk_over};
use crate::forest::Placement;
use crate::forest::place::Kin;
use crate::gpu::Gpu;
use crate::planet::{PLANET_RADIUS, Planet};
use crate::renderer::Renderer;
use crate::trip::{Script, Sun};
use crate::view::View;

pub const SHOTS: [&str; 5] = ["jungle-hall", "jungle-gap", "jungle-thick", "jungle-shore", "jungle-animal"];

/// Seconds on the trip's clock at which all of them are taken.
const WHEN: f64 = 105.0;

pub struct JungleViews {
    planet: Arc<Planet>,
    sun: DVec3,
    /// Eye and which way it looks.
    eyes: [(DVec3, DVec3); 5],
    bowbacks: Mutex<Bowbacks>,
}

impl JungleViews {
    pub fn new(planet: Arc<Planet>, placement: &Arc<Placement>) -> Self {
        let site = planet.site();
        let landing = site.landing;
        let towards = |degrees: f64| DQuat::from_axis_angle(landing, -f64::to_radians(degrees)) * tangent(site.landmark, landing);
        let stand = |dir: DVec3, look: DVec3, up: f64| {
            let s = planet.surface(dir, 0.0);
            (dir * (PLANET_RADIUS + s.height + 1.7), (look + dir * up).normalize())
        };
        let out = |metres: f64| {
            let there = walk_over(landing, towards(135.0), metres);
            stand(there, tangent(towards(135.0), there), 0.07)
        };
        let rooms = placement.rooms_about(walk_over(landing, towards(200.0), 350.0), 250.0);
        let gap = rooms.iter().filter(|r| r.kin == Kin::Gap).nth(1).expect("the forest behind the landing has gaps");
        let sight = gap.sight.as_dvec3();
        let mut bowbacks = Bowbacks::new(planet.clone(), placement.clone());
        let (animal, water) = bowbacks.visit(landing).expect("a pair lives by the landing");
        let animal = animal.normalize();
        // Behind it and to one side, so that it stands against the water.
        let near = walk_over(animal, tangent(-water + 0.8 * water.cross(animal), animal), 15.0);
        let shore = stand(near, tangent(animal, near), 0.06);
        let eyes = [out(100.0), stand(walk_over(gap.mid, sight, -16.0), sight, 0.12), out(500.0), shore, shore];
        let sun = Sun::new(&planet).at(WHEN);
        Self { planet, sun, eyes, bowbacks: Mutex::new(bowbacks) }
    }
}

/// One second for each view, in the order of `SHOTS`.
impl Script for JungleViews {
    fn duration(&self) -> f64 {
        SHOTS.len() as f64
    }
    fn shot_time(&self, name: &str) -> Option<f64> {
        SHOTS.iter().position(|s| *s == name).map(|i| i as f64)
    }
    fn view(&self, time: f64) -> View {
        let (eye, look) = self.eyes[(time as usize).min(SHOTS.len() - 1)];
        View { eye, rotation: View::look_at(eye, eye + look * 100.0, eye.normalize()), fov_y: 0.95, sun_dir: self.sun.as_vec3(), time: WHEN }
    }
    fn lander(&self, _: f64) -> Option<(DVec3, DQuat)> {
        None
    }
    fn live(&self, gpu: &Gpu, renderer: &mut Renderer, time: f64, dt: f64) {
        let shot = time as usize;
        if SHOTS.get(shot) != Some(&"jungle-animal") {
            renderer.props.list.clear();
            return;
        }
        let eye = self.eyes[shot].0;
        let landing = self.planet.site().landing * PLANET_RADIUS;
        let mut bowbacks = self.bowbacks.lock().unwrap();
        let mut pass = |dt| {
            bowbacks.live(gpu, &mut renderer.props, &renderer.forest, eye, landing, false, dt);
            !renderer.props.list.is_empty()
        };
        if !pass(dt) {
            // The first time its skin still has to grow, and it takes a few seconds to look up.
            while !pass(0.0) {
                std::thread::yield_now();
            }
            for _ in 0..50 {
                pass(0.1);
            }
        }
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
        eye.angle_between(self.planet.site().landing) * PLANET_RADIUS
    }
    fn on_foot(&self, _: f64) -> bool {
        true
    }
}
