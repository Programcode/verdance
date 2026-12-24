//! The scripted moon trip: up from the jungle, across, a walk in grey dust, and home.
//!
//! A stand-in player flies it once through the real controls and the result is
//! kept, so what the pictures show is what a player gets. The same planet always
//! gives the same trip.

use glam::{DQuat, DVec3};

use crate::body::Bodies;
use crate::flight::{MOON, PLANET, Player, World};
use crate::pilot::{MoonPilot, MoonStage};
use crate::trip::{Script, Sun};
use crate::view::View;

pub const SHOTS: [&str; 5] = ["moonrise", "crossing", "moonfall", "moonland", "lookback"];

const TICK: f64 = 1.0 / 60.0;

struct Moment {
    eye: DVec3,
    rotation: DQuat,
    fov_y: f64,
    lander: (DVec3, DQuat),
    stage: MoonStage,
    body: usize,
    on_foot: bool,
}

pub struct MoonTrip {
    bodies: Bodies,
    sun: Sun,
    moments: Vec<Moment>,
}

impl MoonTrip {
    pub fn new(bodies: Bodies) -> Self {
        let world = World::of(&bodies);
        let mut player = Player::at_rest(&bodies.planet);
        let mut pilot = MoonPilot::default();
        let mut moments = Vec::new();
        while pilot.stage != MoonStage::Done && moments.len() < 60 * 900 {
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
            });
        }
        let sun = Sun::new(&bodies.planet);
        Self { bodies, sun, moments }
    }

    fn at(&self, time: f64) -> &Moment {
        &self.moments[((time / TICK) as usize).min(self.moments.len() - 1)]
    }
}

impl Script for MoonTrip {
    fn duration(&self) -> f64 {
        (self.moments.len() - 1) as f64 * TICK
    }

    /// When each shot is best framed, in seconds.
    fn shot_time(&self, name: &str) -> Option<f64> {
        use MoonStage::*;
        let list = self.bodies.list();
        let height = |m: &Moment| list[m.body].altitude(m.eye);
        let first = |test: &dyn Fn(&Moment) -> bool| self.moments.iter().position(test).map(|i| i as f64 * TICK);
        match name {
            "moonrise" => first(&|m| m.stage == Cross && height(m) > 1_090.0),
            "crossing" => first(&|m| m.stage == Cross && height(m) > 1.15e7),
            "moonfall" => first(&|m| m.stage == Cross && m.body == MOON && height(m) < 90_000.0),
            "moonland" => first(&|m| m.stage == Regard).map(|t| t + 5.5),
            "lookback" => first(&|m| m.stage == LookBack).map(|t| t + 8.0),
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
        use MoonStage::*;
        match self.at(time).stage {
            Wait | LiftOff | FindMoon => "leaving",
            Cross => "crossing",
            LookAround | StepOut | GetIn | LeaveMoon | FindHome => "on the moon",
            Stroll | Regard | Lope | LookBack | Return => "moon walk",
            ComeHome | Rest | Done => "home",
        }
    }

    fn clearance(&self, eye: DVec3) -> f64 {
        self.bodies.nearest(eye).altitude(eye) - self.ground(eye).2
    }

    fn ground(&self, eye: DVec3) -> (usize, DVec3, f64) {
        let list = self.bodies.list();
        let body = if list[MOON].altitude(eye) < list[PLANET].altitude(eye) { MOON } else { PLANET };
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
}
