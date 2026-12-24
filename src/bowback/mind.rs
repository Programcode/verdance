//! What a bowback does with its morning, and what it makes of you.
//!
//! It drinks at the shore, walks from one place in the forest to the next, and stands a while. When someone comes near
//! it stops and looks, head first. Whoever stands still may stay. From whoever comes closer it walks away, in no hurry.

use glam::{DVec2, DVec3, dvec2, dvec3};
use std::f64::consts::{PI, TAU};

use super::Map;
use super::shape::Shine;
use super::walk::{Floor, Head, Walker, Wish};
use crate::forest::Trunk;

/// Metres at which it notices someone walking, and at which that is too close.
const NOTICE: f64 = 34.0;
const CLOSE: f64 = 12.5;
/// Its walking pace, and the pace at which it leaves, metres per second.
const PACE: f64 = 1.05;
const LEAVE: f64 = 1.4;
/// Room it wants on either side, metres.
const SIDE: f64 = 1.7;

/// Someone it may notice.
#[derive(Clone, Copy, Debug)]
pub struct Visitor {
    pub at: DVec3,
    /// In the lander, which can be heard from much further.
    pub flying: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Doing {
    /// At the shore, `true` while its head is down.
    Drinking(bool),
    Standing,
    Walking,
    Watching,
    Leaving,
}

/// Where one can walk.
pub struct Way<'a> {
    pub map: &'a Map,
    pub trunks: &'a [Trunk],
    /// Others who need their room: where they are, and how much of it.
    pub keep_off: [Option<(DVec3, f64)>; 3],
}

pub struct Mind {
    pub doing: Doing,
    /// Seconds since that began, and until something else does.
    since: f64,
    until: f64,
    /// Places it visits, on the map. The first is the shore.
    places: Vec<DVec2>,
    next: usize,
    /// Out over the water, from the shore.
    water: DVec3,
    heading: f64,
    chosen: f64,
    /// Seconds someone has been in sight.
    seen: f64,
    /// How near they were when it got used to them. It looks up again when they come nearer than that.
    used: f64,
    /// How much its lights are up, 0 to 1, and for how long it has lived.
    stir: f64,
    clock: f64,
    dice: u64,
}

impl Mind {
    /// `water` is a point on the surface that it can reach from the first of its places.
    pub fn new(places: Vec<DVec2>, water: DVec3, drinking: bool, seed: u64) -> Self {
        let doing = if drinking { Doing::Drinking(true) } else { Doing::Standing };
        Self { doing, since: 0.0, until: 9.0, places, next: 1, water, heading: 0.0, chosen: f64::MIN, seen: 0.0, used: NOTICE, stir: 0.0, clock: 0.0, dice: seed | 1 }
    }

    pub fn shine(&self) -> Shine {
        Shine { calm: 0.07, stir: self.stir as f32, clock: self.clock as f32 }
    }

    /// Has it just seen something? Its companion looks up at that.
    pub fn alert(&self) -> bool {
        matches!(self.doing, Doing::Watching | Doing::Leaving) && self.since < 3.0
    }

    fn roll(&mut self, low: f64, high: f64) -> f64 {
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 7;
        self.dice ^= self.dice << 17;
        low + (high - low) * (self.dice >> 40) as f64 / (1u64 << 24) as f64
    }

    fn turn_to(&mut self, doing: Doing, low: f64, high: f64) {
        self.until = self.roll(low, high);
        (self.doing, self.since) = (doing, 0.0);
    }

    /// `other` is where its companion is and whether that one has just seen something.
    pub fn think(&mut self, me: &Walker, who: Option<Visitor>, other: Option<(DVec3, bool)>, way: &Way, dt: f64) -> Wish {
        let mut wish = self.decide(me, who, other, way, dt);
        // It never walks into anyone. It waits until they, or it, have found another way.
        let ahead = dvec2(me.yaw().sin(), me.yaw().cos());
        let blocked = way.keep_off.iter().flatten().any(|(p, room)| {
            let to = dvec2(p.x, p.z) - me.at();
            let along = to.dot(ahead);
            along > 0.0 && along < room + 3.0 && to.perp_dot(ahead).abs() < room * 0.55
        });
        if blocked {
            wish.speed = wish.speed.min(0.35 * (turned(me.yaw(), wish.heading).abs() > 0.3) as u32 as f64);
        }
        wish
    }

    fn decide(&mut self, me: &Walker, who: Option<Visitor>, other: Option<(DVec3, bool)>, way: &Way, dt: f64) -> Wish {
        self.since += dt;
        self.clock += dt;
        let at = me.at();
        let near = who.map(|w| {
            let p = w.at;
            let far = dvec2(p.x, p.z).distance(at) / if w.flying { 2.6 } else { 1.0 };
            (p, far)
        });
        // Behind its back it takes longer to notice.
        let ahead = near.map_or(0.0, |(p, _)| (f64::atan2(p.x - at.x, p.z - at.y) - me.yaw()).cos());
        let sees = near.is_some_and(|(_, far)| far < NOTICE * (0.72 + 0.28 * ahead));
        self.seen = if sees { self.seen + dt } else { (self.seen - dt * 0.3).max(0.0) }.min(8.0);
        let far = near.map_or(f64::MAX, |n| n.1);
        // Slowly it forgets them again.
        self.used = (self.used.min(far + 4.0) + dt * 0.04).min(NOTICE);
        let busy = matches!(self.doing, Doing::Watching | Doing::Leaving);
        if far < CLOSE && self.doing != Doing::Leaving && self.seen > 0.8 {
            self.turn_to(Doing::Leaving, 9.0, 14.0);
            self.chosen = f64::MIN;
        } else if !busy && self.seen > 0.8 && self.since > 1.0 && far < self.used - 3.0 {
            self.turn_to(Doing::Watching, 9.0, 16.0);
        } else if !busy && other.is_some_and(|(_, alert)| alert) && self.roll(0.0, 1.0) < dt * 0.7 {
            // The other one has seen something.
            self.turn_to(Doing::Watching, 6.0, 10.0);
        }
        let over = self.since > self.until;
        match self.doing {
            Doing::Drinking(down) if over => {
                if down {
                    self.turn_to(Doing::Drinking(false), 4.0, 7.0);
                } else if self.roll(0.0, 1.0) < 0.7 {
                    self.turn_to(Doing::Drinking(true), 8.0, 14.0);
                } else {
                    self.go_on();
                }
            }
            Doing::Standing if over => self.go_on(),
            // It has got used to whoever keeps still, and goes about its day until they move closer.
            Doing::Watching if over => {
                self.used = far.min(NOTICE);
                self.go_on();
            }
            Doing::Leaving if over && far > CLOSE * 2.6 => self.go_on(),
            Doing::Walking if self.places[self.next].distance(at) < 3.5 => {
                if self.next == 0 {
                    self.turn_to(Doing::Drinking(true), 9.0, 15.0);
                } else {
                    self.turn_to(Doing::Standing, 5.0, 14.0);
                }
                self.next = (self.next + 1) % self.places.len();
            }
            _ => {}
        }

        let stir = match self.doing {
            Doing::Watching => 1.0 - 0.6 * smooth((self.since - 1.5) / 4.0),
            Doing::Leaving => 0.5,
            _ => 0.0,
        };
        self.stir += (stir - self.stir) * (1.0 - (-dt / 0.8).exp());

        let someone = near.filter(|(_, far)| *far < NOTICE * 1.6).map(|n| n.0);
        let still = |head, look| Wish { speed: 0.0, heading: me.yaw(), head, look };
        match self.doing {
            Doing::Drinking(true) if self.since > 0.6 => still(Head::Down(self.water), None),
            Doing::Drinking(_) | Doing::Standing => still(Head::Carried, None),
            Doing::Watching => {
                // Before it knows who it is, it looks where its companion looks, or at the companion.
                let look = someone.or(other.map(|o| o.0));
                still(Head::Raised, look)
            }
            Doing::Walking => {
                let goal = self.places[self.next] - at;
                let heading = self.steer(at, me.yaw(), f64::atan2(goal.x, goal.y), way);
                Wish { speed: PACE, heading, head: Head::Carried, look: None }
            }
            Doing::Leaving => {
                let from = near.map_or(DVec2::ZERO, |(p, _)| at - dvec2(p.x, p.z));
                let heading = self.steer(at, me.yaw(), f64::atan2(from.x, from.y), way);
                // One more look over its shoulder before it goes.
                let glance = self.since < 2.2 || (self.since > 7.0 && self.since < 9.5);
                Wish { speed: LEAVE, heading, head: if glance { Head::Raised } else { Head::Carried }, look: someone.filter(|_| glance) }
            }
        }
    }

    fn go_on(&mut self) {
        self.turn_to(Doing::Walking, 0.0, 1.0);
        self.seen = 0.0;
        self.chosen = f64::MIN;
    }

    /// The heading closest to `want` that leads round trunks, deep water and steep ground.
    fn steer(&mut self, at: DVec2, yaw: f64, want: f64, way: &Way) -> f64 {
        if self.since - self.chosen < 0.5 {
            return self.heading;
        }
        self.chosen = self.since;
        let cost = |heading: f64| {
            let dir = dvec2(heading.sin(), heading.cos());
            let mut cost = 0.55 * turned(want, heading).abs() + 0.25 * turned(yaw, heading).abs();
            for t in way.trunks {
                let p = way.map.onto(t.base);
                let to = dvec2(p.x, p.z) - at;
                let along = to.dot(dir);
                if !(-1.0..14.0).contains(&along) {
                    continue;
                }
                let gap = to.perp_dot(dir).abs() - t.radius as f64 * 1.25 - SIDE;
                if gap < 0.0 {
                    cost += (3.0 - 0.17 * along) * (1.0 + (-gap).min(1.0));
                } else if gap < 1.5 {
                    cost += 0.25 * (1.5 - gap);
                }
            }
            for (p, room) in way.keep_off.iter().flatten() {
                let to = dvec2(p.x, p.z) - at;
                let along = to.dot(dir);
                if along > -2.0 && along < 18.0 {
                    let gap = to.perp_dot(dir).abs() - room;
                    cost += 1.2 * (-gap / room).clamp(0.0, 1.0) * (1.6 - along.max(0.0) / 18.0);
                }
            }
            let here = way.map.height(at);
            for metres in [4.0, 8.0, 13.0] {
                let p = at + dir * metres;
                let rise = (way.map.height(p) - here).abs() / metres;
                cost += 6.0 * (rise - 0.35).max(0.0) + if way.map.depth(p) > 0.35 { 12.0 / metres } else { 0.0 };
            }
            cost
        };
        let best = (0..36).map(|i| want + i as f64 / 36.0 * TAU).map(|h| (cost(h), h)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        self.heading = best.1;
        best.1
    }
}

fn turned(from: f64, to: f64) -> f64 {
    (to - from + PI).rem_euclid(TAU) - PI
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A place at the water's edge: where to stand, and a point on the surface in front.
pub fn shore(map: &Map, near: DVec2) -> Option<(DVec2, DVec3, f64)> {
    // Out from here in all directions until there is water to drink.
    let ways = (0..24).map(|i| i as f64 / 24.0 * TAU);
    ways.filter_map(|yaw| {
        let dir = dvec2(yaw.sin(), yaw.cos());
        let edge = (0..50).map(|k| k as f64).find(|d| map.depth(near + dir * *d) > 0.06)?;
        // It stands with its shoulders two steps back.
        let stand = near + dir * (edge - 1.6);
        let sip = near + dir * (edge + 0.7);
        let top = map.height(sip) + map.depth(sip);
        Some((edge, (stand, dvec3(sip.x, top, sip.y), yaw)))
    })
    .min_by(|a, b| a.0.total_cmp(&b.0))
    .map(|f| f.1)
}
