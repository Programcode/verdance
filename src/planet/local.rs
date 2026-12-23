//! A flat map around the landmark: metres east and north on the plane touching the planet there.

use super::{PLANET_RADIUS as R, east_north_up};
use glam::DVec3;

const LATITUDE: f64 = 11.0;
const LONGITUDE: f64 = 24.0;

#[derive(Clone, Copy)]
pub struct Local {
    pub east: DVec3,
    pub north: DVec3,
    pub up: DVec3,
}

impl Local {
    pub fn new() -> Self {
        let (lat, lon) = (LATITUDE.to_radians(), LONGITUDE.to_radians());
        let up = DVec3::new(lat.cos() * lon.cos(), lat.sin(), -lat.cos() * lon.sin());
        let (east, north, up) = east_north_up(up);
        Self { east, north, up }
    }

    /// Only meaningful on the near side of the planet, see `faces`.
    #[inline]
    pub fn to_local(&self, dir: DVec3) -> (f64, f64) {
        let k = R / dir.dot(self.up);
        (dir.dot(self.east) * k, dir.dot(self.north) * k)
    }

    #[inline]
    pub fn faces(&self, dir: DVec3) -> bool {
        dir.dot(self.up) > 0.8
    }

    pub fn to_dir(&self, x: f64, y: f64) -> DVec3 {
        (self.up * R + self.east * x + self.north * y).normalize()
    }
}
