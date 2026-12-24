//! The scripted trip to the ship: up from the jungle, round the dark side of the ship and in through its open bay, then
//! on foot to the window. A stand-in player flies it by hand through the real controls, with no course set.
//!
//! And the trip with the ship: by the car to the helm, a look at one of the globes there, and over to another world.

use glam::{DQuat, DVec2, DVec3, dvec2, dvec3};

use crate::body::{Bodies, Ground};
use crate::flight::{EMBER, Player, SHIP, World};
use crate::input::Controls;
use crate::pilot::face;
use crate::ship::design::{BACK, GLOBES, HELM_FLOOR, OUT, PAD, WAY};
use crate::ship::{lift, voyage};
use crate::sound::Stance;
use crate::trip::{Script, Sun};
use crate::view::View;

pub const SHOTS: [&str; 8] = ["shipfar", "shipnear", "bay", "corridor", "window", "lift", "cable", "platform"];
pub const HELM_SHOTS: [&str; 7] = ["car", "helm", "globes", "castoff", "halfway", "arriving", "arrived"];

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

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
    /// From the window to the lift.
    Back(usize),
    Ride,
    /// Over the platform at the top.
    Out(usize),
    Overlook,
    /// From the bay to the car in the hall, and with it to the helm.
    ToCar(usize),
    Drive,
    /// From the car to the table, and to the wheel once a world is chosen.
    ToTable(usize),
    Choose,
    ToWheel(usize),
    Steer,
    /// To the window in the back wall, to see home grow small behind the ship, and to the wheel again.
    ToStern(usize),
    Astern,
    ToBow(usize),
    Watch,
    /// To the windows on the side of the new world.
    ToSide(usize),
    Arrive,
    Done,
}

/// On the way with the ship: x and z.
const TO_CAR: [[f64; 2]; 3] = [[45.3, -33.0], [45.3, -50.4], [48.9, -50.6]];
const TO_TABLE: [[f64; 2]; 3] = [[9.6, -892.0], [5.8, -897.0], [1.6, -902.1]];
const TO_WHEEL: [[f64; 2]; 3] = [[2.1, -904.6], [1.2, -907.6], [-1.5, -911.0]];
const TO_STERN: [[f64; 2]; 3] = [[2.4, -906.0], [4.6, -899.0], [4.4, -891.3]];
const TO_BOW: [[f64; 2]; 3] = [[4.6, -899.0], [2.4, -906.0], [-1.5, -911.0]];
const TO_SIDE: [[f64; 2]; 2] = [[5.6, -910.4], [8.4, -906.8]];
/// Where it goes.
const BOUND: usize = EMBER;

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
        let eye = p.own_eye().position;
        let here = berth.inside(eye);
        let to = |place: DVec3| (berth.outside(place) - eye).normalize();
        let level = |x: f64, z: f64, y: f64| dvec3(x, y, z);
        let floor = if here.y > 60.0 { HELM_FLOOR as f64 } else { 0.0 };
        // Along a way on foot, looking further ahead than the next step, and at last at `end`.
        let ahead = |way: &[[f64; 2]], i: usize, end: DVec3| {
            let [x, z] = way[i];
            let share = (1.0 - (here - dvec3(x, 0.0, z)).with_y(0.0).length() / 5.0).clamp(0.0, 1.0) * 0.8;
            let next = way.get(i + 1).map_or(end, |[x, z]| level(*x, *z, floor + 1.55));
            Some(to(level(x, z, floor + 1.55)).lerp(to(next), share).normalize())
        };
        let globe = GLOBES[BOUND].0.as_dvec3();
        // Over the middle of that world, as it is seen from aboard right now.
        let limb = || {
            let world = &bodies.list()[BOUND];
            let middle = p.ship().now.map_or(world.center(), |now| berth.outside(now.inside(world.center()))) - eye;
            let high = (world.radius() / middle.length()).min(1.0).asin() * 0.7;
            let (way, side) = (middle.normalize(), middle.cross(p.top()).normalize());
            DQuat::from_axis_angle(side, high) * way
        };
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
            Back(i) => {
                let [x, z] = BACK[i];
                let [x2, z2] = BACK[(i + 1).min(BACK.len() - 1)];
                let share = (1.0 - (here - dvec3(x, 0.0, z)).with_y(0.0).length() / 5.0).clamp(0.0, 1.0) * 0.8;
                // Into the cabin, and round to look out of its door.
                let next = if i + 1 == BACK.len() { level(60.0, z, 1.7) } else { level(x2, z2, 1.55) };
                Some(to(level(x, z, 1.55)).lerp(to(next), share).normalize())
            }
            // Out of the door in the shaft, then back over the ship as it falls away.
            Ride if here.y < 49.0 => Some(berth.rotation * dvec3(0.42, 0.72, 0.55).normalize()),
            Ride => Some(to(dvec3(30.0, 30.0, 40.0 + 120.0 * smooth((here.y - 49.0) / 60.0)))),
            Out(_) | Overlook => Some(to(dvec3(6.0, 66.0, 90.0))),
            ToCar(i) => ahead(&TO_CAR, i, dvec3(30.0, 1.7, -50.6)),
            // Up the shaft, down at the planet, up at the tower as it comes past and back at it, then to the helm.
            Drive if here.y < 30.0 => Some(berth.rotation * dvec3(0.60, 0.55, -0.58).normalize()),
            Drive if here.z > -210.0 => Some(berth.rotation * dvec3(0.66, -0.20, -0.72).normalize()),
            Drive if here.z > -425.0 => Some(to(dvec3(27.0, 165.0, -432.0))),
            Drive if here.z > -640.0 => Some(berth.rotation * dvec3(0.80, 0.16, 0.58).normalize()),
            Drive if here.z > -872.0 => Some(to(dvec3(10.0, 87.0, -905.0))),
            Drive => Some(to(dvec3(4.0, 87.0, -896.0))),
            ToTable(i) => ahead(&TO_TABLE, i, globe),
            Choose => Some(to(globe)),
            ToWheel(i) => ahead(&TO_WHEEL, i, dvec3(0.0, 86.5, -960.0)),
            // At the wheel while the bow swings round, then up to what grows ahead of it.
            Steer | Watch => Some(to(dvec3(5.0, 87.5, -960.0))),
            ToStern(i) => ahead(&TO_STERN, i, dvec3(0.0, 98.0, -430.0)),
            Astern => Some(to(dvec3(0.0, 104.0, -430.0))),
            ToBow(i) => ahead(&TO_BOW, i, dvec3(5.0, 87.5, -960.0)),
            // The other world, as it goes from the bow round to the side. Then its landmark.
            ToSide(_) => Some(limb()),
            Arrive => Some(limb().lerp(to(home), smooth((p.sailing_for() - 58.0) / 8.0).max(if p.sailing() { 0.0 } else { 1.0 })).normalize()),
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
        // On foot to a place, slower at the end of the way: how far still, and the stick for it.
        let towards = |x: f64, z: f64, pace: f64, last: bool| {
            let gap = dvec3(x, here.y, z) - here;
            let way = berth.rotation * gap.normalize_or(DVec3::X);
            let ahead = p.look().reject_from(p.up()).normalize();
            let push = if last { (gap.length() / 1.5).clamp(0.25, pace) } else { pace };
            (gap.length(), dvec2(way.dot(ahead.cross(p.up())), way.dot(ahead)) * push)
        };
        let walk = |way: &[[f64; 2]], i: usize| {
            let last = i + 1 == way.len();
            let (gap, travel) = towards(way[i][0], way[i][1], 0.8, last);
            (gap < if last { 0.3 } else { 0.9 }, if t > 0.8 || i > 0 { Controls { travel, ..idle } } else { idle })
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
                let gap = berth.outside(l.to) - p.own_lander().0;
                // Ease off over the last metres, so nothing is overshot.
                let push = l.push * (gap.length() / (l.near * 2.5)).clamp(0.25, 1.0);
                (gap.length() < l.near, stick(gap, push))
            }
            SetDown => (p.parked(), Controls { climb: -0.8, ..idle }),
            LookAround => (t > 3.0, idle),
            StepOut => (p.walking(), Controls { act: t < 0.2, ..idle }),
            Walk(i) => {
                let [x, z] = WAY[i];
                let last = i + 1 == WAY.len();
                let (gap, travel) = towards(x, z, 0.85, last);
                (gap < if last { 0.35 } else { 1.1 }, if t > 0.8 || i > 0 { Controls { travel, ..idle } } else { idle })
            }
            Stand => (t > 14.0, idle),
            Back(i) => {
                let [x, z] = BACK[i];
                let last = i + 1 == BACK.len();
                let (gap, travel) = towards(x, z, 0.85, last);
                (gap < if last { 0.3 } else { 1.1 }, if t > 0.8 || i > 0 { Controls { travel, ..idle } } else { idle })
            }
            Ride => (t > 4.0 && !p.riding(), Controls { act: (2.4..2.6).contains(&t), ..idle }),
            Out(i) => {
                let top = lift::HOMES[0].as_dvec3() + lift::offset(0, f64::MAX);
                let last = i + 1 == OUT.len();
                let (gap, travel) = towards(top.x + OUT[i][0], top.z + OUT[i][1], 0.7, last);
                (gap < if last { 0.35 } else { 1.0 }, if t > 0.8 || i > 0 { Controls { travel, ..idle } } else { idle })
            }
            Overlook => (t > 16.0, idle),
            ToCar(i) => walk(&TO_CAR, i),
            Drive => (t > 4.0 && !p.riding(), Controls { act: (2.0..2.2).contains(&t), ..idle }),
            ToTable(i) => walk(&TO_TABLE, i),
            // The button is held until the ship is on its way.
            Choose => (p.sailing(), Controls { act: t > 2.5, ..idle }),
            ToWheel(i) => walk(&TO_WHEEL, i),
            // The bow swings round. Then a look back, and to the wheel again before the other world is large.
            Steer => (p.sailing_for() > 11.0, idle),
            ToStern(i) => walk(&TO_STERN, i),
            Astern => (p.sailing_for() > 28.0, idle),
            ToBow(i) => walk(&TO_BOW, i),
            Watch => (p.sailing_for() > 50.0, idle),
            ToSide(i) => walk(&TO_SIDE, i),
            Arrive => (!p.sailing() && t > 16.0, idle),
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
                Stand => Back(0),
                Back(i) if i + 1 < BACK.len() => Back(i + 1),
                Back(_) => Ride,
                Ride => Out(0),
                Out(i) if i + 1 < OUT.len() => Out(i + 1),
                Out(_) => Overlook,
                ToCar(i) if i + 1 < TO_CAR.len() => ToCar(i + 1),
                ToCar(_) => Drive,
                Drive => ToTable(0),
                ToTable(i) if i + 1 < TO_TABLE.len() => ToTable(i + 1),
                ToTable(_) => Choose,
                Choose => ToWheel(0),
                ToWheel(i) if i + 1 < TO_WHEEL.len() => ToWheel(i + 1),
                ToWheel(_) => Steer,
                Steer => ToStern(0),
                ToStern(i) if i + 1 < TO_STERN.len() => ToStern(i + 1),
                ToStern(_) => Astern,
                Astern => ToBow(0),
                ToBow(i) if i + 1 < TO_BOW.len() => ToBow(i + 1),
                ToBow(_) => Watch,
                Watch => ToSide(0),
                ToSide(i) if i + 1 < TO_SIDE.len() => ToSide(i + 1),
                ToSide(_) => Arrive,
                Overlook | Arrive | Done => Done,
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
    ship: crate::ship::State,
    stage: Stage,
    on_foot: bool,
    stance: Stance,
}

pub struct ShipTrip {
    bodies: Bodies,
    sun: Sun,
    moments: Vec<Moment>,
    sails: bool,
}

impl ShipTrip {
    pub fn new(bodies: Bodies) -> Self {
        let player = Player::at_rest(&bodies.planet);
        Self::record(bodies, player, ShipPilot::default())
    }

    /// From the bay to the helm, and with the whole ship to another world.
    pub fn helm(bodies: Bodies) -> Self {
        let (ship, world) = (&bodies.ship, World::of(&bodies));
        let mut player = Player::flying(&bodies, ship.berth.outside(ship.gate), ship.berth.rotation * DVec3::NEG_X);
        let mut pilot = ShipPilot { stage: Stage::Fly(5), ..Default::default() };
        while pilot.stage != Stage::Walk(1) {
            let controls = pilot.controls(&player, &bodies, TICK);
            player.step(&world, &controls, TICK);
        }
        Self::record(bodies, player, ShipPilot { stage: Stage::ToCar(0), ..Default::default() })
    }

    fn record(bodies: Bodies, mut player: Player, mut pilot: ShipPilot) -> Self {
        let world = World::of(&bodies);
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
                ship: player.ship(),
                stage: pilot.stage,
                on_foot: player.walking(),
                stance: player.stance(),
            });
        }
        let sun = Sun::new(&bodies.planet);
        let sails = moments.iter().any(|m| m.ship.now.is_some());
        Self { bodies, sun, moments, sails }
    }

    fn at(&self, time: f64) -> &Moment {
        &self.moments[((time / TICK) as usize).min(self.moments.len() - 1)]
    }

    /// A place of the eye as it counts aboard, wherever the ship was then.
    fn aboard(&self, eye: DVec3) -> DVec3 {
        if !self.sails {
            return eye;
        }
        let then = self.moments.iter().min_by(|a, b| a.eye.distance_squared(eye).total_cmp(&b.eye.distance_squared(eye))).unwrap();
        then.ship.now.map_or(eye, |now| self.bodies.ship.berth.outside(now.inside(eye)))
    }
}

impl Script for ShipTrip {
    fn duration(&self) -> f64 {
        (self.moments.len() - 1) as f64 * TICK
    }

    fn shot_time(&self, name: &str) -> Option<f64> {
        let ship = &self.bodies.ship;
        let place = |m: &Moment| m.ship.now.as_ref().unwrap_or(&ship.berth).inside(m.eye);
        let first = |test: &dyn Fn(&Moment) -> bool| self.moments.iter().position(test).map(|i| i as f64 * TICK);
        // Seconds after the ship set off.
        let sailing = |t: f64| first(&|m| m.ship.from != m.ship.to).map(|s| s + t);
        match name {
            "shipfar" => first(&|m| m.stage == Stage::Fly(2)),
            "shipnear" => first(&|m| m.stage == Stage::Fly(3)),
            "bay" => first(&|m| m.stage == Stage::Fly(6) && place(m).x < 112.0),
            "corridor" => first(&|m| m.on_foot && place(m).z < -35.0),
            "lift" => first(&|m| m.stage == Stage::Ride && place(m).y > 14.0),
            "cable" => first(&|m| m.stage == Stage::Ride && place(m).z < -190.0),
            "platform" => first(&|m| m.stage == Stage::Overlook).map(|t| t + 7.0),
            "car" => first(&|m| m.stage == Stage::Drive && place(m).z < -300.0),
            "helm" => first(&|m| m.stage == Stage::ToTable(1)),
            "globes" => first(&|m| m.stage == Stage::Choose).map(|t| t + 2.4),
            "castoff" => sailing(9.0),
            "halfway" => sailing(voyage::MIDDLE - 2.0),
            "arriving" => sailing(49.0),
            "arrived" => first(&|m| m.stage == Stage::Arrive).map(|t| t + 14.0),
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

    fn ship(&self, time: f64) -> crate::ship::State {
        let i = ((time.max(0.0) / TICK) as usize).min(self.moments.len() - 2);
        self.moments[i].ship.lerp(&self.moments[i + 1].ship, (time / TICK - i as f64).clamp(0.0, 1.0))
    }

    fn chapter(&self, time: f64) -> &'static str {
        match self.at(time).stage {
            Stage::Wait | Stage::LiftOff | Stage::Climb => "leaving",
            Stage::Fly(0..=4) => "round the ship",
            Stage::Fly(_) | Stage::SetDown | Stage::LookAround => "in the bay",
            Stage::Ride | Stage::Out(_) | Stage::Overlook => "up the cable",
            Stage::Drive => "along the bridge",
            Stage::ToTable(_) | Stage::Choose | Stage::ToWheel(_) => "at the helm",
            Stage::Steer | Stage::ToStern(_) | Stage::Astern | Stage::ToBow(_) | Stage::Watch | Stage::ToSide(_) | Stage::Arrive => "under way",
            _ => "on board",
        }
    }

    fn clearance(&self, eye: DVec3) -> f64 {
        let (body, dir, ground) = self.ground(eye);
        let eye = self.aboard(eye);
        if body == SHIP { self.bodies.ship.distance(eye) } else { self.bodies.list()[body].altitude(eye) - self.bodies.list()[body].height(dir, 0.0).max(ground) }
    }

    fn ground(&self, eye: DVec3) -> (usize, DVec3, f64) {
        let (list, eye) = (self.bodies.list(), self.aboard(eye));
        let body = (0..list.len()).min_by(|a, b| list[*a].away(eye).total_cmp(&list[*b].away(eye))).unwrap();
        let dir = list[body].up(eye);
        (body, dir, list[body].height(dir, 0.0))
    }

    /// Metres to the ship.
    fn distance(&self, eye: DVec3) -> f64 {
        self.bodies.ship.distance(self.aboard(eye))
    }

    fn on_foot(&self, time: f64) -> bool {
        self.at(time).on_foot
    }

    fn stance(&self, time: f64) -> Stance {
        self.at(time).stance
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::places::Place;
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
            if stage == Stage::Back(0) {
                break;
            }
            assert!(time - began < 150.0, "stuck in {stage:?} at {place:.1}");
        }
        assert_eq!(stage, Stage::Back(0));
        let place = bodies.ship.berth.inside(p.eye().position);
        assert!(place.distance(dvec3(WAY[4][0], place.y, WAY[4][1])) < 0.6, "ended at {place:.1}");
        println!("whole trip {:.0} s", ShipTrip::new(bodies.clone()).duration());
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

    const DT: f64 = 1.0 / 30.0;

    /// Hold the button, looking where `find` says, until the player is on the way to the ship or to a place on the ground.
    fn choose(p: &mut Player, world: &World, ship: bool, find: impl Fn(&Player) -> DVec3) {
        for _ in 0..900 {
            let look = face(p, find(p)).clamp_length_max(0.05);
            let there = look.length() < 1e-3;
            let act = match p.aim() {
                Some(Aim::Across { to: SHIP, .. }) => ship || there,
                Some(Aim::Place(_)) => !ship || there,
                _ => false,
            };
            p.step(world, &Controls { look, act, ..Default::default() }, DT);
            if p.on_course() {
                p.step(world, &Controls::default(), DT);
                return;
            }
        }
        panic!("nothing to choose there");
    }

    /// Let the stand-in player carry on from a stage until `until` says so.
    fn carry_on(p: &mut Player, world: &World, stage: Stage, until: impl Fn(&ShipPilot) -> bool) {
        let mut pilot = ShipPilot { stage, ..Default::default() };
        for _ in 0..(240.0 / DT) as usize {
            let c = pilot.controls(p, world.bodies, DT);
            p.step(world, &c, DT);
            if until(&pilot) {
                return;
            }
        }
        panic!("stuck in {:?} at {:.1}", pilot.stage, world.bodies.ship.berth.inside(p.own_eye().position));
    }

    /// Whoever is on foot aboard stands on a deck, outside of every wall.
    fn aboard(p: &Player, bodies: &Bodies) {
        let place = bodies.ship.berth.inside(p.own_eye().position);
        if p.riding() {
            // Within the cabin, wherever that is.
            let own = place - lift::HOMES[p.line()].as_dvec3() - lift::offset(p.line(), p.lift());
            assert!(own.x.abs() < 1.2 && own.z.abs() < 1.2 && (0.9..2.4).contains(&own.y), "out of the lift: {own:.2}");
            return;
        }
        let deck = if p.lift() > 0.0 { lift::offset(p.line(), p.lift()).y } else { 0.0 };
        assert!((0.9..3.2).contains(&(place.y - deck)), "eye {:.2} m over the deck at {place:.1}", place.y - deck);
        let feet = p.own_eye().position - bodies.ship.roof() * (place.y - deck);
        assert!(bodies.ship.floor_under(feet) > -1.0, "no deck at {place:.1}");
    }

    #[test]
    fn boards_from_every_side() {
        let bodies = test_bodies();
        let world = World::of(bodies);
        let berth = &bodies.ship.berth;
        for x in [-1.0, 0.0, 1.0] {
            for y in [-1.0, 0.0, 1.0] {
                for z in [-1.0, 0.0, 1.0] {
                    let side = dvec3(x, y, z);
                    if side == DVec3::ZERO {
                        continue;
                    }
                    let from = berth.outside(side.normalize() * 40_000.0);
                    let mut p = Player::flying(bodies, from, (berth.position - from).normalize());
                    choose(&mut p, &world, true, |p| (berth.position - p.eye().position).normalize());
                    let mut time = 0.0;
                    while p.on_course() {
                        p.step(&world, &Controls::default(), DT);
                        time += DT;
                        let place = berth.inside(p.lander().0);
                        assert!(time < 200.0, "from {side}: stuck at {place:.0}");
                    }
                    let gap = berth.inside(p.lander().0).distance(bodies.ship.gate);
                    println!("from {side}: {time:.0} s to the gate, {gap:.0} m from it");
                    assert!(gap < 80.0, "from {side}: taken somewhere else");
                    carry_on(&mut p, &world, Stage::Fly(5), |pilot| matches!(pilot.stage, Stage::Walk(1)));
                    aboard(&p, bodies);
                }
            }
        }
    }

    /// Out of the bay again, away from the ship, and down beside the landmark.
    #[test]
    fn leaves_the_bay_and_lands_at_home() {
        let bodies = test_bodies();
        let world = World::of(bodies);
        let berth = &bodies.ship.berth;
        let mut p = Player::flying(bodies, berth.outside(bodies.ship.gate), berth.rotation * DVec3::NEG_X);
        carry_on(&mut p, &world, Stage::Fly(5), |pilot| matches!(pilot.stage, Stage::Walk(1)));
        // Back to the lander, in, up, and out backwards, looking into the bay all the while.
        for _ in 0..1_800 {
            if p.near_lander() {
                break;
            }
            let look = face(&p, (p.lander().0 - p.eye().position).normalize()).with_y(0.0).clamp_length_max(0.08);
            p.step(&world, &Controls { look, travel: dvec2(0.0, 1.0), ..Default::default() }, DT);
        }
        p.step(&world, &Controls { act: true, ..Default::default() }, DT);
        for _ in 0..90 {
            p.step(&world, &Controls::default(), DT);
        }
        assert!(p.parked(), "did not get back in");
        for _ in 0..60 {
            p.step(&world, &Controls { climb: 1.0, ..Default::default() }, DT);
        }
        let mut time = 0.0;
        while p.body() == SHIP {
            let out = berth.rotation * DVec3::X;
            let right = p.look().cross(p.top()).normalize();
            let travel = dvec2(out.dot(right), out.dot(p.look()));
            p.step(&world, &Controls { travel, climb: out.dot(p.top()), ..Default::default() }, DT);
            time += DT;
            assert!(time < 120.0, "still by the ship at {:.0}", berth.inside(p.eye().position));
        }
        println!("{time:.0} s to get clear");
        let home = crate::flight::surface_point(&bodies.planet, bodies.planet.site().landmark);
        choose(&mut p, &world, false, |p| (home - p.eye().position).normalize());
        let mut time = 0.0;
        while !p.parked() {
            p.step(&world, &Controls::default(), DT);
            time += DT;
            assert!(time < 240.0, "not down after {time:.0} s, {:.0} m up", bodies.planet.altitude(p.eye().position));
        }
        let off = crate::flight::arc(p.up(), bodies.planet.site().landing);
        println!("home after {time:.0} s, {off:.0} m from the landing");
        assert!(off < 100.0);
    }

    /// Buttons and sticks at random, in every room and in the air, for a long time.
    #[test]
    fn nothing_anyone_presses_gets_them_lost() {
        let bodies = test_bodies();
        let world = World::of(bodies);
        let berth = &bodies.ship.berth;
        let mut start = Player::flying(bodies, berth.outside(bodies.ship.gate), berth.rotation * DVec3::NEG_X);
        let far = berth.outside(dvec3(9_000.0, 14_000.0, -12_000.0));
        let mut starts = vec![start.clone(), Player::flying(bodies, far, DVec3::Y)];
        carry_on(&mut start, &world, Stage::Fly(5), |pilot| pilot.stage == Stage::LookAround);
        starts.push(start.clone());
        for (from, to) in [(Stage::LookAround, 0), (Stage::Walk(0), 2), (Stage::Walk(2), 4)] {
            carry_on(&mut start, &world, from, |pilot| pilot.stage == Stage::Walk(to));
            starts.push(start.clone());
        }
        // In the lift, and on the platform above. In the car, and at the helm.
        let mut other = starts[4].clone();
        for (from, to) in [(Stage::ToCar(0), Stage::Drive), (Stage::Drive, Stage::Choose)] {
            carry_on(&mut other, &world, from, |pilot| pilot.stage == to);
            starts.push(other.clone());
        }
        for (from, to) in [(Stage::Walk(3), Stage::Ride), (Stage::Ride, Stage::Overlook)] {
            carry_on(&mut start, &world, from, |pilot| pilot.stage == to);
            starts.push(start.clone());
        }
        let mut dice = crate::ship::build::Dice(3);
        let mut modes = [0usize; 3];
        for round in 0..80 {
            let mut p = starts[round % starts.len()].clone();
            let mut c = Controls::default();
            for i in 0..2_400 {
                if i % 20 == 0 {
                    let mut roll = || dice.roll() as f64;
                    let walk = roll() < 0.75;
                    c = Controls {
                        travel: if walk { DVec2::from_angle(roll() * std::f64::consts::TAU) } else { DVec2::ZERO },
                        look: dvec2(roll() - 0.5, (roll() - 0.5) * 0.4) * 0.12,
                        climb: (roll() * 2.8 - 1.4).clamp(-1.0, 1.0),
                        fast: roll() < 0.5,
                        act: roll() < 0.25,
                        jump: roll() < 0.4,
                        cancel: roll() < 0.05,
                    };
                }
                p.step(&world, &Controls { jump: c.jump && i % 3 == 0, ..c }, DT);
                let eye = p.eye();
                assert!(eye.position.is_finite() && eye.rotation.is_finite());
                if p.walking() && p.body() == SHIP {
                    aboard(&p, bodies);
                    modes[0] += 1;
                } else if p.body() == SHIP {
                    modes[1] += 1;
                    assert!(bodies.ship.distance(eye.position) > 0.1, "inside the hull at {:.1}", berth.inside(eye.position));
                } else {
                    modes[2] += 1;
                }
            }
            // Wherever that ended, there is a way to go.
            let here = p.eye().position;
            let free = (0..8).any(|k| {
                let mut p = p.clone();
                let travel = DVec2::from_angle(k as f64 * std::f64::consts::FRAC_PI_4);
                for _ in 0..90 {
                    p.step(&world, &Controls { travel, climb: 0.5, ..Default::default() }, DT);
                }
                p.eye().position.distance(here) > 1.0
            });
            assert!(free, "stuck at {:.1}", berth.inside(here));
        }
        println!("frames on foot, flying beside the ship and away from it: {modes:?}");
        assert!(modes.iter().all(|m| *m > 1_000), "some of it was never tried: {modes:?}");
    }

    /// Running at the open side of the bay and jumping in every moment of the run-up.
    #[test]
    fn nobody_leaves_the_bay_on_foot() {
        let bodies = test_bodies();
        let world = World::of(bodies);
        let berth = &bodies.ship.berth;
        let mut p = Player::flying(bodies, berth.outside(bodies.ship.gate), berth.rotation * DVec3::NEG_X);
        carry_on(&mut p, &world, Stage::Fly(5), |pilot| matches!(pilot.stage, Stage::Walk(1)));
        let mut furthest = f64::MIN;
        for run in 0..60 {
            for i in 0..240 {
                let out = if i < 90 { -1.0 } else { 1.0 };
                let look = face(&p, berth.rotation * DVec3::X).clamp_length_max(0.08);
                p.step(&world, &Controls { look, travel: dvec2(0.0, out), fast: true, jump: i == 120 + run, ..Default::default() }, DT);
                aboard(&p, bodies);
                furthest = furthest.max(berth.inside(p.eye().position).x);
            }
        }
        println!("furthest out: {furthest:.1}");
        assert!((60.0..62.5).contains(&furthest));
    }

    /// Up with the lift, all round the platform at a run and jumping, and down again to the hall.
    #[test]
    fn rides_up_and_down_and_nobody_falls_off() {
        let bodies = test_bodies();
        let world = World::of(bodies);
        let berth = &bodies.ship.berth;
        let mut p = Player::flying(bodies, berth.outside(bodies.ship.gate), berth.rotation * DVec3::NEG_X);
        carry_on(&mut p, &world, Stage::Fly(5), |pilot| pilot.stage == Stage::Ride);
        assert_eq!(p.hint(), Some(crate::flight::Hint::TakeLift));
        let ride = |p: &mut Player, sense: f64| {
            let (mut seen, mut time) = (p.eye(), 0.0);
            p.step(&world, &Controls { act: true, ..Default::default() }, DT);
            assert!(p.riding());
            while p.riding() {
                // Whatever they press on the way.
                let way = DVec2::from_angle(time * 1.7);
                p.step(&world, &Controls { travel: way, fast: true, jump: (time * 2.0) as i32 % 2 == 0, act: (time * 3.0) as i32 % 2 == 0, ..Default::default() }, DT);
                aboard(p, bodies);
                let eye = p.eye();
                let speed = eye.position.distance(seen.position) / DT;
                assert!(speed < 27.0, "jumped at {speed:.0} m/s after {time:.1} s");
                seen = eye;
                time += DT;
            }
            println!("{time:.0} s {}", if sense > 0.0 { "up" } else { "down" });
            assert!((30.0..75.0).contains(&time));
        };
        ride(&mut p, 1.0);
        assert!(berth.inside(p.eye().position).y > 200.0);
        for run in 0..48 {
            for i in 0..150 {
                let way = DVec2::from_angle(run as f64 * 2.4);
                p.step(&world, &Controls { travel: way, fast: true, jump: i == 20 + run * 2, ..Default::default() }, DT);
                aboard(&p, bodies);
            }
        }
        // Back into the cabin, wherever that ended, by way of its door.
        let top = lift::HOMES[0].as_dvec3() + lift::offset(0, f64::MAX);
        for (x, z) in [(3.0, -4.6), (3.0, 0.0), (0.0, 0.0)] {
            for _ in 0..400 {
                let to = berth.outside(dvec3(top.x + x, top.y + 1.6, top.z + z)) - p.eye().position;
                let look = face(&p, to.normalize()).clamp_length_max(0.1);
                p.step(&world, &Controls { look, travel: dvec2(0.0, (to.length() / 2.0).min(1.0)), ..Default::default() }, DT);
                aboard(&p, bodies);
            }
        }
        ride(&mut p, -1.0);
        assert_eq!(p.lift(), 0.0);
        assert!(berth.inside(p.eye().position).y < 2.0);
        // And out into the hall again.
        for _ in 0..200 {
            let to = berth.outside(dvec3(45.3, 1.6, -43.0)) - p.eye().position;
            let look = face(&p, to.normalize()).clamp_length_max(0.1);
            p.step(&world, &Controls { look, travel: dvec2(0.0, 0.6), ..Default::default() }, DT);
            aboard(&p, bodies);
        }
        assert!(berth.inside(p.eye().position).x > 44.0);
    }

    /// Into the car and along the bridge, to the helm, a globe looked at, and the ship goes there. Everybody stays inside
    /// all the while, wherever they lean, run and jump at the helm. Then back with the car, and to the lander.
    #[test]
    fn takes_the_ship_to_another_world() {
        let bodies = test_bodies();
        let world = World::of(bodies);
        let berth = &bodies.ship.berth;
        let mut p = Player::flying(bodies, berth.outside(bodies.ship.gate), berth.rotation * DVec3::NEG_X);
        carry_on(&mut p, &world, Stage::Fly(5), |pilot| matches!(pilot.stage, Stage::Walk(1)));
        let mut pilot = ShipPilot { stage: Stage::ToCar(0), ..Default::default() };
        let (mut stage, mut began, mut time, mut seen, mut turned) = (pilot.stage, 0.0, 0.0, p.own_eye(), 0.0_f64);
        while pilot.stage != Stage::Done {
            let c = pilot.controls(&p, bodies, DT);
            p.step(&world, &c, DT);
            aboard(&p, bodies);
            let eye = p.own_eye();
            let speed = eye.position.distance(seen.position) / DT;
            assert!(speed < 40.0, "jumped at {speed:.0} m/s in {stage:?}");
            turned = turned.max(eye.rotation.angle_between(seen.rotation) / DT);
            seen = eye;
            time += DT;
            if pilot.stage != stage {
                println!("{stage:?} took {:.1} s, now at {:.1}", time - began, berth.inside(eye.position));
                (stage, began) = (pilot.stage, time);
            }
            assert!(time - began < 120.0, "stuck in {stage:?} at {:.1}", berth.inside(eye.position));
        }
        println!("{time:.0} s, sharpest turn {turned:.2} rad/s");
        assert!(turned < 1.6);
        assert!(p.ship().now.unwrap().position.distance(bodies.anchors[BOUND].position) < 1.0);
        for run in 0..60 {
            for i in 0..150 {
                let way = DVec2::from_angle(run as f64 * 2.4);
                p.step(&world, &Controls { travel: way, fast: true, jump: i == 20 + run * 2, ..Default::default() }, DT);
                aboard(&p, bodies);
            }
        }
        // Back to the car, wherever that ended, and out of it into the hall.
        let walk = |p: &mut Player, x: f64, z: f64| {
            for _ in 0..500 {
                let y = berth.inside(p.own_eye().position).y;
                let to = berth.outside(dvec3(x, y, z)) - p.own_eye().position;
                let look = face(p, to.normalize()).clamp_length_max(0.1);
                p.step(&world, &Controls { look, travel: dvec2(0.0, (to.length() / 2.0).min(1.0)), ..Default::default() }, DT);
                aboard(p, bodies);
            }
        };
        for (x, z) in [(4.0, -908.5), (4.0, -898.0), (8.6, -892.0), (18.5, -892.0)] {
            walk(&mut p, x, z);
        }
        assert_eq!(p.hint(), Some(crate::flight::Hint::TakeLift));
        p.step(&world, &Controls { act: true, ..Default::default() }, DT);
        while p.riding() {
            p.step(&world, &Controls { travel: dvec2(1.0, 1.0), fast: true, ..Default::default() }, DT);
            aboard(&p, bodies);
        }
        for (x, z) in [(48.8, -50.6), (45.3, -50.6), (45.3, -29.0), (32.0, -8.0)] {
            walk(&mut p, x, z);
        }
        assert!(berth.inside(p.own_eye().position).z > -12.0, "no way back to the bay");
    }

    /// From the door to the table all three worlds can be seen and chosen.
    #[test]
    fn no_globe_hides_another() {
        for w in TO_TABLE.windows(2) {
            for k in 0..=10 {
                let at = DVec2::from(w[0]).lerp(DVec2::from(w[1]), k as f64 / 10.0);
                let eye = dvec3(at.x, HELM_FLOOR as f64 + 1.65, at.y);
                for (i, (a, ra)) in GLOBES.iter().enumerate() {
                    for (b, rb) in &GLOBES[..i] {
                        let (a, b) = (a.as_dvec3() - eye, b.as_dvec3() - eye);
                        let gap = a.angle_between(b) - (*ra as f64 / a.length()).asin() - (*rb as f64 / b.length()).asin();
                        assert!(gap > 0.0, "one before the other from {at:.1}");
                    }
                }
            }
        }
    }

    /// Somebody in a hurry at a real keyboard and mouse, with frames that take now 7 and now 100 ms: from the platform
    /// down with the lift, to the lander at a run, out of the bay and home to the landing.
    #[test]
    fn hurries_home_from_the_platform() {
        use crate::input::Input;
        use winit::keyboard::KeyCode::{self, KeyE, KeyS, KeyW, ShiftLeft, Space};
        let bodies = test_bodies();
        let berth = &bodies.ship.berth;
        // The window asks the drawn ground first. Nothing is drawn of the ship that way.
        let undrawn = |_: usize, _: DVec3| None;
        let world = World { drawn: Some(&undrawn), ..World::of(bodies) };
        let mut start = Player::flying(bodies, berth.outside(bodies.ship.gate), berth.rotation * DVec3::NEG_X);
        carry_on(&mut start, &world, Stage::Fly(5), |pilot| pilot.stage == Stage::Overlook);
        for frames in [&[0.016][..], &[0.007, 0.1, 0.02, 0.033], &[0.1]] {
            let mut p = start.clone();
            let mut input = Input::new();
            let mut n = 0;
            // One frame of the window: turn the mouse towards a place, keys down or up, then a step.
            let mut frame = |p: &mut Player, to: Option<DVec3>, keys: &[(KeyCode, bool)]| {
                let dt = frames[n % frames.len()];
                n += 1;
                if let Some(to) = to {
                    let way = face(p, (to - p.eye().position).normalize()).clamp_length_max(6.0 * dt) / 0.0017;
                    input.mouse_moved(way.x, -way.y);
                }
                for (key, down) in keys {
                    input.key(*key, *down);
                }
                let before = p.eye().position;
                let c = input.poll(dt);
                p.step(&world, &c, dt);
                (dt, p.eye().position.distance(before) / dt)
            };
            let top = lift::HOMES[0].as_dvec3() + lift::offset(0, f64::MAX);
            let place = |x: f64, y: f64, z: f64| berth.outside(dvec3(x, y, z));
            // At a run into the doorway of the cabin, hopping. The button twice, in the middle of a hop.
            for (x, z) in [(3.0, 3.0), (1.05, 0.0)] {
                let mut time = 0.0;
                while (berth.inside(p.eye().position) - top - dvec3(x, 0.0, z)).with_y(0.0).length() > 0.3 {
                    let to = place(top.x + x, top.y + 1.7, top.z + z);
                    time += frame(&mut p, Some(to), &[(KeyW, true), (ShiftLeft, x > 2.0), (Space, false)]).0;
                    aboard(&p, bodies);
                    assert!(time < 20.0, "no way to the lift: {:.1}", berth.inside(p.eye().position) - top);
                }
            }
            frame(&mut p, None, &[(KeyW, false), (Space, true)]);
            for down in [true, false, true, false] {
                let (_, speed) = frame(&mut p, None, &[(KeyE, down), (Space, false)]);
                assert!(speed < 7.0, "snatched at {speed:.0} m/s");
            }
            assert!(p.riding(), "the button did nothing at {:.2}", berth.inside(p.eye().position) - top);
            // All the way down against the gate, hopping and hammering the button.
            let (mut time, mut worst) = (0.0, 0.0_f64);
            while p.riding() {
                let out = p.eye().position + berth.rotation * DVec3::X * 10.0;
                let odd = (time * 4.0) as i32 % 2 == 0;
                let (dt, speed) = frame(&mut p, Some(out), &[(KeyW, true), (ShiftLeft, true), (Space, odd), (KeyE, odd && time < 49.0)]);
                if time < 1.0 {
                    worst = worst.max(speed);
                }
                aboard(&p, bodies);
                time += dt;
                assert!(time < 80.0);
            }
            assert!(worst < 7.5, "snatched at {worst:.0} m/s while the gate closed");
            assert_eq!(p.lift(), 0.0);
            // Through the hall and to the lander, at a run.
            let mut time = 0.0;
            for (x, z) in [(45.3, -43.0), (45.3, -29.0), (40.0, -8.0)] {
                while (berth.inside(p.eye().position) - dvec3(x, 0.0, z)).with_y(0.0).length() > 1.2 && !p.near_lander() {
                    time += frame(&mut p, Some(place(x, 1.7, z)), &[(KeyW, true), (ShiftLeft, true), (Space, false), (KeyE, false)]).0;
                    aboard(&p, bodies);
                    assert!(time < 60.0, "no way to the bay: {:.1}", berth.inside(p.eye().position));
                }
            }
            while !p.near_lander() {
                let to = p.lander().0;
                time += frame(&mut p, Some(to), &[(KeyW, true)]).0;
                assert!(time < 60.0, "no way to the lander: {:.1}", berth.inside(p.eye().position));
            }
            // In, with the key for up already held, and backwards out of the bay.
            frame(&mut p, None, &[(KeyE, true), (Space, true), (KeyW, false), (ShiftLeft, false)]);
            let mut time = 0.0;
            while p.walking() || p.parked() || time < 2.0 {
                time += frame(&mut p, None, &[(KeyE, false)]).0;
                assert!(time < 10.0, "did not get away: {:.1}", berth.inside(p.eye().position));
            }
            frame(&mut p, None, &[(Space, false)]);
            while p.body() == SHIP {
                let into = berth.outside(dvec3(-4.0, berth.inside(p.eye().position).y, 0.0));
                let far = berth.inside(p.eye().position).x > 90.0;
                time += frame(&mut p, (!far).then_some(into), &[(KeyS, true), (ShiftLeft, far)]).0;
                assert!(time < 120.0, "still by the ship at {:.0}", berth.inside(p.eye().position));
            }
            // Home: look at the landmark, hold the button, hands off.
            let home = crate::flight::surface_point(&bodies.planet, bodies.planet.site().landmark);
            frame(&mut p, None, &[(KeyS, false), (ShiftLeft, false)]);
            let mut time = 0.0;
            while !p.parked() {
                let set = p.on_course();
                let aimed = matches!(p.aim(), Some(Aim::Place(_))) && face(&p, (home - p.eye().position).normalize()).length() < 0.01;
                time += frame(&mut p, (!set).then_some(home), &[(KeyE, !set && aimed)]).0;
                assert!(time < 240.0, "not down, {:.0} m up", bodies.planet.altitude(p.eye().position));
            }
            let off = crate::flight::arc(p.up(), bodies.planet.site().landing);
            println!("home {time:.0} s after leaving the ship, {off:.0} m from the landing, frames of {frames:?} s");
            assert!(off < 100.0);
        }
    }

    /// Running down the hall with a shoulder to the wall: it does not hold anyone, and the view does not sink.
    #[test]
    fn walls_neither_hold_nor_sink_a_runner() {
        let bodies = test_bodies();
        let world = World::of(bodies);
        let berth = &bodies.ship.berth;
        let mut start = Player::flying(bodies, berth.outside(bodies.ship.gate), berth.rotation * DVec3::NEG_X);
        carry_on(&mut start, &world, Stage::Fly(5), |pilot| pilot.stage == Stage::Walk(2));
        // Only as far as the lift and the car, which stand open.
        for (side, end, most) in [(-1.0, -41.0, 4.0), (1.0, -48.5, 6.0)] {
            let mut p = start.clone();
            let (mut time, mut lowest) = (0.0, f64::MAX);
            while berth.inside(p.eye().position).z > end {
                let look = face(&p, berth.rotation * dvec3(0.7 * side, 0.0, -1.0).normalize()).clamp_length_max(0.1);
                p.step(&world, &Controls { look, travel: dvec2(0.0, 1.0), fast: true, ..Default::default() }, DT);
                lowest = lowest.min(berth.inside(p.eye().position).y);
                time += DT;
                assert!(time < most, "held by the wall at {:.1}", berth.inside(p.eye().position));
            }
            println!("{time:.1} s down the hall, never lower than {lowest:.2} m");
            assert!(lowest > 1.5, "sank to {lowest:.2} m");
        }
    }

    /// Down beside the ship and on and on: there is nothing there to stand on until the ship is far behind.
    #[test]
    fn nobody_lands_on_nothing() {
        let bodies = test_bodies();
        let world = World::of(bodies);
        let berth = &bodies.ship.berth;
        let mut p = Player::flying(bodies, berth.outside(dvec3(900.0, 200.0, 300.0)), berth.rotation * DVec3::X);
        for _ in 0..3_600 {
            p.step(&world, &Controls { climb: -1.0, fast: true, ..Default::default() }, DT);
            assert!(!p.parked(), "stands on nothing at {:.0}", berth.inside(p.eye().position));
        }
        assert!(p.body() != SHIP);
    }

    /// At the tender while it lies at the boom and while it crosses, from ahead, behind and the side. And in its way.
    #[test]
    fn nobody_flies_through_the_tender() {
        let bodies = test_bodies();
        let world = World::of(bodies);
        let berth = &bodies.ship.berth;
        let ship = &bodies.ship;
        // Where it is, felt out from the ship's own numbers.
        let find = |time: f64| crate::ship::tender_place(time);
        for start in [120.0, 186.0, 215.0, 240.0, 360.0] {
            for side in [DVec3::X, DVec3::Y, DVec3::Z, DVec3::NEG_Z] {
                let mut p = Player::flying(bodies, berth.outside(dvec3(900.0, 400.0, 0.0)), DVec3::Y);
                p.pass_time(start);
                let mut time = start;
                p.place_lander(berth.outside(find(time) + side * 70.0));
                let mut nearest = f64::MAX;
                for i in 0..900 {
                    // For the last third, hands off, wherever that is.
                    let to = berth.outside(find(time)) - p.eye().position;
                    let look = face(&p, to.normalize()).clamp_length_max(0.1);
                    let travel = if i < 600 { dvec2(0.0, 1.0) } else { DVec2::ZERO };
                    p.step(&world, &Controls { look, travel, fast: true, ..Default::default() }, DT);
                    time += DT;
                    let middle = p.lander().0 + ship.roof() * 1.75;
                    let gap = ship.tender_gap(middle, time);
                    nearest = nearest.min(gap);
                    // Wedged in between it and the boom, there is not quite room for both.
                    let wedged = ship.distance(middle) < 2.4;
                    assert!(gap > if wedged { 1.5 } else { 2.29 }, "{gap:.2} m from the tender at {time:.1} s from {side}");
                    assert!(ship.distance(middle) > 2.0, "pushed into the ship at {time:.1} s");
                }
                assert!(nearest < 4.0, "never got near it: {nearest:.1} m at {start} s from {side}");
            }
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

    /// Players in the bay, on the way to the window, in the lift and on the platform.
    fn all_over_the_ship(world: &World) -> Vec<Player> {
        let ship = &world.bodies.ship;
        let mut p = Player::flying(world.bodies, ship.berth.outside(ship.gate), ship.berth.rotation * DVec3::NEG_X);
        let stops = [Stage::Fly(5), Stage::LookAround, Stage::Walk(2), Stage::Ride, Stage::Overlook];
        let stop = |w: &[Stage]| {
            carry_on(&mut p, world, w[0], |pilot| pilot.stage == w[1]);
            p.clone()
        };
        let mut all: Vec<Player> = stops.windows(2).map(stop).collect();
        let mut p = all[1].clone();
        for (from, to) in [(Stage::ToCar(0), Stage::Drive), (Stage::Drive, Stage::Choose)] {
            carry_on(&mut p, world, from, |pilot| pilot.stage == to);
            all.push(p.clone());
        }
        all
    }

    /// Whatever anyone does aboard, it goes just the same as if the ship lay still, and the ship goes there with them.
    #[test]
    fn walks_about_under_way() {
        let bodies = test_bodies();
        let world = World::of(bodies);
        let berth = &bodies.ship.berth;
        let mut dice = crate::ship::build::Dice(5);
        for (k, start) in all_over_the_ship(&world).into_iter().enumerate() {
            let (mut still, mut p) = (start.clone(), start);
            for to in [1 + k % 2, 2 - k % 2, 0] {
                p.set_sail(bodies, to);
                let mut c = Controls::default();
                for i in 0..(voyage::SECONDS / DT) as usize + 60 {
                    if i % 20 == 0 {
                        let mut roll = || dice.roll() as f64;
                        c = Controls {
                            travel: if p.parked() { DVec2::ZERO } else { DVec2::from_angle(roll() * std::f64::consts::TAU) },
                            look: dvec2(roll() - 0.5, (roll() - 0.5) * 0.4) * 0.12,
                            fast: roll() < 0.5,
                            act: roll() < 0.25,
                            jump: roll() < 0.4,
                            ..Default::default()
                        };
                    }
                    p.step(&world, &c, DT);
                    still.step(&world, &c, DT);
                    assert_eq!(p.own_eye().position, still.eye().position);
                    let now = p.ship().now.unwrap_or(*berth);
                    let there = now.outside(berth.inside(still.eye().position));
                    assert!(there.distance(p.eye().position) < 1e-3);
                    assert!((now.rotation * berth.rotation.inverse() * still.eye().rotation).angle_between(p.eye().rotation) < 1e-6);
                }
                let now = p.ship().now;
                assert_eq!(now.is_none(), to == 0, "it is only at rest at home");
                assert!(now.unwrap_or(*berth).position.distance(bodies.anchors[to].position) < 1.0);
            }
        }
    }

    /// Out of the bay under way and off as fast as it goes: the ship is never lost. Over the other world down to its
    /// landing, back up to the ship by its light, in, and home.
    #[test]
    fn nobody_loses_the_ship() {
        let bodies = test_bodies();
        let world = World::of(bodies);
        let berth = &bodies.ship.berth;
        let list = bodies.list();
        let start = all_over_the_ship(&world).swap_remove(0);
        for (to, away) in [(1, DVec3::X), (2, dvec3(0.8, 0.6, 0.0))] {
            let mut p = start.clone();
            let fly = |p: &mut Player, way: DVec3, fast: bool| {
                let way = berth.rotation * way;
                let right = p.look().cross(p.top()).normalize();
                let travel = dvec2(way.dot(right), way.dot(p.look()));
                p.step(&world, &Controls { travel, climb: way.dot(p.top()), fast, ..Default::default() }, DT);
            };
            p.set_sail(bodies, to);
            let mut furthest = 0.0_f64;
            for i in 0..(voyage::SECONDS / DT) as usize + 5 {
                match i {
                    0..100 => fly(&mut p, DVec3::Y * 0.4, false),
                    _ => fly(&mut p, if i < 700 { DVec3::X } else { away }, i > 700),
                }
                assert_eq!(p.body(), SHIP);
                furthest = furthest.max(berth.inside(p.own_eye().position).length());
            }
            println!("never further than {furthest:.0} m");
            assert!((2_000.0..3_300.0).contains(&furthest) && !p.ship().now.is_none());
            // On its own again, the lander gets clear of the ship and goes down.
            let mut time = 0.0;
            while p.body() == SHIP {
                fly(&mut p, DVec3::X, true);
                time += DT;
                assert!(time < 120.0, "still by the ship at {:.0}", berth.inside(p.own_eye().position));
            }
            assert_eq!(p.body(), to);
            let mark = list[to].center() + list[to].facing() * list[to].radius();
            p.set_course(bodies, Aim::Place(mark));
            let mut time = 0.0;
            while !p.parked() {
                p.step(&world, &Controls::default(), DT);
                time += DT;
                assert!(time < 240.0, "not down, {:.0} m up", list[to].altitude(p.eye().position));
            }
            println!("down on world {to} after {time:.0} s");
            back_to_the_ship(&mut p, &world);
            assert!(p.ship().now.is_some());
            p.set_sail(bodies, 0);
            for _ in 0..(voyage::SECONDS / DT) as usize + 5 {
                p.step(&world, &Controls::default(), DT);
                aboard(&p, bodies);
            }
            assert!(p.ship().now.is_none() && p.eye().position.distance(berth.position) < 100.0);
        }
    }

    /// Up, look for the light, hold the button, and in through the gate until the player stands on the deck.
    fn back_to_the_ship(p: &mut Player, world: &World) {
        // Up until its light comes over the horizon.
        let mut climbed = 0.0;
        while climbed < 8.0 || !p.sees(Place::Ship) {
            p.step(world, &Controls { climb: 1.0, ..Default::default() }, DT);
            climbed += DT;
            assert!(climbed < 90.0, "the ship never rises");
        }
        println!("in sight after {climbed:.0} s of climbing");
        let light = p.ship().now.map_or(world.bodies.ship.berth.position, |now| now.position);
        choose(p, world, true, |p| (light - p.eye().position).normalize());
        let mut time = 0.0;
        while p.on_course() {
            p.step(world, &Controls::default(), DT);
            time += DT;
            assert!(time < 240.0, "not there yet, {:.0} km to go, body {}", light.distance(p.eye().position) / 1e3, p.body());
        }
        let gap = world.bodies.ship.berth.inside(p.own_lander().0).distance(world.bodies.ship.gate);
        println!("{time:.0} s to the gate, {gap:.0} m from it");
        assert!(gap < 80.0);
        carry_on(p, world, Stage::Fly(5), |pilot| matches!(pilot.stage, Stage::Walk(1)));
        aboard(p, world.bodies);
    }

    /// Wherever the ship has been taken, its light leads there from every other world.
    #[test]
    fn found_from_every_world() {
        let bodies = test_bodies();
        let world = World::of(bodies);
        let list = bodies.list();
        for port in 0..3 {
            let ship = bodies.anchors[port].position;
            for from in (0..3).filter(|from| *from != port) {
                let center = list[from].center();
                let to_ship = (ship - center).normalize();
                // Some way round to the side, where it is up in the sky.
                let side = (to_ship + to_ship.any_orthonormal_vector() * 0.6).normalize();
                let mut p = Player::flying(bodies, center + side * (list[from].radius() + 90_000.0), to_ship);
                p.moor(bodies, port);
                println!("from {from} to the ship over {port}");
                back_to_the_ship(&mut p, &world);
            }
        }
    }
}
