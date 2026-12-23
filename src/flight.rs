//! Moving through the world. Rough stand-in: a free camera whose speed follows altitude.

use glam::{DQuat, DVec3};

use crate::planet::{PLANET_RADIUS, Planet};
use crate::trip;
use crate::view::View;

/// What the player is asking for, each axis -1..1.
#[derive(Clone, Copy, Default, Debug)]
pub struct Controls {
    pub forward: f64,
    pub right: f64,
    pub up: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
}

pub struct Flight {
    pub view: View,
}

impl Flight {
    pub fn new(planet: &Planet) -> Self {
        Self { view: trip::shot(planet, "orbit").unwrap() }
    }

    pub fn update(&mut self, planet: &Planet, controls: &Controls, dt: f64) {
        let v = &mut self.view;
        let ground = PLANET_RADIUS + planet.height(v.eye.normalize(), 0.0).max(0.0);
        let speed = ((v.eye.length() - ground) * 0.6).max(4.0);
        let turn = DQuat::from_rotation_y(-controls.yaw * dt)
            * DQuat::from_rotation_x(controls.pitch * dt)
            * DQuat::from_rotation_z(-controls.roll * dt);
        v.rotation = (v.rotation * turn).normalize();
        v.eye += v.rotation * DVec3::new(controls.right, controls.up, -controls.forward) * speed * dt;
        let dir = v.eye.normalize();
        let floor = PLANET_RADIUS + planet.height(dir, 0.0).max(0.0) + 1.7;
        if v.eye.length() < floor {
            v.eye = dir * floor;
        }
        v.time += dt;
    }
}
