//! The planet's moon: a real body at a fixed place in planet space.
//!
//! It circles once a day, as a moon this far out does, so it never leaves the
//! valley's sky. The sun moving round gives it its phases.

use glam::{DVec3, Vec3};

use crate::planet::{PLANET_RADIUS, Planet};

/// One turn per day happens at this distance from the planet's centre.
const DISTANCE: f64 = 42_164_000.0;
/// Five degrees across from the ground.
const RADIUS: f64 = 1_737_000.0;
/// Where it stands seen from the landing spot, degrees above and right of the summit.
const ABOVE: f64 = -8.5;
const ASIDE: f64 = -15.0;

#[derive(Clone, Copy, Debug)]
pub struct Moon {
    /// Planet space, metres.
    pub center: DVec3,
    pub radius: f64,
}

impl Moon {
    pub fn new(planet: &Planet) -> Self {
        let site = planet.site();
        let up = site.landing;
        let eye = up * (PLANET_RADIUS + planet.height(up, 0.0).max(0.0) + 2.0);
        let summit = site.landmark * (PLANET_RADIUS + planet.height(site.landmark, 0.0));
        let height = (summit - eye).normalize().dot(up).asin() + ABOVE.to_radians();
        let onward = site.landmark.reject_from(up).normalize();
        let right = onward.cross(up);
        let (rise, flat) = height.sin_cos();
        let (side, ahead) = ASIDE.to_radians().sin_cos();
        let toward = up * rise + (onward * ahead + right * side) * flat;
        // Follow that line of sight out to the moon's orbit.
        let b = eye.dot(toward);
        let reach = -b + (b * b + DISTANCE * DISTANCE - eye.length_squared()).sqrt();
        Self { center: eye + toward * reach, radius: RADIUS }
    }

    /// As `Frame::moon`: centre relative to the eye, and radius.
    pub fn uniform(&self, eye: DVec3) -> [f32; 4] {
        let c: Vec3 = (self.center - eye).as_vec3();
        [c.x, c.y, c.z, self.radius as f32]
    }
}
