//! A stand-in for a person at the controls. Presses the same buttons, so tests
//! and captures cover the real flight, landing and walking code.

use glam::{DVec3, dvec2};

use crate::flight::{Aim, Player, tangent};
use crate::input::Controls;

/// Seconds spent walking away from the lander before turning back.
const WALK: f64 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Choose,
    Descend,
    LookAround,
    StepOut,
    Walk,
    Return,
    GetIn,
    LiftOff,
    Leave,
    Climb,
    Done,
}

pub struct Pilot {
    pub stage: Stage,
    /// Seconds in this stage.
    time: f64,
}

impl Default for Pilot {
    fn default() -> Self {
        Self { stage: Stage::Choose, time: 0.0 }
    }
}

impl Pilot {
    pub fn controls(&mut self, p: &Player, dt: f64) -> Controls {
        use Stage::*;
        self.time += dt;
        let t = self.time;
        let idle = Controls::default();
        let press = Controls { act: true, ..idle };
        let next = |s: &mut Self, stage| {
            s.stage = stage;
            s.time = 0.0;
        };
        match self.stage {
            Choose => {
                if p.on_course() {
                    next(self, Descend);
                }
                if t > 3.0 { press } else { idle }
            }
            Descend => {
                if p.parked() {
                    next(self, LookAround);
                }
                // Lean on the stick now and then, as people do.
                let lean = match t {
                    20.0..23.0 => 0.7,
                    34.0..36.0 => -0.6,
                    _ => 0.0,
                };
                let glance = if (45.0..45.8).contains(&t) { 0.6 } else { 0.0 };
                Controls { travel: dvec2(lean, 0.0), look: dvec2(glance * dt, 0.0), ..idle }
            }
            LookAround => {
                if t > 4.0 {
                    next(self, StepOut);
                }
                idle
            }
            StepOut => {
                if p.walking() {
                    next(self, Walk);
                }
                if t < 0.2 { press } else { idle }
            }
            Walk => {
                if t > WALK {
                    next(self, Return);
                }
                let turn = if (t % 9.0) > 7.5 { 0.45 } else { 0.0 };
                let level = -p.look().dot(p.eye().position.normalize()) * 0.8;
                Controls {
                    travel: dvec2(0.0, 1.0),
                    look: dvec2(turn, level) * dt,
                    fast: (10.0..15.0).contains(&t),
                    jump: (17.0..17.2).contains(&t),
                    ..idle
                }
            }
            Return => {
                if p.near_lander() {
                    next(self, GetIn);
                    return idle;
                }
                Controls { travel: dvec2(0.0, 1.0), look: face(p, p.lander().0) * 3.0 * dt, ..idle }
            }
            GetIn => {
                if p.parked() {
                    next(self, LiftOff);
                }
                if t < 0.2 { press } else { idle }
            }
            LiftOff => {
                if t > 4.0 {
                    next(self, Leave);
                }
                Controls { climb: if t > 1.0 { 1.0 } else { 0.0 }, ..idle }
            }
            Leave => {
                if p.on_course() {
                    next(self, Climb);
                    return idle;
                }
                match p.aim() {
                    Some(Aim::Orbit) => press,
                    _ => Controls { look: dvec2(0.0, 1.0) * dt, ..idle },
                }
            }
            Climb => {
                if !p.on_course() {
                    next(self, Done);
                }
                idle
            }
            Done => idle,
        }
    }
}

/// Yaw and pitch from where the player looks to a place, radians.
fn face(p: &Player, place: DVec3) -> glam::DVec2 {
    let eye = p.eye().position;
    let up = eye.normalize();
    let (a, b) = (tangent(p.look(), up), tangent(place - eye, up));
    let yaw = -a.cross(b).dot(up).atan2(a.dot(b));
    dvec2(yaw, -p.look().dot(up) * 0.3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flight::{Ground, arc, surface_point, test_planet};
    use crate::planet::PLANET_RADIUS;

    /// Orbit to orbit through the buttons a player would press.
    #[test]
    fn whole_trip() {
        const DT: f64 = 1.0 / 30.0;
        let planet = test_planet();
        let g = Ground { planet, drawn: None, trunks: &[] };
        let summit = surface_point(planet, planet.site().landmark);
        let mut p = Player::in_orbit(planet);
        let mut pilot = Pilot::default();
        let (mut stage, mut began, mut steps) = (Stage::Choose, 0.0, 0);
        let mut landed_after = 0.0;
        for i in 0..(400.0 / DT) as usize {
            let time = i as f64 * DT;
            let controls = pilot.controls(&p, DT);
            p.step(&g, &controls, DT);
            if pilot.stage != stage {
                println!("{:?} took {:.1} s", stage, time - began);
                if stage == Stage::Descend {
                    landed_after = time - began;
                }
                (stage, began) = (pilot.stage, time);
            }
            let eye = p.eye();
            let clear = p.clearance(&g);
            assert!(clear > 1.0, "eye {clear} m above ground at {time}, {stage:?}");
            match stage {
                Stage::Descend => {
                    let off = (summit - eye.position).normalize().dot(eye.rotation * DVec3::NEG_Z).acos();
                    assert!(off < 0.75, "summit {off} rad off centre at {time}");
                }
                Stage::Walk | Stage::Return => {
                    let gap = p.foot_gap(&g).unwrap_or(0.0);
                    assert!(gap.abs() < 0.1, "feet {gap} m off the ground at {time}");
                    assert!(clear < 3.0, "eye {clear} m above ground at {time}");
                    steps = steps.max(p.steps_taken());
                }
                Stage::Done => break,
                _ => {}
            }
        }
        assert_eq!(stage, Stage::Done);
        assert!((70.0..115.0).contains(&landed_after), "landed after {landed_after} s");
        assert!(steps > 25, "{steps} steps");
        assert!(p.eye().position.length() - PLANET_RADIUS > 380_000.0);
        assert!(arc(p.lander().0.normalize(), planet.site().landing) < 2.0e6);
    }
}
