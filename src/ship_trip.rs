//! The scripted trip to the ship: up from the jungle, round the dark side of the ship and in through its open bay, then
//! on foot to the window. A stand-in player flies it by hand through the real controls, with no course set.

use glam::{DQuat, DVec2, DVec3, dvec2, dvec3};

use crate::body::{Bodies, Ground};
use crate::flight::{Player, SHIP, World};
use crate::input::Controls;
use crate::pilot::face;
use crate::ship::design::{PAD, WAY};
use crate::trip::{Script, Sun};
use crate::view::View;

pub const SHOTS: [&str; 5] = ["shipfar", "shipnear", "bay", "corridor", "window"];

const TICK: f64 = 1.0 / 60.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Wait,
    LiftOff,
    /// Up through the clouds and out, looking for the ship.
    Climb,
    /// By hand from one place beside the ship to the next, see `LEGS`.
    Fly(usize),
    SetDown,
    LookAround,
    StepOut,
    /// From one place on the way to the window to the next.
    Walk(usize),
    Stand,
    Done,
}

struct Leg {
    /// Where to, on the ship's own axes, and what to watch on the way.
    to: DVec3,
    watch: DVec3,
    /// How far the stick is pushed.
    push: f64,
    /// Close enough to go on.
    near: f64,
}

const fn leg(to: DVec3, watch: DVec3, push: f64, near: f64) -> Leg {
    Leg { to, watch, push, near }
}

/// The ship's far side lies in the dark with the planet's bright edge behind it. Then over the deck, between the towers,
/// and round to the lit side.
const LEGS: [Leg; 8] = [
    leg(dvec3(-15_000.0, 9_000.0, 12_000.0), dvec3(0.0, 60.0, 0.0), 1.0, 2_500.0),
    leg(dvec3(-5_200.0, 2_300.0, 4_200.0), dvec3(0.0, 60.0, 0.0), 0.8, 700.0),
    leg(dvec3(-560.0, 235.0, 640.0), dvec3(0.0, 90.0, 60.0), 0.9, 130.0),
    leg(dvec3(40.0, 190.0, 215.0), dvec3(60.0, 70.0, -430.0), 0.75, 60.0),
    leg(dvec3(270.0, 95.0, 60.0), dvec3(50.0, 20.0, -90.0), 0.7, 45.0),
    leg(dvec3(230.0, 14.0, 0.0), dvec3(0.0, 9.0, 0.0), 0.7, 25.0),
    leg(dvec3(72.0, 6.5, 0.0), dvec3(0.0, 7.0, -3.0), 0.7, 8.0),
    leg(dvec3(PAD[0], 4.0, PAD[1]), dvec3(-6.0, 6.0, -9.0), 0.6, 1.2),
];

pub struct ShipPilot {
    pub stage: Stage,
    /// Seconds in this stage.
    time: f64,
    /// How fast the head turns right now, so it starts and stops softly.
    pan: DVec2,
}

impl Default for ShipPilot {
    fn default() -> Self {
        Self { stage: Stage::Wait, time: 0.0, pan: DVec2::ZERO }
    }
}

impl ShipPilot {
    pub fn controls(&mut self, p: &Player, bodies: &Bodies, dt: f64) -> Controls {
        use Stage::*;
        let t = self.time;
        self.time += dt;
        let idle = Controls::default();
        let berth = &bodies.ship.berth;
        let eye = p.eye().position;
        let here = berth.inside(eye);
        let to = |place: DVec3| (berth.outside(place) - eye).normalize();
        let level = |x: f64, z: f64, y: f64| dvec3(x, y, z);
        // The landmark, seen through the window: the place the trip came from.
        let home = berth.inside(berth.coast);
        let gaze = match self.stage {
            Wait | LiftOff if t < 3.0 => None,
            LiftOff | Climb => Some(to(DVec3::ZERO)),
            Fly(i) => Some(to(LEGS[i].watch)),
            // The door to the way on, ahead and to the left.
            SetDown | LookAround | StepOut => Some(to(dvec3(45.3, 2.4, -30.0))),
            Walk(i) => {
                let [x, z] = WAY[i];
                // Looking further ahead than the next step keeps the head still.
                let [x2, z2] = WAY[(i + 1).min(WAY.len() - 1)];
                let share = (1.0 - (here - dvec3(x, 0.0, z)).with_y(0.0).length() / 5.0).clamp(0.0, 1.0) * 0.8;
                let next = if i + 1 == WAY.len() { home } else { level(x2, z2, 1.55) };
                Some(to(level(x, z, 1.55)).lerp(to(next), share).normalize())
            }
            Stand => Some(to(home)),
            _ => None,
        };
        let quick = if matches!(self.stage, Fly(_)) { 1.1 } else { 0.8 };
        let wanted = gaze.map_or(DVec2::ZERO, |g| (face(p, g) * 1.6).clamp_length_max(quick));
        self.pan += (wanted - self.pan) * (1.0 - (-dt / 0.45).exp());
        let look = self.pan * dt;
        // The stick that moves the lander along a line, whichever way it looks.
        let stick = |way: DVec3, push: f64| {
            let right = p.look().cross(p.top()).normalize();
            let way = way.normalize() * push;
            Controls { travel: dvec2(way.dot(right), way.dot(p.look())), climb: way.dot(p.top()), ..idle }
        };
        let (done, controls) = match self.stage {
            Wait => (t > 3.0, idle),
            LiftOff => (t > 6.0, Controls { climb: if t > 0.4 { 1.0 } else { 0.0 }, ..idle }),
            Climb => {
                // Steep at first, then more and more towards the first place beside the ship.
                let height = bodies.planet.altitude(eye);
                let lean = (height / 150_000.0).clamp(0.15, 1.0);
                let way = to(LEGS[0].to) * lean + p.up() * (1.0 - lean);
                (p.body() == SHIP || eye.distance(berth.position) < 60_000.0, stick(way, 1.0))
            }
            Fly(i) => {
                let l = &LEGS[i];
                let gap = berth.outside(l.to) - p.lander().0;
                // Ease off over the last metres, so nothing is overshot.
                let push = l.push * (gap.length() / (l.near * 2.5)).clamp(0.25, 1.0);
                (gap.length() < l.near, stick(gap, push))
            }
            SetDown => (p.parked(), Controls { climb: -0.8, ..idle }),
            LookAround => (t > 3.0, idle),
            StepOut => (p.walking(), Controls { act: t < 0.2, ..idle }),
            Walk(i) => {
                let [x, z] = WAY[i];
                let gap = dvec3(x, here.y, z) - here;
                let last = i + 1 == WAY.len();
                let way = berth.rotation * gap.normalize_or(DVec3::X);
                let ahead = p.look().reject_from(p.up()).normalize();
                let push = if last { (gap.length() / 1.5).clamp(0.25, 0.85) } else { 0.85 };
                let travel = dvec2(way.dot(ahead.cross(p.up())), way.dot(ahead)) * push;
                (gap.length() < if last { 0.35 } else { 1.1 }, if t > 0.8 || i > 0 { Controls { travel, ..idle } } else { idle })
            }
            Stand => (t > 14.0, idle),
            Done => (false, idle),
        };
        if done {
            self.time = 0.0;
            self.stage = match self.stage {
                Wait => LiftOff,
                LiftOff => Climb,
                Climb => Fly(0),
                Fly(i) if i + 1 < LEGS.len() => Fly(i + 1),
                Fly(_) => SetDown,
                SetDown => LookAround,
                LookAround => StepOut,
                StepOut => Walk(0),
                Walk(i) if i + 1 < WAY.len() => Walk(i + 1),
                Walk(_) => Stand,
                Stand | Done => Done,
            };
        }
        Controls { look, ..controls }
    }
}

struct Moment {
    eye: DVec3,
    rotation: DQuat,
    fov_y: f64,
    lander: (DVec3, DQuat),
    stage: Stage,
    on_foot: bool,
}

pub struct ShipTrip {
    bodies: Bodies,
    sun: Sun,
    moments: Vec<Moment>,
}

impl ShipTrip {
    pub fn new(bodies: Bodies) -> Self {
        let world = World::of(&bodies);
        let mut player = Player::at_rest(&bodies.planet);
        let mut pilot = ShipPilot::default();
        let mut moments = Vec::new();
        while pilot.stage != Stage::Done && moments.len() < 60 * 600 {
            let controls = pilot.controls(&player, &bodies, TICK);
            player.step(&world, &controls, TICK);
            let eye = player.eye();
            moments.push(Moment {
                eye: eye.position,
                rotation: eye.rotation,
                fov_y: eye.fov_y,
                lander: player.lander(),
                stage: pilot.stage,
                on_foot: player.walking(),
            });
        }
        let sun = Sun::new(&bodies.planet);
        Self { bodies, sun, moments }
    }

    fn at(&self, time: f64) -> &Moment {
        &self.moments[((time / TICK) as usize).min(self.moments.len() - 1)]
    }
}

impl Script for ShipTrip {
    fn duration(&self) -> f64 {
        (self.moments.len() - 1) as f64 * TICK
    }

    fn shot_time(&self, name: &str) -> Option<f64> {
        let ship = &self.bodies.ship;
        let place = |m: &Moment| ship.berth.inside(m.eye);
        let first = |test: &dyn Fn(&Moment) -> bool| self.moments.iter().position(test).map(|i| i as f64 * TICK);
        match name {
            "shipfar" => first(&|m| m.stage == Stage::Fly(2)),
            "shipnear" => first(&|m| m.stage == Stage::Fly(3)),
            "bay" => first(&|m| m.stage == Stage::Fly(6) && place(m).x < 112.0),
            "corridor" => first(&|m| m.on_foot && place(m).z < -35.0),
            "window" => first(&|m| m.stage == Stage::Stand).map(|t| t + 6.0),
            _ => None,
        }
    }

    fn view(&self, time: f64) -> View {
        let time = time.clamp(0.0, self.duration());
        let i = ((time / TICK) as usize).min(self.moments.len() - 2);
        let (a, b, t) = (&self.moments[i], &self.moments[i + 1], time / TICK - i as f64);
        View {
            eye: a.eye.lerp(b.eye, t),
            rotation: a.rotation.slerp(b.rotation, t),
            fov_y: (a.fov_y + (b.fov_y - a.fov_y) * t) as f32,
            sun_dir: self.sun.at(time).as_vec3(),
            time,
        }
    }

    fn lander(&self, time: f64) -> Option<(DVec3, DQuat)> {
        Some(self.at(time).lander)
    }

    fn chapter(&self, time: f64) -> &'static str {
        match self.at(time).stage {
            Stage::Wait | Stage::LiftOff | Stage::Climb => "leaving",
            Stage::Fly(0..=4) => "round the ship",
            Stage::Fly(_) | Stage::SetDown | Stage::LookAround => "in the bay",
            _ => "on board",
        }
    }

    fn clearance(&self, eye: DVec3) -> f64 {
        let (body, dir, ground) = self.ground(eye);
        if body == SHIP { self.bodies.ship.distance(eye) } else { self.bodies.list()[body].altitude(eye) - self.bodies.list()[body].height(dir, 0.0).max(ground) }
    }

    fn ground(&self, eye: DVec3) -> (usize, DVec3, f64) {
        let list = self.bodies.list();
        let body = (0..list.len()).min_by(|a, b| list[*a].away(eye).total_cmp(&list[*b].away(eye))).unwrap();
        let dir = list[body].up(eye);
        (body, dir, list[body].height(dir, 0.0))
    }

    /// Metres to the ship.
    fn distance(&self, eye: DVec3) -> f64 {
        self.bodies.ship.distance(eye)
    }

    fn on_foot(&self, time: f64) -> bool {
        self.at(time).on_foot
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flight::{Aim, test_bodies};

    /// From the jungle to the window, by hand: into the bay, down on the pad, and on foot through both doors.
    #[test]
    fn flies_in_lands_and_walks_to_the_window() {
        const DT: f64 = 1.0 / 30.0;
        let bodies = test_bodies();
        let world = World::of(bodies);
        let mut p = Player::at_rest(&bodies.planet);
        let mut pilot = ShipPilot::default();
        let (mut stage, mut began, mut seen, mut turned) = (Stage::Wait, 0.0, p.eye(), 0.0_f64);
        for i in 0..(600.0 / DT) as usize {
            let time = i as f64 * DT;
            let controls = pilot.controls(&p, bodies, DT);
            p.step(&world, &controls, DT);
            let eye = p.eye();
            let place = bodies.ship.berth.inside(eye.position);
            turned = turned.max(eye.rotation.angle_between(seen.rotation) / DT);
            seen = eye;
            assert!(!p.on_course(), "this trip is flown by hand");
            if p.body() == SHIP {
                assert!(bodies.ship.distance(eye.position) > 0.2, "{place:.1} is inside something, {stage:?}");
            }
            if p.walking() {
                assert!((1.4..1.9).contains(&place.y), "eye {:.2} m over the deck at {place:.1}", place.y);
            }
            if pilot.stage != stage {
                println!("{stage:?} took {:.1} s, now at {place:.1}", time - began);
                (stage, began) = (pilot.stage, time);
            }
            if stage == Stage::Done {
                break;
            }
            assert!(time - began < 150.0, "stuck in {stage:?} at {place:.1}");
        }
        assert_eq!(stage, Stage::Done);
        let place = bodies.ship.berth.inside(p.eye().position);
        assert!(place.distance(dvec3(WAY[4][0], place.y, WAY[4][1])) < 0.6, "ended at {place:.1}");
        println!("sharpest turn {turned:.2} rad/s");
        assert!(turned < 1.6, "the view turned at {turned} rad/s");
        // Leaning on the glass and on the walls changes nothing.
        for (x, y) in [(0.0, 1.0), (1.0, 1.0), (-1.0, 1.0), (0.0, -1.0)] {
            for _ in 0..400 {
                p.step(&world, &Controls { travel: dvec2(x, y), fast: true, ..Default::default() }, DT);
                let place = bodies.ship.berth.inside(p.eye().position);
                assert!((1.2..2.3).contains(&place.y) && place.x < 62.0, "got out to {place:.1}");
            }
        }
    }

    /// Found and chosen the way the moon is: from above the landing, look at its light, hold the button and be taken there.
    #[test]
    fn a_held_button_flies_to_the_gate() {
        const DT: f64 = 1.0 / 30.0;
        let bodies = test_bodies();
        let world = World::of(bodies);
        for start in [Player::at_rest(&bodies.planet), Player::in_orbit(&bodies.planet)] {
            let mut p = start;
            for _ in 0..150 {
                p.step(&world, &Controls { climb: 1.0, ..Default::default() }, DT);
            }
            let berth = &bodies.ship.berth;
            let mut set = false;
            let mut time = 0.0;
            while !set || p.on_course() {
                let way = (berth.position - p.eye().position).normalize();
                let look = if set { DVec2::ZERO } else { face(&p, way).clamp_length_max(0.05) };
                let act = matches!(p.aim(), Some(Aim::Across { to: SHIP, .. }));
                p.step(&world, &Controls { look, act, ..Default::default() }, DT);
                set |= p.on_course();
                time += DT;
                assert!(bodies.ship.distance(p.eye().position) > 1.0, "into the hull after {time:.0} s");
                assert!(time < 240.0, "not there yet: {:.0}, set {set}", berth.inside(p.eye().position));
            }
            let gap = berth.inside(p.lander().0).distance(bodies.ship.gate);
            println!("{time:.0} s to the gate, {gap:.0} m from it");
            assert!(gap < 80.0, "stopped {gap:.0} m from the gate");
        }
    }

    /// Straight at the ship from every side with the stick held down: slowed, stopped and never inside.
    #[test]
    fn nobody_flies_through_the_hull() {
        let bodies = test_bodies();
        let world = World::of(bodies);
        for (from, to) in [
            (dvec3(-40_000.0, 3_000.0, 500.0), dvec3(0.0, 0.0, 100.0)),
            (dvec3(30_000.0, 30_000.0, 0.0), dvec3(0.0, 0.0, -120.0)),
            (dvec3(9_000.0, -20_000.0, 20_000.0), dvec3(0.0, -20.0, 100.0)),
        ] {
            let mut p = Player::flying(bodies, bodies.ship.berth.outside(from), bodies.ship.berth.rotation * (to - from).normalize());
            let mut nearest = f64::MAX;
            for _ in 0..3_000 {
                // Level flight bends with the planet, so keep aiming, as a player does, and keep pushing at the wall.
                let way = (bodies.ship.berth.outside(to) - p.eye().position).normalize();
                let look = face(&p, way).clamp_length_max(0.03);
                p.step(&world, &Controls { travel: dvec2(0.0, 1.0), look, fast: true, ..Default::default() }, 1.0 / 30.0);
                let gap = bodies.ship.distance(p.eye().position);
                nearest = nearest.min(gap);
                assert!(gap > 0.5, "{gap} m from the hull at {:.1}", bodies.ship.berth.inside(p.eye().position));
            }
            println!("from {from}: down to {nearest:.2} m");
            assert!(nearest < 6.0, "never touched the hull: {nearest}");
        }
    }
}
