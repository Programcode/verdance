//! The shape of the moon.

use glam::DVec3;

use crate::body::Ground;
use crate::moon::Moon;
use crate::planet::Surface;

pub struct MoonGround {
    moon: Moon,
}

impl MoonGround {
    pub fn new(moon: Moon) -> Self {
        Self { moon }
    }
}

impl Ground for MoonGround {
    fn center(&self) -> DVec3 {
        self.moon.center
    }
    fn radius(&self) -> f64 {
        self.moon.radius
    }
    fn height(&self, _dir: DVec3, _min_wavelength: f64) -> f64 {
        0.0
    }
    /// The same fields as on the planet carry moon materials: `rock` bare rock, `snow` bright young dust thrown out by
    /// craters, `sand` dark old lava, `forest` rust. What is left is grey highland dust. Never wet.
    fn surface(&self, dir: DVec3, min_wavelength: f64) -> Surface {
        Surface { height: self.height(dir, min_wavelength), water: f64::MIN, bank: f32::MAX, river: f64::MIN, ..Surface::default() }
    }
    fn has_air(&self) -> bool {
        false
    }
    fn landing(&self) -> DVec3 {
        // Facing the planet, until the ground has a rim to land on.
        -self.moon.center.normalize()
    }
}
