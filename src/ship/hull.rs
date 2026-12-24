//! What is solid on the ship: boxes to bump into and decks to stand on. All places are on the ship's own axes.
//!
//! To the player the ship is one more body. Down is the ship's own floor, so its "centre" lies one planet radius under
//! the deck. That far off, up is the same everywhere aboard and a flat deck is flat to a millimetre.

use glam::{DVec3, dvec3};

use super::{Berth, moving};
use crate::body::Ground;
use crate::planet::{PLANET_RADIUS, Surface};

/// Within this distance the ship is what counts as near, metres.
const REACH: f64 = 15_000.0;
/// Height of a missing deck. So far down that the ship no longer counts there, or the lander would set down on it.
const NOTHING: f64 = -50_000.0;
/// A floor this much above the feet is still a step up and not a wall.
const STEP: f64 = 0.5;

#[derive(Clone, Copy, Debug)]
pub struct Solid {
    pub low: DVec3,
    pub high: DVec3,
}

/// A level floor, from `low` to `high` as x and z.
#[derive(Clone, Copy, Debug)]
pub struct Deck {
    pub low: [f64; 2],
    pub high: [f64; 2],
    pub height: f64,
}

pub struct Hull {
    pub berth: Berth,
    solids: Vec<Solid>,
    /// Stop people but not the lander, which flies through the open side of the bay.
    rails: Vec<Solid>,
    /// Stop the lander but not people: no room to set down there.
    nets: Vec<Solid>,
    decks: Vec<Deck>,
    /// A box round everything.
    all: Solid,
    /// In front of the open bay, looking in.
    pub gate: DVec3,
}

impl Hull {
    pub fn new(berth: Berth, solids: Vec<Solid>, [rails, nets]: [Vec<Solid>; 2], decks: Vec<Deck>, gate: DVec3) -> Self {
        let low = solids.iter().fold(DVec3::INFINITY, |a, s| a.min(s.low));
        let high = solids.iter().fold(DVec3::NEG_INFINITY, |a, s| a.max(s.high));
        Self { berth, solids, rails, nets, decks, all: Solid { low, high }, gate }
    }

    /// Metres from a position in planet space to the nearest wall.
    pub fn distance(&self, position: DVec3) -> f64 {
        let p = self.berth.inside(position);
        let whole = self.all.distance(p);
        if whole > 2_000.0 {
            return whole;
        }
        self.solids.iter().map(|s| s.distance(p)).fold(f64::MAX, f64::min)
    }

    /// How far the lift or the car has gone after `time` seconds, in planet space.
    pub fn lift_offset(&self, line: usize, time: f64) -> DVec3 {
        self.berth.rotation * super::lift::offset(line, time)
    }

    /// Metres to the tender where it is after `time` seconds.
    pub fn tender_gap(&self, position: DVec3, time: f64) -> f64 {
        moving::tender_gap(self.berth.inside(position), time)
    }

    /// Whether a lander at a position can set off in a direction: well outside, with no part of the ship in the way.
    pub fn lets_go(&self, position: DVec3, toward: DVec3) -> bool {
        let p = self.berth.inside(position);
        self.all.distance(p) > 15.0 && !self.all.between(p, p + self.berth.rotation.inverse() * toward * 1.0e6)
    }

    /// Straight up from the decks, in planet space.
    pub fn roof(&self) -> DVec3 {
        self.berth.rotation * DVec3::Y
    }

    /// Metres above height 0 of the deck under a position in planet space.
    pub fn floor_under(&self, position: DVec3) -> f64 {
        let p = self.berth.inside(position);
        self.deck(p.x, p.z, p.y + STEP).map_or(NOTHING, |y| y + self.sag(p.x, p.z))
    }

    fn deck(&self, x: f64, z: f64, below: f64) -> Option<f64> {
        let under = |d: &&Deck| d.height <= below && x >= d.low[0] && x <= d.high[0] && z >= d.low[1] && z <= d.high[1];
        self.decks.iter().filter(under).map(|d| d.height).reduce(f64::max)
    }

    /// How far a flat deck rises above a ball that touches it at the origin.
    fn sag(&self, x: f64, z: f64) -> f64 {
        (x * x + z * z) / (2.0 * PLANET_RADIUS)
    }

    /// Where to steer next, on the way from outside to the gate: straight there, or round the ship when it is in the way.
    pub fn way_to_gate(&self, position: DVec3) -> DVec3 {
        let from = self.berth.inside(position);
        let wide = Solid { low: self.all.low - 40.0, high: self.all.high + 40.0 };
        let (low, high) = (wide.low - 30.0, wide.high + 30.0);
        // Over and under the ship along its middle, and past bow and stern.
        let corners = [
            dvec3(high.x, high.y, 0.0), dvec3(high.x, low.y, 0.0), dvec3(low.x, high.y, 0.0), dvec3(low.x, low.y, 0.0),
            dvec3(high.x, 0.0, low.z), dvec3(high.x, 0.0, high.z),
        ];
        let straight = |a: DVec3, b: DVec3| if wide.between(a, b) { f64::MAX } else { a.distance(b) };
        // From each corner to the gate, over one more corner if need be.
        let onward = |c: DVec3| corners.iter().map(|d| straight(c, *d) + straight(*d, self.gate)).fold(straight(c, self.gate), f64::min);
        let next = if straight(from, self.gate) < f64::MAX {
            self.gate
        } else {
            let far = |c: &DVec3| straight(from, *c) + onward(*c);
            corners.into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).filter(|c| far(c) < f64::MAX).unwrap_or(self.gate)
        };
        self.berth.outside(next)
    }

    /// Move a ball out of whatever it is in. Two rounds are enough for a corner.
    /// `time` tells where the tender is.
    pub fn keep_out(&self, position: DVec3, radius: f64, time: f64) -> DVec3 {
        let start = self.berth.inside(position);
        // It swings out further than anything that is fixed.
        let mut p = moving::keep_off_tender(start, radius, time);
        if self.all.distance(p) > radius {
            return if p == start { position } else { self.berth.outside(p) };
        }
        for _ in 0..3 {
            for s in self.solids.iter().chain(&self.nets) {
                p = s.push(p, radius);
            }
        }
        if p == start { position } else { self.berth.outside(p) }
    }

    /// The same for someone standing at `feet`: an upright post that ignores what they can step on.
    pub fn keep_out_walker(&self, feet: DVec3, radius: f64) -> DVec3 {
        let start = self.berth.inside(feet);
        let mut p = start;
        for _ in 0..3 {
            for s in self.solids.iter().chain(&self.rails).filter(|s| s.high.y > start.y + STEP && s.low.y < start.y + 1.85) {
                let flat = Solid { low: s.low.with_y(-1.0), high: s.high.with_y(1.0) };
                p = flat.push(p.with_y(0.0), radius);
            }
        }
        let p = p.with_y(start.y);
        if p == start { feet } else { self.berth.outside(p) }
    }
}

impl Solid {
    /// Whether it lies between two places.
    fn between(&self, a: DVec3, b: DVec3) -> bool {
        let inverse = (b - a).recip();
        let (t0, t1) = ((self.low - a) * inverse, (self.high - a) * inverse);
        t0.min(t1).max_element().max(0.0) < t0.max(t1).min_element().min(1.0)
    }

    pub(super) fn distance(&self, p: DVec3) -> f64 {
        p.distance(p.clamp(self.low, self.high))
    }

    pub(super) fn push(&self, p: DVec3, radius: f64) -> DVec3 {
        let near = p.clamp(self.low, self.high);
        let away = p - near;
        let gap = away.length();
        if gap >= radius {
            return p;
        }
        if gap > 1e-9 {
            return near + away * (radius / gap);
        }
        // Inside: out by the nearest side.
        let ways = [
            (p.x - self.low.x, DVec3::NEG_X), (self.high.x - p.x, DVec3::X), (p.y - self.low.y, DVec3::NEG_Y),
            (self.high.y - p.y, DVec3::Y), (p.z - self.low.z, DVec3::NEG_Z), (self.high.z - p.z, DVec3::Z),
        ];
        let (depth, way) = ways.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        p + way * (depth + radius)
    }
}

impl Ground for Hull {
    fn center(&self) -> DVec3 {
        self.berth.position - self.roof() * PLANET_RADIUS
    }
    fn radius(&self) -> f64 {
        PLANET_RADIUS
    }
    fn height(&self, dir: DVec3, _: f64) -> f64 {
        let own = self.berth.rotation.inverse() * dir;
        let (x, z) = (own.x / own.y * PLANET_RADIUS, own.z / own.y * PLANET_RADIUS);
        self.deck(x, z, f64::MAX).map_or(NOTHING, |y| y + self.sag(x, z))
    }
    fn surface(&self, dir: DVec3, min_wavelength: f64) -> Surface {
        Surface { height: self.height(dir, min_wavelength), water: f64::MIN, ..Default::default() }
    }
    fn has_air(&self) -> bool {
        false
    }
    fn gravity(&self) -> f64 {
        9.8
    }
    fn landing(&self) -> DVec3 {
        self.roof()
    }
    fn lowest(&self) -> f64 {
        -NOTHING
    }
    /// Only close by does the ship count at all.
    fn away(&self, position: DVec3) -> f64 {
        let far = self.distance(position);
        if far < REACH { far } else { f64::MAX }
    }
    fn hull(&self) -> Option<&Hull> {
        Some(self)
    }
}
