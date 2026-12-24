//! The whole ship on its way from one world to another.
//!
//! Aboard, everything is worked out as if the ship had never left its first berth: walls, decks, feet, the lander in the
//! bay. Only what is seen is carried over to where the ship really is. `Course::pose` says where, from the time alone.

use std::sync::Arc;

use glam::{DMat3, DQuat, DVec3};

use super::Berth;

/// Seconds until the bow points the right way, and until the ship lies as it should at the other end.
const TURN: f64 = 24.0;
/// It starts to move while it still turns, and stops before it has turned back.
const HEAD_START: f64 = 9.0;
/// Seconds to leave one world behind, and to come to the other. The second is what people watch from the helm.
const LEAVE: f64 = 21.0;
const APPROACH: f64 = 31.0;
/// When one goes over into the other, and the whole voyage.
pub const MIDDLE: f64 = HEAD_START + LEAVE;
pub const SECONDS: f64 = LEAVE + APPROACH + 2.0 * HEAD_START;
/// Metres. Speed grows with the distance from either end in units of this, so worlds fall away and grow evenly.
const PACE: f64 = 470_000.0;
/// Seconds to gather way.
const SOFT: f64 = 9.0;
/// Radians: how far it rolls over on the way, so that the sun wanders over the floors and the stars go round.
const ROLL: f64 = 1.7;

fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (6.0 * t - 15.0) + 10.0)
}

/// One way through space, worked out when it starts.
#[derive(Clone, Debug)]
pub struct Course {
    /// Which worlds, by their places in `Bodies::list`.
    pub from: usize,
    pub to: usize,
    ends: [Berth; 2],
    /// Middle of the world it goes to, which the bow points at on the way, and the way to the side it keeps.
    ahead: DVec3,
    side: DVec3,
    /// Places at even distances, and how long the way is.
    way: Arc<Vec<DVec3>>,
    long: f64,
    /// How quickly speed grows on leaving, and falls on the approach, per second.
    rates: [f64; 2],
}

/// Time that starts slowly.
fn soft(t: f64) -> f64 {
    if t < SOFT { t * t * t / (SOFT * SOFT) * (1.0 - 0.5 * t / SOFT) } else { t - SOFT * 0.5 }
}

/// Part of the turn from one way of lying to another that itself still moves. Which way round is settled by where the
/// other is `midway`: the shorter way may change on the way, and the ship would jump.
fn swing(from: DQuat, midway: DQuat, to: DQuat, part: f64) -> DQuat {
    let midway = if from.dot(midway) < 0.0 { -midway } else { midway };
    let to = if midway.dot(to) < 0.0 { -to } else { to };
    let (axis, angle) = (from.inverse() * to).to_axis_angle();
    from * DQuat::from_axis_angle(axis, angle * part)
}

impl Course {
    /// Each end is a world, the berth there, and the middle of that world.
    pub fn new(from: (usize, Berth, DVec3), to: (usize, Berth, DVec3), sun: DVec3) -> Self {
        let (a, d) = (from.1.position, to.1.position);
        let (rise, drop) = ((a - from.2).normalize(), (d - to.2).normalize());
        let far = a.distance(d);
        // Straight up from one world and straight down on the other, so that it never passes through either.
        // Longer arms would swing it past the third world on the longest way.
        let (b, c) = (a + rise * far * 0.15, d + drop * far * 0.15);
        let point = |t: f64| {
            let u = 1.0 - t;
            a * u * u * u + b * 3.0 * u * u * t + c * 3.0 * u * t * t + d * t * t * t
        };
        const FINE: usize = 4_000;
        let fine: Vec<DVec3> = (0..=FINE).map(|i| point(i as f64 / FINE as f64)).collect();
        let mut run = vec![0.0f64];
        for w in fine.windows(2) {
            run.push(run[run.len() - 1] + w[0].distance(w[1]));
        }
        let long = run[FINE];
        const EVEN: usize = 1_000;
        let mut i = 0;
        let mut way: Vec<DVec3> = (0..EVEN)
            .map(|k| {
                let at = long * k as f64 / EVEN as f64;
                while run[i + 1] < at {
                    i += 1;
                }
                fine[i].lerp(fine[i + 1], (at - run[i]) / (run[i + 1] - run[i]))
            })
            .collect();
        way.push(d);
        // Where both halves meet they are equally fast.
        let rates = |met: f64| [(1.0 + met / PACE).ln() / soft(LEAVE), (1.0 + (long - met) / PACE).ln() / soft(APPROACH)];
        let (mut low, mut high) = (0.0, long);
        for _ in 0..60 {
            let met = (low + high) * 0.5;
            let [a, b] = rates(met);
            if a * (met + PACE) < b * (long - met + PACE) { low = met } else { high = met }
        }
        // It comes down on the other world bow first, so it only ever pitches about this.
        let side = (d - a).cross(drop).try_normalize().unwrap_or((d - a).any_orthonormal_vector());
        let side = if side.dot(sun) < 0.0 { -side } else { side };
        Self { from: from.0, to: to.0, ends: [from.1, to.1], ahead: to.2, side, way: Arc::new(way), long, rates: rates(low) }
    }

    /// Metres gone after so many seconds on the move.
    fn gone(&self, time: f64) -> f64 {
        let near = |t: f64, rate: f64| PACE * ((rate * soft(t)).exp() - 1.0);
        let t = time.clamp(0.0, LEAVE + APPROACH);
        if t < LEAVE { near(t, self.rates[0]) } else { self.long - near(LEAVE + APPROACH - t, self.rates[1]) }
    }

    /// Where the ship is and how it lies, `time` seconds after the start.
    pub fn pose(&self, time: f64) -> Berth {
        let position = self.position(time);
        let rotation = if time < SECONDS * 0.5 {
            swing(self.ends[0].rotation, self.way_up(TURN * 0.5), self.way_up(time), ease(time / TURN))
        } else {
            let left = SECONDS - time;
            swing(self.ends[1].rotation, self.way_up(SECONDS - TURN * 0.5), self.way_up(time), ease(left / TURN))
        };
        Berth { position, rotation, coast: self.ends[(time > SECONDS * 0.5) as usize].coast }
    }

    /// How it lies on the way: bow to the other world, rolling over slowly.
    fn way_up(&self, time: f64) -> DQuat {
        let back = (self.position(time) - self.ahead).normalize();
        let side = self.side.reject_from(back).normalize();
        let rolled = -ROLL * (1.0 - ease((time - 6.0) / (SECONDS - TURN - 6.0)));
        DQuat::from_axis_angle(back, rolled) * DQuat::from_mat3(&DMat3::from_cols(side, back.cross(side), back))
    }

    fn position(&self, time: f64) -> DVec3 {
        let at = self.along(time) * (self.way.len() - 1) as f64;
        let i = (at as usize).min(self.way.len() - 2);
        self.way[i].lerp(self.way[i + 1], at - i as f64)
    }

    /// 0 to 1: how much of the way is behind it.
    pub fn along(&self, time: f64) -> f64 {
        (self.gone(time - HEAD_START) / self.long).clamp(0.0, 1.0)
    }

    /// 0 to 1: how hard the engines push. They go dark before the middle of the way.
    pub fn thrust(&self, time: f64) -> f64 {
        ease((time - 2.0) / 6.0) * (1.0 - ease((time - MIDDLE + 8.0) / 7.0))
    }

    /// 0 to 1: how hard the jets at the bow slow it down, once the other world comes closer.
    pub fn brake(&self, time: f64) -> f64 {
        ease((time - MIDDLE - 5.0) / 4.0) * (1.0 - ease((time - SECONDS + 12.0) / 7.0))
    }

    /// How fast it turns, -1 to 1, for the wheel at the helm.
    pub fn helm(&self, time: f64) -> f64 {
        let hump = |t: f64| {
            let t = (t / TURN).clamp(0.0, 1.0);
            16.0 * t * t * (1.0 - t) * (1.0 - t)
        };
        hump(time) - hump(time - SECONDS + TURN)
    }
}

/// From the first berth to where the ship is now, or back.
#[derive(Clone, Copy, Debug)]
pub struct Carry {
    pub home: Berth,
    pub now: Berth,
}

impl Carry {
    /// A place worked out aboard, in planet space.
    pub fn out(&self, place: DVec3) -> DVec3 {
        self.now.outside(self.home.inside(place))
    }
    /// A place in planet space, as it counts aboard.
    pub fn back(&self, place: DVec3) -> DVec3 {
        self.home.outside(self.now.inside(place))
    }
    /// The same for directions, as a turn.
    pub fn turn(&self) -> DQuat {
        self.now.rotation * self.home.rotation.inverse()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flight::test_bodies;

    /// From every world to every other: never through one, no jumps, and it lies at both ends as it should.
    #[test]
    fn voyages_are_smooth_and_miss_every_world() {
        let bodies = test_bodies();
        let list = bodies.list();
        for from in 0..3 {
            for to in (0..3).filter(|to| *to != from) {
                let course = bodies.voyage(from, to);
                let (first, last) = (course.pose(0.0), course.pose(SECONDS));
                assert!(first.position.distance(bodies.anchors[from].position) < 1.0);
                assert!(last.position.distance(bodies.anchors[to].position) < 1.0);
                assert!(last.rotation.angle_between(bodies.anchors[to].rotation) < 1e-6);
                let (mut seen, mut fastest, mut quickest, mut lowest, mut rush) = (first, 0.0_f64, 0.0_f64, f64::MAX, 0.0_f64);
                const DT: f64 = 1.0 / 30.0;
                for i in 1..=(SECONDS / DT) as usize {
                    let now = course.pose(i as f64 * DT);
                    let speed = now.position.distance(seen.position) / DT;
                    let turn = now.rotation.angle_between(seen.rotation) / DT;
                    (fastest, quickest) = (fastest.max(speed), quickest.max(turn));
                    for body in &list[..3] {
                        let high = now.position.distance(body.center()) - body.radius();
                        lowest = lowest.min(high);
                        // How fast it grows or passes by, in heights over it per second.
                        rush = rush.max((speed - 2_000.0) / high);
                    }
                    seen = now;
                }
                println!("{from} to {to}: {:.0} km, up to {:.0} km/s and {quickest:.2} rad/s, never lower than {:.0} km, rush {rush:.3}", course.long / 1e3, fastest / 1e3, lowest / 1e3);
                // No world rushes up or past faster than the eye can follow.
                assert!(quickest < 0.27 && lowest > 150_000.0 && rush < 0.45, "rush {rush:.3}, {from} to {to}");
            }
        }
    }
}
