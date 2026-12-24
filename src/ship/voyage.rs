//! The whole ship on its way from one world to another.
//!
//! Aboard, everything is worked out as if the ship had never left its first berth: walls, decks, feet, the lander in the
//! bay. Only what is seen is carried over to where the ship really is. `Course::pose` says where, from the time alone.

use std::sync::Arc;

use glam::{DMat3, DQuat, DVec3};

use super::Berth;

/// Seconds until the bow points the right way, and until the ship lies as it should at the other end.
const TURN: f64 = 26.0;
/// It starts to move while it still turns, and stops before it has turned back.
const HEAD_START: f64 = 9.0;
/// Seconds on the move.
const CROSS: f64 = 82.0;
/// The whole voyage.
pub const SECONDS: f64 = CROSS + 2.0 * HEAD_START;
/// Metres. Speed grows with the distance from either end in units of this, so worlds fall away and grow evenly.
const PACE: f64 = 420_000.0;
/// Seconds to gather way.
const SOFT: f64 = 12.0;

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
    /// How it lies on the way: bow ahead, windows to the sun.
    between: DQuat,
    /// Places at even distances, and how long the way is.
    way: Arc<Vec<DVec3>>,
    long: f64,
}

impl Course {
    /// `up` points away from the worlds at both ends.
    pub fn new(from: (usize, Berth, DVec3), to: (usize, Berth, DVec3), sun: DVec3) -> Self {
        let (a, d) = (from.1.position, to.1.position);
        let far = a.distance(d);
        // Straight up from one world and straight down on the other, so that it never passes through either.
        let (b, c) = (a + from.2 * far * 0.30, d + to.2 * far * 0.30);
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
        let back = (a - d).normalize();
        let side = sun.reject_from(back).try_normalize().unwrap_or(back.any_orthonormal_vector());
        let between = DQuat::from_mat3(&DMat3::from_cols(side, back.cross(side), back));
        Self { from: from.0, to: to.0, ends: [from.1, to.1], between, way: Arc::new(way), long }
    }

    /// Metres gone after so many seconds on the move.
    fn gone(&self, time: f64) -> f64 {
        let half = CROSS * 0.5;
        // Time that starts slowly.
        let soft = |t: f64| if t < SOFT { t * t * t / (SOFT * SOFT) * (1.0 - 0.5 * t / SOFT) } else { t - SOFT * 0.5 };
        let rate = (1.0 + self.long * 0.5 / PACE).ln() / soft(half);
        let near = |t: f64| PACE * ((rate * soft(t)).exp() - 1.0);
        let t = time.clamp(0.0, CROSS);
        if t < half { near(t) } else { self.long - near(CROSS - t) }
    }

    /// Where the ship is and how it lies, `time` seconds after the start.
    pub fn pose(&self, time: f64) -> Berth {
        let t = time - HEAD_START;
        let at = (self.gone(t) / self.long).clamp(0.0, 1.0) * (self.way.len() - 1) as f64;
        let i = (at as usize).min(self.way.len() - 2);
        let position = self.way[i].lerp(self.way[i + 1], at - i as f64);
        let near = |q: DQuat| if q.dot(self.between) < 0.0 { -q } else { q };
        let rotation = if time < SECONDS * 0.5 {
            near(self.ends[0].rotation).slerp(self.between, ease(time / TURN))
        } else {
            self.between.slerp(near(self.ends[1].rotation), ease((time - SECONDS + TURN) / TURN))
        };
        Berth { position, rotation, coast: self.ends[(time > SECONDS * 0.5) as usize].coast }
    }

    /// 0 to 1: how hard the engines push.
    pub fn thrust(&self, time: f64) -> f64 {
        let on = |t: f64| ease(t / 7.0);
        // Hard at first, then idling, and hard again to slow down.
        let t = time - HEAD_START * 0.5;
        let end = SECONDS - HEAD_START;
        let burn = on(t) * (1.0 - 0.65 * on(t - 24.0)) + 0.65 * on(time - end + 34.0);
        (burn * (1.0 - on(time - end + 4.0))).clamp(0.0, 1.0)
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
                let (mut seen, mut fastest, mut quickest, mut lowest) = (first, 0.0_f64, 0.0_f64, f64::MAX);
                const DT: f64 = 1.0 / 30.0;
                for i in 1..=(SECONDS / DT) as usize {
                    let now = course.pose(i as f64 * DT);
                    let speed = now.position.distance(seen.position) / DT;
                    let turn = now.rotation.angle_between(seen.rotation) / DT;
                    (fastest, quickest) = (fastest.max(speed), quickest.max(turn));
                    for body in &list[..3] {
                        lowest = lowest.min(now.position.distance(body.center()) - body.radius());
                        // A world never rushes up faster than the eye can follow.
                        let high = now.position.distance(body.center()) - body.radius();
                        assert!(speed < high * 0.45 + 2_000.0, "{speed:.0} m/s at {high:.0} m, {from} to {to}, {:.1} s", i as f64 * DT);
                    }
                    seen = now;
                }
                println!("{from} to {to}: {:.0} km, up to {:.0} km/s and {quickest:.2} rad/s, never lower than {:.0} km", course.long / 1e3, fastest / 1e3, lowest / 1e3);
                assert!(quickest < 0.27 && lowest > 150_000.0);
            }
        }
    }
}
