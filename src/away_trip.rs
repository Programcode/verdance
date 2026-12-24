//! The scripted trips to other bodies: up from the jungle, across, a walk on strange ground, and home.
//!
//! A stand-in player flies it once through the real controls and the result is
//! kept, so what the pictures show is what a player gets. The same planet always
//! gives the same trip.

use glam::{DQuat, DVec3};

use crate::body::Bodies;
use crate::flight::{EMBER, MOON, PLANET, Player, SHIP, World};
use crate::pilot::{AwayPilot, AwayStage};
use crate::ship_trip::{self, ShipTrip};
use crate::terrain::rocks::solid;
use crate::sound::Stance;
use crate::trip::{Script, Sun};
use crate::view::View;

/// On the way to the moon, then to the burning world.
pub const MOON_SHOTS: [&str; 5] = ["moonrise", "crossing", "moonfall", "moonland", "lookback"];
pub const EMBER_SHOTS: [&str; 4] = ["emberfar", "emberfall", "emberland", "emberback"];

/// Not a body: the trip with the ship to another world. Stands after the bodies wherever trips are picked by theirs.
pub const HELM: usize = SHIP + 1;

/// Where a named shot belongs, by place in `Bodies::list`. None for shots of the planet trip.
pub fn body_of(shot: &str) -> Option<usize> {
    [MOON, EMBER, SHIP, HELM].into_iter().find(|body| shots(*body).contains(&shot))
}

pub fn shots(body: usize) -> &'static [&'static str] {
    match body {
        EMBER => &EMBER_SHOTS,
        SHIP => &ship_trip::SHOTS,
        HELM => &ship_trip::HELM_SHOTS,
        _ => &MOON_SHOTS,
    }
}

/// The trip to the body with this place in `Bodies::list`.
pub fn script(bodies: Bodies, to: usize) -> Box<dyn Script> {
    match to {
        SHIP => Box::new(ShipTrip::new(bodies)),
        HELM => Box::new(ShipTrip::helm(bodies)),
        _ => Box::new(AwayTrip::new(bodies, to)),
    }
}

const TICK: f64 = 1.0 / 60.0;

struct Moment {
    eye: DVec3,
    rotation: DQuat,
    fov_y: f64,
    lander: (DVec3, DQuat),
    stage: AwayStage,
    body: usize,
    on_foot: bool,
    stance: Stance,
}

pub struct AwayTrip {
    bodies: Bodies,
    sun: Sun,
    moments: Vec<Moment>,
}

impl AwayTrip {
    /// To the body with this place in `Bodies::list`.
    pub fn new(bodies: Bodies, to: usize) -> Self {
        let ground = &bodies.list()[to];
        let landing = ground.point(ground.landing(), 0.0);
        let stones = if to == SHIP { Vec::new() } else { solid(&**ground, landing, 120.0) };
        let world = World { trunks: &stones, ..World::of(&bodies) };
        let mut player = Player::at_rest(&bodies.planet);
        let mut pilot = AwayPilot::bound_for(to);
        let mut moments = Vec::new();
        while pilot.stage != AwayStage::Done && moments.len() < 60 * 900 {
            let controls = pilot.controls(&player, &bodies, TICK);
            player.step(&world, &controls, TICK);
            let eye = player.eye();
            moments.push(Moment {
                eye: eye.position,
                rotation: eye.rotation,
                fov_y: eye.fov_y,
                lander: player.lander(),
                stage: pilot.stage,
                body: player.body(),
                on_foot: player.walking(),
                stance: player.stance(),
            });
        }
        let sun = Sun::new(&bodies.planet);
        Self { bodies, sun, moments }
    }

    /// The moments before and after, and how far it is from one to the other.
    fn around(&self, time: f64) -> (&Moment, &Moment, f64) {
        let i = ((time / TICK) as usize).min(self.moments.len() - 2);
        (&self.moments[i], &self.moments[i + 1], time / TICK - i as f64)
    }

    fn at(&self, time: f64) -> &Moment {
        &self.moments[((time / TICK) as usize).min(self.moments.len() - 1)]
    }
}

impl Script for AwayTrip {
    fn duration(&self) -> f64 {
        (self.moments.len() - 1) as f64 * TICK
    }

    /// When each shot is best framed, in seconds.
    fn shot_time(&self, name: &str) -> Option<f64> {
        use AwayStage::*;
        let list = self.bodies.list();
        let height = |m: &Moment| list[m.body].altitude(m.eye);
        let first = |test: &dyn Fn(&Moment) -> bool| self.moments.iter().position(test).map(|i| i as f64 * TICK);
        match name {
            "moonrise" => first(&|m| m.stage == Cross && height(m) > 1_090.0),
            "crossing" => first(&|m| m.stage == Cross && height(m) > 1.15e7),
            "moonfall" => first(&|m| m.stage == Cross && m.body == MOON && height(m) < 90_000.0),
            "moonland" => first(&|m| m.stage == Regard).map(|t| t + 5.5),
            "lookback" | "emberback" => first(&|m| m.stage == LookBack).map(|t| t + 8.0),
            "emberfar" => first(&|m| m.stage == Cross && m.body == EMBER && height(m) < 6.6e5),
            "emberfall" => first(&|m| m.stage == Cross && m.body == EMBER && height(m) < 42_000.0),
            "emberland" => first(&|m| m.stage == Regard).map(|t| t + 5.5),
            _ => None,
        }
    }

    fn view(&self, time: f64) -> View {
        let time = time.clamp(0.0, self.duration());
        let (a, b, t) = self.around(time);
        View {
            eye: a.eye.lerp(b.eye, t),
            rotation: a.rotation.slerp(b.rotation, t),
            fov_y: (a.fov_y + (b.fov_y - a.fov_y) * t) as f32,
            sun_dir: self.sun.at(time).as_vec3(),
            time,
        }
    }

    fn lander(&self, time: f64) -> Option<(DVec3, DQuat)> {
        // Between the same two moments as the eye. In flight it would otherwise trail behind and show in front of the camera.
        let (a, b, t) = self.around(time.clamp(0.0, self.duration()));
        Some((a.lander.0.lerp(b.lander.0, t), a.lander.1.slerp(b.lander.1, t)))
    }

    fn chapter(&self, time: f64) -> &'static str {
        use AwayStage::*;
        match self.at(time).stage {
            Wait | LiftOff | FindWorld => "leaving",
            Cross => "crossing",
            LookAround | StepOut | GetIn | Leave | FindHome => "there",
            Stroll | Regard | Lope | LookBack | Return => "walk",
            ComeHome | Rest | Done => "home",
        }
    }

    fn clearance(&self, eye: DVec3) -> f64 {
        self.bodies.nearest(eye).altitude(eye) - self.ground(eye).2
    }

    fn ground(&self, eye: DVec3) -> (usize, DVec3, f64) {
        let list = self.bodies.list();
        let body = (PLANET..list.len()).min_by(|a, b| list[*a].away(eye).total_cmp(&list[*b].away(eye))).unwrap_or(PLANET);
        let dir = list[body].up(eye);
        (body, dir, list[body].height(dir, 0.0))
    }

    fn distance(&self, eye: DVec3) -> f64 {
        let body = self.bodies.nearest(eye);
        body.up(eye).angle_between(body.landing()) * body.radius()
    }

    fn on_foot(&self, time: f64) -> bool {
        self.at(time).on_foot
    }

    fn stance(&self, time: f64) -> Stance {
        self.at(time).stance
    }
}
