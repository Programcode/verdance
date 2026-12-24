//! A stand-in for a person at the controls. Presses the same buttons, so tests
//! and captures cover the real flight, landing and walking code.

use glam::{DVec2, DVec3, dvec2};

use crate::body::Bodies;
use crate::flight::{Aim, EMBER, PLANET, Player, tangent};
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
    /// Where the walk out went, a metre apart. The same way leads back, round whatever stands between.
    trail: Vec<DVec3>,
}

impl Default for Pilot {
    fn default() -> Self {
        Self { stage: Stage::Choose, time: 0.0, trail: Vec::new() }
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
                let eye = p.eye().position;
                if self.trail.last().is_none_or(|last| last.distance(eye) > 1.0) {
                    self.trail.push(eye);
                }
                let turn = if (t % 9.0) > 7.5 { 0.45 } else { 0.0 };
                let level = -p.look().dot(p.up()) * 0.8;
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
                let eye = p.eye().position;
                while self.trail.last().is_some_and(|last| (*last - eye).reject_from(p.up()).length() < 1.5) {
                    self.trail.pop();
                }
                let yaw = face(p, self.trail.last().unwrap_or(&p.lander().0) - eye).x;
                let turn = dvec2(yaw, -p.look().dot(p.up()) * 0.3);
                Controls { travel: dvec2(0.0, 1.0), look: turn * 3.0 * dt, ..idle }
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

/// From the jungle to another body and home again, with the same buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AwayStage {
    Wait,
    LiftOff,
    FindWorld,
    Cross,
    LookAround,
    StepOut,
    /// Away from the planet, then turn round: the lander stands under it.
    Stroll,
    Regard,
    /// Long leaps past the lander, to the edge.
    Lope,
    LookBack,
    Return,
    GetIn,
    Leave,
    FindHome,
    ComeHome,
    Rest,
    Done,
}

/// The whole planet fits the view at this height. Metres.
const WORLD_IN_VIEW: std::ops::Range<f64> = 3.0e6..1.3e7;

pub struct AwayPilot {
    pub stage: AwayStage,
    /// Which body, by its place in `Bodies::list`.
    to: usize,
    /// Seconds in this stage.
    time: f64,
    /// How fast the head turns right now, so it starts and stops softly.
    pan: DVec2,
}

impl AwayPilot {
    pub fn bound_for(to: usize) -> Self {
        Self { stage: AwayStage::Wait, to, time: 0.0, pan: DVec2::ZERO }
    }

    pub fn controls(&mut self, p: &Player, bodies: &Bodies, dt: f64) -> Controls {
        use AwayStage::*;
        let t = self.time;
        self.time += dt;
        let idle = Controls::default();
        let press = Controls { act: true, ..idle };
        let tap = if t < 0.2 { press } else { idle };
        let rise = Controls { climb: if t > 0.5 { 1.0 } else { 0.0 }, ..idle };
        let list = bodies.list();
        let eye = p.eye().position;
        let to = |place: DVec3| (place - eye).normalize();
        let (up, away) = (p.up(), eye.distance(p.lander().0));
        // Along the ground towards what is worth facing there, and to the left of that.
        let onward = tangent(to(list[self.to].center() + list[self.to].facing()), up);
        let left = up.cross(onward);
        // On the crest, where the crater opens up below and there is still ground in front. Or by the fire.
        let edge = p.lander().0 + if self.to == EMBER { left * 14.0 + onward * 28.0 } else { left * 20.0 + onward * 27.0 };
        let height = list[p.body()].altitude(eye);
        let gaze = match self.stage {
            FindWorld => Some(to(list[self.to].center())),
            Cross if p.body() == PLANET && WORLD_IN_VIEW.contains(&height) => Some(to(list[PLANET].center())),
            // Round the lander's side, then straight back.
            Stroll => {
                let past = (eye - p.lander().0).dot(onward) < -3.0;
                // By the fire, over to the right as well, so the lander stands clear of the crown.
                let beside = if self.to == EMBER { -11.0 } else { 4.0 };
                let round = if self.to == EMBER { -6.0 } else { 6.0 };
                let way = p.lander().0 + if past { left * beside - onward * 40.0 } else { left * round - onward * 5.0 };
                Some((tangent(to(way), up) - up * 0.08).normalize())
            }
            Regard => Some(to(p.lander().0 + up * 4.5)),
            Lope => Some((tangent(to(edge), up) - up * 0.08).normalize()),
            // The planet right of the middle, the sunlit wall curving round to it.
            // On the burning world, the crown under the planet.
            LookBack if self.to == EMBER => Some((onward + up * 0.27).normalize()),
            LookBack => Some((onward + left * 0.22 + up * 0.1).normalize()),
            Return => Some(tangent(to(p.lander().0), up)),
            FindHome => Some(to(list[PLANET].center())),
            _ => None,
        };
        let wanted = gaze.map_or(DVec2::ZERO, |g| (face(p, g) * 1.8).clamp_length_max(0.9));
        self.pan += (wanted - self.pan) * (1.0 - (-dt / 0.3).exp());
        // Hands off lets the view drift back to where the course points.
        let look = if gaze.is_some() || self.pan.length() > 0.004 { self.pan * dt } else { DVec2::ZERO };
        let aimed = matches!(p.aim(), Some(Aim::Across { .. }));
        let walk = Controls { travel: dvec2(0.0, 1.0), ..idle };
        let (done, controls) = match self.stage {
            Wait => (t > 4.0, idle),
            LiftOff | Leave => (t > 5.0, rise),
            FindWorld | FindHome => (p.on_course(), if aimed { press } else { idle }),
            Cross | ComeHome => (p.parked(), idle),
            LookAround => (t > 4.0, idle),
            StepOut => (p.walking(), tap),
            Stroll => (away > 24.0, if t > 1.0 { walk } else { idle }),
            Regard => (t > 7.0, idle),
            Lope => {
                let there = (edge - eye).dot(onward) < 2.5;
                let leap = Controls { fast: t > 4.0, jump: (6.0..6.2).contains(&t), ..walk };
                (there || t > 35.0, if t > 1.5 && !there { leap } else { idle })
            }
            LookBack => (t > 11.0, idle),
            Return => (p.near_lander(), if t > 2.5 { walk } else { idle }),
            GetIn => (p.parked(), tap),
            Rest => (t > 6.0, idle),
            Done => (false, idle),
        };
        if done {
            const NEXT: [AwayStage; 17] = [
                Wait, LiftOff, FindWorld, Cross, LookAround, StepOut, Stroll, Regard, Lope, LookBack, Return, GetIn, Leave,
                FindHome, ComeHome, Rest, Done,
            ];
            self.stage = NEXT[self.stage as usize + 1];
            self.time = 0.0;
        }
        Controls { look, ..controls }
    }
}

/// Yaw and pitch that would turn the player's view to a direction, radians.
pub fn face(p: &Player, to: DVec3) -> DVec2 {
    let top = p.top();
    let (a, b) = (tangent(p.look(), top), tangent(to, top));
    let pitch = |v: DVec3| v.dot(top).clamp(-1.0, 1.0).asin();
    dvec2(-a.cross(b).dot(top).atan2(a.dot(b)), pitch(to) - pitch(p.look()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flight::{Ground, MOON, World, arc, surface_point, test_bodies, test_planet};
    use crate::planet::PLANET_RADIUS;

    /// Orbit to orbit through the buttons a player would press.
    #[test]
    fn whole_trip() {
        const DT: f64 = 1.0 / 30.0;
        let planet = test_planet();
        let (world, g) = (World::of(test_bodies()), Ground::of(planet));
        let summit = surface_point(planet, planet.site().landmark);
        let mut p = Player::in_orbit(planet);
        let mut pilot = Pilot::default();
        let (mut stage, mut began, mut steps) = (Stage::Choose, 0.0, 0);
        let mut landed_after = 0.0;
        for i in 0..(400.0 / DT) as usize {
            let time = i as f64 * DT;
            let controls = pilot.controls(&p, DT);
            p.step(&world, &controls, DT);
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

    /// The forest by the landing stands between the end of the walk and the lander.
    #[test]
    fn finds_the_way_back_through_the_trees() {
        const DT: f64 = 1.0 / 60.0;
        let planet = test_planet();
        let mut p = Player::at_rest(planet);
        let mut trunks = crate::trip::tests::test_forest().trunks_near(planet, p.lander().0, 90.0);
        // As wide as they are to a walker in the game.
        trunks.iter_mut().filter(|t| t.height > 15.0).for_each(|t| t.radius *= 1.3);
        let world = World { trunks: &trunks, ..World::of(test_bodies()) };
        let mut pilot = Pilot { stage: Stage::LookAround, ..Pilot::default() };
        for _ in 0..(90.0 / DT) as usize {
            let controls = pilot.controls(&p, DT);
            p.step(&world, &controls, DT);
            if pilot.stage == Stage::LiftOff {
                return;
            }
        }
        panic!("{:?}, {:.1} m from the lander", pilot.stage, p.eye().position.distance(p.lander().0));
    }

    #[test]
    fn to_the_moon_and_back() {
        there_and_back(MOON, 3.5..7.0);
    }

    #[test]
    fn to_the_burning_world_and_back() {
        there_and_back(EMBER, 2.5..5.0);
    }

    /// Jungle to another body to jungle, with leaps this high there. Prints where the time goes.
    fn there_and_back(body: usize, leaps: std::ops::Range<f64>) {
        use AwayStage::*;
        const DT: f64 = 1.0 / 30.0;
        let bodies = test_bodies();
        let landing = bodies.planet.site().landing;
        let world = World::of(bodies);
        let mut p = Player::at_rest(&bodies.planet);
        let mut pilot = AwayPilot::bound_for(body);
        let (mut stage, mut began, mut highest, mut turned) = (Wait, 0.0, 0.0_f64, 0.0_f64);
        let (mut took, mut seen) = (Vec::new(), p.eye());
        for i in 0..(700.0 / DT) as usize {
            let time = i as f64 * DT;
            let controls = pilot.controls(&p, bodies, DT);
            p.step(&world, &controls, DT);
            let eye = p.eye();
            let list = bodies.list();
            let ground = Ground::of(&*list[p.body()]);
            let clear = p.clearance(&ground);
            assert!(clear > 1.0, "eye {clear} m above ground at {time}, {stage:?}");
            let turn = eye.rotation.angle_between(seen.rotation) / DT;
            if turn > 1.2 {
                println!("  {stage:?} {time:.2}: view turns {turn:.2} rad/s, {clear:.0} m up");
            }
            turned = turned.max(turn);
            if matches!(stage, Cross | ComeHome) {
                if i % 150 == 0 {
                    let speed = eye.position.distance(seen.position) / DT;
                    println!("  {time:5.0} s body {} {:9.1} km up, {:7.1} km/s", p.body(), clear / 1e3, speed / 1e3);
                }
            }
            if matches!(stage, Stroll | Lope | Return) {
                highest = highest.max(clear);
            }
            seen = eye;
            if pilot.stage != stage {
                println!("{stage:?} took {:.1} s", time - began);
                took.push((stage, time - began));
                match stage {
                    Cross => {
                        assert_eq!(p.body(), body);
                        let there = &list[body];
                        assert!((there.landing() - p.up()).length() * there.radius() < 30.0);
                        let sight = (there.center() + there.facing() - eye.position).normalize();
                        assert!(sight.dot(p.look()) > 0.85, "facing past it: {}", sight.dot(p.look()));
                    }
                    ComeHome => assert!(arc(p.up(), landing) < 30.0),
                    _ => {}
                }
                (stage, began) = (pilot.stage, time);
            }
            if stage == Done {
                break;
            }
        }
        assert_eq!(stage, Done, "stuck {:.1} m from the lander", p.eye().position.distance(p.lander().0));
        println!("highest step or jump {highest:.1} m, sharpest turn {turned:.2} rad/s");
        for (stage, time) in took {
            if matches!(stage, Cross | ComeHome) {
                assert!((120.0..240.0).contains(&time), "{stage:?} took {time} s");
            }
        }
        assert!(leaps.contains(&highest), "{highest}");
        assert!(turned < 1.5, "the view turned at {turned} rad/s");
    }
}
