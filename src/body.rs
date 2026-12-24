//! The bodies you can fly to: the planet, its moon, a small burning world further out, and the ship.
//!
//! Positions are planet space in metres, with the planet's centre at the origin. Anything that asks how high it is or which
//! way is up asks the nearest body.

use std::sync::Arc;

use glam::DVec3;

use crate::ember::EmberGround;
use crate::moon::Moon;
use crate::moon_ground::MoonGround;
use crate::planet::{PLANET_RADIUS, Planet, Surface};
use crate::ship::Berth;
use crate::ship::hull::Hull;
use crate::ship::voyage::Course;

/// Solid ground around a centre. Directions are unit vectors from that centre, along the axes of planet space.
pub trait Ground: Send + Sync {
    fn center(&self) -> DVec3;
    /// Distance from the centre to height 0.
    fn radius(&self) -> f64;
    /// Metres above `radius`. Detail narrower than `min_wavelength` metres is left out, 0 keeps everything.
    fn height(&self, dir: DVec3, min_wavelength: f64) -> f64;
    /// Height plus what the ground is made of.
    fn surface(&self, dir: DVec3, min_wavelength: f64) -> Surface;
    /// Sideways shift for drawn ground that hangs over.
    fn overhang(&self, _dir: DVec3, _height: f64) -> DVec3 {
        DVec3::ZERO
    }
    /// How far mountains here have ridges of their own, 0 to 1. Elsewhere the shader paints them.
    fn carved(&self, _dir: DVec3) -> f64 {
        0.0
    }
    /// The other way round: whose ground leans over to `dir` at this height. None where nothing leans.
    fn leaning(&self, _dir: DVec3, _height: f64) -> Option<DVec3> {
        None
    }
    /// Without air there is also no water, weather or life.
    fn has_air(&self) -> bool;
    /// Direction of the place made for landing.
    fn landing(&self) -> DVec3;
    /// Direction of what the eye is drawn to near there.
    fn landmark(&self) -> DVec3 {
        self.landing()
    }
    /// What to face after landing in the usual place, from the centre.
    fn facing(&self) -> DVec3 {
        let dir = self.landmark();
        dir * (self.radius() + self.height(dir, 0.0))
    }
    /// Metres per second, each second.
    fn gravity(&self) -> f64;
    /// Metres to swing out to the left on the way in, past something tall in front of the landing.
    fn swing_out(&self) -> f64 {
        0.0
    }
    /// The sky paints this body from far away, so its ground is only drawn from nearer.
    fn painted(&self) -> bool {
        false
    }
    /// Seen from space, detail reaches this many times further than usual. For small bodies with fine markings.
    fn detail_from_afar(&self) -> f64 {
        1.0
    }
    /// Metres below height 0 that no ground in sight goes under. Everything inside is solid.
    fn lowest(&self) -> f64;

    /// Straight up at a position.
    fn up(&self, position: DVec3) -> DVec3 {
        (position - self.center()).normalize()
    }
    /// Metres above height 0. Subtract `height` for the distance to the ground.
    fn altitude(&self, position: DVec3) -> f64 {
        position.distance(self.center()) - self.radius()
    }
    /// How near a position is, for telling which body matters there.
    fn away(&self, position: DVec3) -> f64 {
        self.altitude(position)
    }
    /// Something built rather than grown: walls all round, and a floor only where there is one.
    fn hull(&self) -> Option<&Hull> {
        None
    }
    /// The point on the ground in a direction.
    fn point(&self, dir: DVec3, min_wavelength: f64) -> DVec3 {
        self.center() + dir * (self.radius() + self.height(dir, min_wavelength))
    }
}

impl Ground for Planet {
    fn center(&self) -> DVec3 {
        DVec3::ZERO
    }
    fn radius(&self) -> f64 {
        PLANET_RADIUS
    }
    fn height(&self, dir: DVec3, min_wavelength: f64) -> f64 {
        Planet::height(self, dir, min_wavelength)
    }
    fn surface(&self, dir: DVec3, min_wavelength: f64) -> Surface {
        Planet::surface(self, dir, min_wavelength)
    }
    fn overhang(&self, dir: DVec3, height: f64) -> DVec3 {
        Planet::overhang(self, dir, height)
    }
    fn carved(&self, dir: DVec3) -> f64 {
        Planet::carved(self, dir)
    }
    fn has_air(&self) -> bool {
        true
    }
    fn gravity(&self) -> f64 {
        9.8
    }
    fn landing(&self) -> DVec3 {
        self.site().landing
    }
    fn landmark(&self) -> DVec3 {
        self.site().landmark
    }
    /// Deeper ground lies under the sea.
    fn lowest(&self) -> f64 {
        200.0
    }
}

#[derive(Clone)]
pub struct Bodies {
    pub planet: Arc<Planet>,
    pub moon: Arc<MoonGround>,
    pub ember: Arc<EmberGround>,
    pub ship: Arc<Hull>,
    /// Where the ship lies when it visits each of the others, in the order of `list`. It starts at the first.
    pub anchors: [Berth; 3],
    /// Towards the sun around the time of the visit.
    sun: DVec3,
}

impl Bodies {
    /// `sun` is the direction to the sun around the time of the visit.
    pub fn new(planet: Arc<Planet>, sun: DVec3) -> Self {
        let moon = Arc::new(MoonGround::new(Moon::new(&planet)));
        let ember = Arc::new(EmberGround::new(&planet, sun));
        let ship = Arc::new(crate::ship::hull(&planet));
        let anchors = [ship.berth, Berth::over(&*moon, sun), Berth::over(&*ember, sun)];
        Self { planet, moon, ember, ship, anchors, sun }
    }

    /// The ship's way from one world to another.
    pub fn voyage(&self, from: usize, to: usize) -> Course {
        let list = self.list();
        let end = |i: usize| (i, self.anchors[i], (self.anchors[i].position - list[i].center()).normalize());
        Course::new(end(from), end(to), self.sun)
    }

    /// The ship comes last, because the ground that is drawn goes by the places of the others.
    pub fn list(&self) -> [Arc<dyn Ground>; 4] {
        [self.planet.clone(), self.moon.clone(), self.ember.clone(), self.ship.clone()]
    }

    /// The body whose surface is closest.
    pub fn nearest(&self, position: DVec3) -> &dyn Ground {
        let [first, rest @ ..]: [&dyn Ground; 4] = [&*self.planet, &*self.moon, &*self.ember, &*self.ship];
        rest.into_iter().fold(first, |near, other| if other.away(position) < near.away(position) { other } else { near })
    }
}
