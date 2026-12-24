//! The player: flying the lander, touching down, walking, and coming back.
//!
//! Everything here is plain simulation on f64 world positions. It never draws,
//! so the same code runs in the window, in tests and in scripted trips.

use crate::body::{Bodies, Ground as Body};
use crate::forest::Trunk;
use crate::input::Controls;
use crate::ship::design::GLOBES;
use crate::ship::{State, lift};
use crate::ship::voyage::{self, Carry, Course as Voyage};
use crate::places::{Place, SPOTS, Sight, Spot};
use crate::planet::{PLANET_RADIUS, Planet};
use crate::sound::Stance;
use crate::view::View;
use glam::{DQuat, DVec2, DVec3, dvec2, dvec3};

/// Where a trip starts, metres above the sea.
pub const ORBIT_HEIGHT: f64 = 400_000.0;
/// Eye above the skids while flying or parked.
const COCKPIT: f64 = 2.6;
/// Skid spread from the middle of the lander.
const SKIDS: f64 = 1.9;
/// Steepest ground the lander rests on, as rise over run. It leans with it.
const LANDABLE: f64 = 0.6;
/// How far the engines stand out from the middle, with room to spare, and how high they are.
const PODS: (f64, f64) = (3.4, 1.2);
/// Steepest ground anyone walks up, as rise over run.
const STEEP: f64 = 1.5;
/// The same where everyone is light.
const SCRAMBLE: f64 = 3.5;
/// Deepest water anyone walks into.
const WADE: f64 = 1.0;
const EYE: f64 = 1.68;
/// How close the middle of a body gets to a tree.
const BODY: f64 = 0.45;
/// How long the act button is held to set a course.
const HOLD_SECONDS: f64 = 0.55;
/// Someone standing looks up at a place when it is this near the middle of the view, radians.
const GLANCE: f64 = 0.34;
const FOV: f64 = 0.96;
/// Getting in or out.
const CLIMB_SECONDS: f64 = 1.5;
/// Farther out than this there is nothing to see.
const FARTHEST: f64 = 9.0e7;
/// Metres: how far the lander can fly from the ship while that is on its way to another world.
const LEASH: f64 = 3_000.0;
/// Seconds per e-fold of distance while landing: from orbit, and straight in from space.
const LANDING_PACE: f64 = 8.6;
const ARRIVING_PACE: f64 = 5.5;
/// Metres: how far out a landing lines up, and the height of the tallest trees.
const OPENING: f64 = 110.0;
const TREETOPS: f64 = 80.0;

/// Everything there is to fly to and stand on. Tests and distant flight use the
/// bodies themselves. Near the ground the app passes what is drawn, so feet meet
/// the visible surface.
pub struct World<'a> {
    pub bodies: &'a Bodies,
    /// Drawn height on a body, by its place in `Bodies::list`.
    pub drawn: Option<&'a dyn Fn(usize, DVec3) -> Option<f64>>,
    /// Trees and stones close enough to bump into, measured from the centre of the body they stand on.
    pub trunks: &'a [Trunk],
    /// Tree crowns around someone on the ground, as balls: middle and radius. They hide what is behind them.
    pub leaves: &'a [(DVec3, f64)],
}

impl<'a> World<'a> {
    pub fn of(bodies: &'a Bodies) -> Self {
        Self { bodies, drawn: None, trunks: &[], leaves: &[] }
    }
}

pub const PLANET: usize = 0;
pub const MOON: usize = 1;
pub const EMBER: usize = 2;
pub const SHIP: usize = 3;
/// Around the middle of the lander, a ball that keeps it off walls. Metres above the skids, and radius.
const HULL_MIDDLE: f64 = 1.75;
const HULL_RADIUS: f64 = 2.3;
/// A smaller one for rock, which lets the skids down on any slope they can rest on.
const ROCK_RADIUS: f64 = 1.6;
/// Higher than any ground.
const SKY: f64 = 20_000.0;

/// The one body that matters right now. Directions and positions are from its centre.
pub struct Ground<'a> {
    pub body: &'a dyn Body,
    pub drawn: Option<&'a dyn Fn(DVec3) -> Option<f64>>,
    pub trunks: &'a [Trunk],
    /// Metres above height 0. Rock that hangs over higher up than this is not underfoot.
    pub below: f64,
}

impl<'a> Ground<'a> {
    pub fn of(body: &'a dyn Body) -> Self {
        Self { body, drawn: None, trunks: &[], below: SKY }
    }

    fn radius(&self) -> f64 {
        self.body.radius()
    }

    /// Metres above height 0 of the solid ground.
    pub fn height(&self, dir: DVec3) -> f64 {
        self.under(dir, self.below)
    }

    fn upright(&self, dir: DVec3) -> f64 {
        self.drawn.and_then(|f| f(dir)).unwrap_or_else(|| self.body.height(dir, 0.0))
    }

    /// How far inside rock a height is, metres up to its top. Negative in the open. None where no rock leans.
    fn buried(&self, dir: DVec3, height: f64) -> Option<f64> {
        self.body.leaning(dir, height).map(|own| self.upright(own) - height)
    }

    /// The first ground below a height, or the way out of the rock above it.
    fn under(&self, dir: DVec3, height: f64) -> f64 {
        let Some(own) = self.body.leaning(dir, height) else { return self.upright(dir) };
        let start = self.upright(own) - height;
        // Too low for anything to lean, unless it is the rock right here.
        if own.distance(dir) * self.radius() < 0.001 && self.buried(dir, height + start).is_some_and(|gap| gap.abs() < 0.001) {
            return height + start;
        }
        let deep = |h: f64| self.buried(dir, h).unwrap_or(0.0);
        let (mut a, mut gap) = (height, start);
        for _ in 0..60 {
            // The steepest rock there is needs small steps.
            let b = a + gap / 3.0;
            let next = deep(b);
            if (next > 0.0) != (start > 0.0) {
                let (mut a, mut b) = (a, b);
                for _ in 0..16 {
                    let middle = (a + b) * 0.5;
                    if (deep(middle) > 0.0) == (start > 0.0) { a = middle } else { b = middle }
                }
                return b;
            }
            (a, gap) = (b, next);
            if gap.abs() < 1e-4 {
                break;
            }
        }
        a
    }

    /// Hold the lander off rock that stands or leans beside it.
    fn keep_off(&self, position: DVec3) -> DVec3 {
        let deep = |p: DVec3| self.buried(p.normalize(), p.length() - self.radius());
        let mut p = position;
        for _ in 0..3 {
            let middle = p + p.normalize() * HULL_MIDDLE;
            let Some(here) = deep(middle).filter(|deep| *deep > -100.0) else { return p };
            let slope = DVec3::from_array(DVec3::AXES.map(|a| {
                (deep(middle + a).unwrap_or(here) - deep(middle - a).unwrap_or(here)) * 0.5
            }));
            let close = here / slope.length().max(0.5) + ROCK_RADIUS;
            if close <= 0.0 {
                break;
            }
            p -= slope.normalize_or_zero() * close.min(50.0);
        }
        p
    }

    /// Solid ground or water, whichever is higher.
    fn top(&self, dir: DVec3, detail: f64) -> f64 {
        if detail == 0.0 || self.body.leaning(dir, 0.0).is_some() {
            return self.height(dir).max(self.body.surface(dir, 0.0).water);
        }
        let s = self.body.surface(dir, detail);
        s.height.max(s.water)
    }

    fn depth(&self, dir: DVec3) -> f64 {
        self.body.surface(dir, 0.0).water - self.height(dir)
    }

    /// Ground point in a direction, from the body's centre.
    fn point(&self, dir: DVec3) -> DVec3 {
        dir * (self.radius() + self.body.height(dir, 0.0))
    }

    /// From the body's centre to whatever stops a fall from `position`.
    fn floor(&self, position: DVec3, detail: f64) -> f64 {
        self.radius() + match self.body.hull() {
            Some(hull) => hull.floor_under(self.body.center() + position),
            None => Ground { below: position.length() - self.radius(), ..*self }.top(position.normalize(), detail),
        }
    }

    /// The direction reached after going `metres` along the surface.
    fn over(&self, dir: DVec3, heading: DVec3, metres: f64) -> DVec3 {
        let a = metres / self.radius();
        (dir * a.cos() + heading * a.sin()).normalize()
    }

    /// Surface distance between two directions.
    fn arc(&self, a: DVec3, b: DVec3) -> f64 {
        a.cross(b).length().atan2(a.dot(b)) * self.radius()
    }

    /// Metres per second, each second.
    fn gravity(&self) -> f64 {
        self.body.gravity()
    }

    fn orbit(&self) -> f64 {
        if self.body.has_air() { ORBIT_HEIGHT } else { 150_000.0 }
    }

    /// Height where "level with the ground" stops meaning anything and the view floats free.
    fn free_height(&self) -> f64 {
        if self.body.hull().is_some() {
            return f64::MAX;
        }
        if self.body.has_air() { 1.6e6 } else { 6.0e5 }
    }
}

/// Someone wants down where the lander can't stand, so it carries them to where it can.
#[derive(Clone, Copy, Debug)]
struct Ferry {
    why: Hint,
    to: DVec3,
    /// A course ended here, so nobody needs to hold the button.
    alone: bool,
    /// The nearest it has been, metres, and seconds since it last got nearer.
    left: f64,
    stuck: f64,
    /// How many spots turned out to be out of reach.
    tried: usize,
}

/// Eye placement for one frame.
#[derive(Clone, Copy, Debug)]
pub struct Eye {
    pub position: DVec3,
    pub rotation: DQuat,
    pub fov_y: f64,
}

/// Something under the crosshair that a held button would fly to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aim {
    /// World position of the place worth looking at.
    Place(DVec3),
    /// Open sky: go back up.
    Orbit,
    /// The other body, seen across space.
    Across { to: usize, center: DVec3 },
}

/// What the screen should say, if anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hint {
    SetCourse,
    ReturnToOrbit,
    StepOut,
    GetIn,
    LiftOff,
    TooSteep,
    Water,
    TakeLift,
}

impl Hint {
    pub const COUNT: usize = 8;
}

#[derive(Clone, Copy, Debug)]
struct Course {
    goal: Goal,
    time: f64,
    /// Remaining distance shrinks by this fraction each second.
    range_rate: f64,
    height_rate: f64,
    /// Straight in from space.
    arriving: bool,
}

#[derive(Clone, Copy, Debug)]
enum Goal {
    /// `way` is the side to come in from.
    Land { landmark: DVec3, landing: DVec3, way: DVec3 },
    Orbit { look_back: DVec3 },
    /// Leave this body and cross to another. Becomes a landing once that one is nearer.
    Cross { to: usize },
}

#[derive(Clone, Copy, Debug)]
struct Lander {
    /// Middle of the skids.
    position: DVec3,
    velocity: DVec3,
    /// Which way the hull points up. Follows the ground once parked.
    up: DVec3,
    heading: DVec3,
    /// Leg compression and its speed.
    sag: DVec2,
}

#[derive(Clone, Copy, Debug)]
struct Walker {
    /// Pull of the body underfoot, metres per second each second.
    gravity: f64,
    /// Under the body, on the ground.
    feet: DVec3,
    velocity: DVec3,
    /// Radius the hips ride on: straight lines between footfalls.
    ride: f64,
    /// 0 to 1 through the current step.
    phase: f64,
    from: f64,
    to: f64,
    left: bool,
    /// A jump asked for in mid-air waits this long for the next footfall.
    spring_up: f64,
    /// Vertical speed while in the air.
    fall: Option<f64>,
    /// In the air by `Player::throw`: sideways speed lasts until landing.
    thrown: bool,
    /// Thrown into deep water and not out of it yet.
    sunk: bool,
    dip: DVec2,
    steps: u32,
    /// How often a foot has come down, after a jump too, and how hard the last time.
    treads: u32,
    tread: f64,
}

#[derive(Clone, Copy, Debug)]
enum Mode {
    Fly,
    Parked,
    Walk(Walker),
    /// Climbing in or out. The eye moves between two known places.
    Climb { walker: Walker, out: bool, time: f64 },
}

#[derive(Clone)]
pub struct Player {
    mode: Mode,
    /// The nearest body. All positions below are from its centre.
    body: usize,
    center: DVec3,
    /// Which way the top of the view points. Straight up near the ground, free in space.
    roof: DVec3,
    /// The view is held level.
    level: bool,
    lander: Lander,
    /// Unit look direction in world space.
    look: DVec3,
    /// Where the course points the view.
    guide: DVec3,
    /// Extra look away from that, yaw and pitch.
    glance: DVec2,
    glance_idle: f64,
    bank: f64,
    /// 0 to 1: leaning in to look at a far place while choosing it.
    zoom: f64,
    course: Option<Course>,
    aim: Option<Aim>,
    held: f64,
    was_acting: bool,
    was_jumping: bool,
    /// Set after a course starts, so the same press does nothing else.
    spent: bool,
    clock: f64,
    /// Whether this landing has already been walked.
    walked: bool,
    /// Named places that can be seen from here, and the clock when that was last worked out.
    sights: Vec<Sight>,
    sighted: f64,
    /// The one looked at from the ground, and for how long.
    wish: Option<Place>,
    wished: f64,
    /// Where the course goes, if it has a name.
    bound: Option<Place>,
    /// Places the player has been to.
    been: Vec<Place>,
    blocked: Option<Hint>,
    /// On the way from ground that can't be stood on to the nearest that can.
    ferry: Option<Ferry>,
    /// When looking for such ground last found none.
    in_vain: f64,
    /// How quickly the view levels out after changing to another body.
    roll: f64,
    /// How far the ship's lift and its car are on their way out, in seconds. Then which of them the player took last, and
    /// which way it goes. While it moves, the walker stays in the cabin as it stands at the hall, and only the eye goes along.
    lifts: [f64; 2],
    line: usize,
    lift_way: f64,
    /// Which world the ship hangs over, or left last, by its place in `Bodies::list`.
    port: usize,
    /// The ship's way to another one, and the seconds since it set off.
    voyage: Option<(Voyage, f64)>,
    /// From the ship's first berth to where it is now. While the ship is the nearest body, everything here is worked
    /// out as if it still lay at that first berth, and only what goes out of `Player` is carried over.
    carry: Option<Carry>,
    /// How far the cabin has carried the eye, in planet space.
    carried: DVec3,
    in_lift: bool,
    /// How strongly a walker in the air is pulled down. 1 is normal, less glides, 0 floats.
    pub pull: f64,
}

impl Player {
    /// In orbit, back along the approach, looking at the landmark.
    pub fn in_orbit(planet: &Planet) -> Self {
        let site = planet.site();
        let landmark = surface_point(planet, site.landmark);
        let away = -tangent(site.landmark - site.landing, site.landing);
        let start = walk_over(site.landing, away, 620_000.0);
        let position = start * (PLANET_RADIUS + ORBIT_HEIGHT);
        let look = (landmark - position).normalize();
        Self {
            mode: Mode::Fly,
            body: PLANET,
            center: DVec3::ZERO,
            roof: start,
            level: true,
            lander: Lander {
                position,
                velocity: DVec3::ZERO,
                up: start,
                heading: tangent(look, start),
                sag: DVec2::ZERO,
            },
            look,
            guide: look,
            glance: DVec2::ZERO,
            glance_idle: 0.0,
            bank: 0.0,
            zoom: 0.0,
            course: None,
            aim: None,
            held: 0.0,
            was_acting: false,
            was_jumping: false,
            spent: false,
            clock: 0.0,
            walked: false,
            sights: Vec::new(),
            sighted: f64::MIN,
            wish: None,
            wished: 0.0,
            bound: None,
            been: Vec::new(),
            blocked: None,
            ferry: None,
            in_vain: f64::MIN,
            roll: 2.0,
            lifts: [0.0; 2],
            line: lift::LIFT,
            lift_way: 0.0,
            port: PLANET,
            voyage: None,
            carry: None,
            carried: DVec3::ZERO,
            in_lift: false,
            pull: 1.0,
        }
    }

    /// In the lander on the planet's landing spot, facing the landmark.
    pub fn at_rest(planet: &Planet) -> Self {
        let mut p = Self::in_orbit(planet);
        let site = planet.site();
        let ahead = tangent(site.landmark, site.landing);
        let ground = Ground::of(planet);
        p.lander.position = parked(&ground, site.landing, ahead).0;
        p.lander.up = ground_normal(&ground, site.landing, SKIDS);
        p.lander.heading = ahead;
        p.look = aim_point(p.lander.position, surface_point(planet, site.landmark), site.landing);
        p.mode = Mode::Parked;
        p
    }

    /// In the lander by the mountain lake, facing the wall across the water.
    pub fn by_the_lake(bodies: &Bodies) -> Self {
        let mut p = Self::in_orbit(&bodies.planet);
        let (lake, wall) = bodies.planet.haven();
        let ground = Ground::of(&*bodies.planet);
        let ahead = tangent(wall, lake);
        p.lander.position = parked(&ground, lake, ahead).0;
        p.lander.up = ground_normal(&ground, lake, SKIDS);
        p.lander.heading = ahead;
        p.look = (ahead + lake * 0.1).normalize();
        p.mode = Mode::Parked;
        p
    }

    /// In the lander anywhere above the planet, for tests and shortcuts.
    pub fn flying(bodies: &Bodies, position: DVec3, look: DVec3) -> Self {
        let mut p = Self::in_orbit(&bodies.planet);
        p.lander.position = position;
        p.look = look;
        p
    }

    /// Let the clock run on without the player, for tests.
    #[cfg(test)]
    pub fn pass_time(&mut self, seconds: f64) {
        self.clock += seconds;
    }

    /// Put the lander somewhere in planet space, for tests.
    #[cfg(test)]
    pub fn place_lander(&mut self, position: DVec3) {
        self.lander.position = position - self.center;
        self.lander.velocity = DVec3::ZERO;
    }

    /// Put the player on foot at a place, for tests and shortcuts.
    pub fn on_foot(planet: &Planet, dir: DVec3, look: DVec3) -> Self {
        let mut p = Self::in_orbit(planet);
        let ground = Ground::of(planet);
        let heading = tangent(look, dir);
        let parked = walk_over(dir, -heading, 7.0);
        p.lander.position = parked * (ground.radius() + ground.height(parked));
        p.lander.up = ground_normal(&ground, parked, SKIDS);
        p.lander.heading = heading;
        p.look = look.normalize();
        p.mode = Mode::Walk(Walker::standing(&ground, dir));
        p
    }

    /// Send a walker through the air at `velocity`, metres per second in planet space.
    /// Works from the ground and in mid-air, and does nothing unless on foot.
    pub fn throw(&mut self, velocity: DVec3) {
        let Mode::Walk(w) = &mut self.mode else { return };
        let up = w.feet.normalize();
        let rise = velocity.dot(up);
        w.velocity = velocity - up * rise;
        w.fall = Some(rise);
        w.thrown = true;
        // In the air the eye follows the feet, on the ground the hips. Ease from one to the other.
        w.dip.x += w.ride - w.feet.length();
        w.ride = w.feet.length();
    }

    pub fn step(&mut self, world: &World, controls: &Controls, dt: f64) {
        self.sail(world.bodies, dt);
        self.choose_body(world);
        let index = self.body;
        let bodies = world.bodies.list();
        let drawn = |dir| world.drawn.and_then(|f| f(index, dir));
        let ground = &Ground { body: &*bodies[index], drawn: Some(&drawn), trunks: world.trunks, below: SKY };
        let pressed = controls.act && !self.was_acting;
        let jump = controls.jump && !self.was_jumping;
        self.was_acting = controls.act;
        self.was_jumping = controls.jump;
        if !controls.act {
            self.spent = false;
            self.held = 0.0;
        }
        self.clock += dt;
        self.blocked = None;
        // Choosing a place far below draws the eye in. Setting off lets it back out.
        let far = self.lander.position.length() - ground.radius() > 60_000.0;
        let choosing = match self.course {
            Some(c) => matches!(c.goal, Goal::Land { .. }) && c.time < 3.5,
            None => self.held > 0.0 && matches!(self.aim, Some(Aim::Place(_))),
        };
        let (wanted, ease) = if choosing && far { (1.0, 1.0) } else { (0.0, 2.6) };
        self.zoom += (wanted - self.zoom) * (1.0 - (-dt / ease).exp());
        // Even substeps keep fast flight and footsteps stable at low frame rates.
        let n = (dt * 90.0).ceil().max(1.0);
        // Turning slows with the narrower view, so aim stays steady.
        let part = Controls { look: controls.look / n * (1.0 - 0.6 * self.zoom), ..*controls };
        for i in 0..n as usize {
            let first = i == 0;
            let place = if let Mode::Walk(w) = &self.mode { w.feet } else { self.lander.position };
            let ground = &Ground { below: place.length() - ground.radius(), ..*ground };
            self.substep(world.bodies, ground, &part, pressed && first, jump && first, dt / n);
        }
        self.look_about(world, ground, dt);
        self.aim = match &self.mode {
            Mode::Fly if self.course.is_none() => self.look_for_place(world.bodies, ground),
            Mode::Walk(_) => self.look_for_globe(world.bodies),
            _ => None,
        };
        self.choose_course(world.bodies, controls, dt);
    }

    /// Move the ship on, if it is on its way.
    fn sail(&mut self, bodies: &Bodies, dt: f64) {
        let Some((course, time)) = &mut self.voyage else { return };
        *time += dt;
        let now = course.pose(*time);
        if *time >= voyage::SECONDS {
            self.port = course.to;
            self.voyage = None;
        }
        // Back at the first berth nothing has to be carried anywhere.
        let still = self.voyage.is_none() && self.port == PLANET;
        self.carry = (!still).then_some(Carry { home: bodies.ship.berth, now });
    }

    /// Send the ship to another world.
    pub fn set_sail(&mut self, bodies: &Bodies, to: usize) {
        if self.voyage.is_none() && to != self.port && to < SHIP {
            self.voyage = Some((bodies.voyage(self.port, to), 0.0));
        }
    }

    /// Have the ship over another world from the start.
    #[cfg(test)]
    pub fn moor(&mut self, bodies: &Bodies, port: usize) {
        self.port = port;
        self.been.push(Place::Ship);
        self.carry = Some(Carry { home: bodies.ship.berth, now: bodies.anchors[port] });
    }

    pub fn sailing(&self) -> bool {
        self.voyage.is_some()
    }

    /// Seconds since the ship set off, while it is on its way.
    pub fn sailing_for(&self) -> f64 {
        self.voyage.as_ref().map_or(0.0, |(_, time)| *time)
    }

    /// What the ship is doing right now, for whoever draws it.
    pub fn ship(&self) -> State {
        let state = match &self.voyage {
            Some((course, time)) => State::under_way(course, *time),
            None => State { now: self.carry.map(|c| c.now), from: self.port, to: self.port, ..Default::default() },
        };
        State { lifts: self.lifts, ..state }
    }

    /// A place worked out here, in planet space.
    fn out(&self, place: DVec3) -> DVec3 {
        self.carry.filter(|_| self.body == SHIP).map_or(place, |c| c.out(place))
    }

    /// A place worked out here, as it counts aboard.
    fn aboard(&self, place: DVec3) -> DVec3 {
        self.carry.filter(|_| self.body != SHIP).map_or(place, |c| c.back(place))
    }

    /// Measure from whichever body is closest. Only flight goes far enough to change it.
    fn choose_body(&mut self, world: &World) {
        // Under way the ship takes along whoever flies beside it.
        if self.body == SHIP && self.voyage.is_some() {
            return;
        }
        let here = self.center + self.lander.position;
        let (position, aboard) = (self.out(here), self.aboard(here));
        let list = world.bodies.list();
        let away = |i: &usize| list[*i].away(if *i == SHIP { aboard } else { position });
        let nearest = (0..list.len()).min_by(|a, b| away(a).total_cmp(&away(b))).unwrap();
        // On the way to somewhere else, only the ship's walls matter.
        let passing = self.course.is_some_and(|c| !matches!(c.goal, Goal::Cross { to: SHIP }));
        if nearest == SHIP && passing && away(&SHIP) > 2_500.0 {
            return;
        }
        if nearest == self.body || !matches!(self.mode, Mode::Fly) {
            return;
        }
        // The ship lies at an angle to the planet, so coming alongside turns the view a long way. Gently, then.
        self.roll = if self.body == SHIP || nearest == SHIP { 0.6 } else { 2.0 };
        if let Some(carry) = self.carry.filter(|_| self.body == SHIP || nearest == SHIP) {
            let turn = if nearest == SHIP { carry.turn().inverse() } else { carry.turn() };
            for way in [&mut self.look, &mut self.roof, &mut self.guide, &mut self.lander.velocity, &mut self.lander.heading] {
                *way = turn * *way;
            }
        }
        self.body = nearest;
        self.center = list[nearest].center();
        self.lander.position = if nearest == SHIP { aboard } else { position } - self.center;
        self.lander.up = self.lander.position.normalize();
        self.level = false;
        // A crossing turns into a landing. Anything else was about the body left behind.
        self.course = match self.course {
            // The last stretch goes on to the gate, and in from there is up to the player.
            Some(Course { goal: Goal::Cross { to: SHIP }, .. }) if nearest == SHIP => self.course,
            Some(Course { goal: Goal::Cross { to }, time, .. }) if to == nearest => {
                let ground = Ground::of(&*list[nearest]);
                let (landmark, landing) = (ground.body.facing(), ground.body.landing());
                let landing = landing_course(&ground, self.lander.position, landmark, landing, ARRIVING_PACE);
                Some(Course { time, arriving: true, ..landing })
            }
            // Past one body on the way to another.
            Some(Course { goal: Goal::Cross { .. }, .. }) => self.course,
            _ => None,
        };
    }

    /// Hold the view level near the ground and let it float in space.
    fn steady(&mut self, ground: &Ground, up: DVec3, dt: f64) {
        let height = self.lander.position.length() - ground.radius();
        let free = ground.free_height();
        if self.level {
            self.roof = up;
            self.level = height < free;
            return;
        }
        let ahead = if self.course.is_some() { self.guide } else { self.look };
        let pull = 1.0 - smooth((height - free * 0.5) / (free * 2.0));
        let follow = (1.0 - pull) * (1.0 - (-dt * 4.0).exp());
        let roof = self.roof.lerp(tangent(self.roof, ahead), follow);
        self.roof = roof.lerp(up, 1.0 - (-dt * pull * self.roll).exp()).normalize_or(up);
        // Close enough to level that nobody can see it click into place.
        self.level = height < free * 0.5 && self.roof.dot(up) > 0.999_999;
        if self.level {
            self.roof = up;
        }
    }

    fn substep(&mut self, bodies: &Bodies, ground: &Ground, c: &Controls, pressed: bool, jump: bool, dt: f64) {
        match self.mode {
            Mode::Fly => self.fly(bodies, ground, c, dt),
            Mode::Parked => {
                self.settle(ground, dt);
                self.turn(c.look, self.lander.position.normalize());
                if pressed {
                    let door = self.door(ground);
                    self.spent = true;
                    self.mode = Mode::Climb { walker: Walker::standing(ground, door), out: true, time: 0.0 };
                } else if c.climb > 0.25 && !c.act {
                    self.lander.sag = DVec2::ZERO;
                    self.mode = Mode::Fly;
                }
            }
            Mode::Climb { walker, out, time } => {
                self.settle(ground, dt);
                self.turn(c.look, self.lander.position.normalize());
                let time = time + dt;
                self.mode = match (time >= CLIMB_SECONDS, out) {
                    (false, _) => Mode::Climb { walker, out, time },
                    (true, true) => {
                        self.walked = true;
                        Mode::Walk(walker)
                    }
                    (true, false) => Mode::Parked,
                };
            }
            Mode::Walk(mut walker) => {
                let before = walker.feet.normalize();
                walker.step(ground, c, self.look, jump, self.pull, dt);
                let called = self.lift_waits(&walker, &bodies.ship).filter(|_| pressed);
                if let Some(line) = called {
                    self.spent = true;
                    self.line = line;
                    let away = self.lift() > 0.0;
                    if away {
                        walker.shift(-bodies.ship.lift_offset(line, self.lift()));
                    }
                    self.lift_way = if away { -1.0 } else { 1.0 };
                }
                if self.lift_way != 0.0 {
                    self.ride(&mut walker, &bodies.ship, dt);
                }
                self.carried = if self.riding() { bodies.ship.lift_offset(self.line, self.lift()) } else { DVec3::ZERO };
                self.in_lift = self.lift_waits(&walker, &bodies.ship).is_some();
                self.look = carry(self.look, before, walker.feet.normalize());
                self.turn(c.look, walker.feet.normalize());
                self.mode = if pressed && called.is_none() && self.lift_way == 0.0 && self.near_door(&walker) {
                    self.spent = true;
                    Mode::Climb { walker, out: false, time: 0.0 }
                } else {
                    Mode::Walk(walker)
                };
            }
        }
    }

    // Flying ---------------------------------------------------------------

    fn fly(&mut self, bodies: &Bodies, ground: &Ground, c: &Controls, dt: f64) {
        let up = self.lander.position.normalize();
        // Skids up to the ground: the only distance that matters when landing.
        let detail = (self.lander.position.length() - ground.radius()).abs() * 0.001;
        let detail = if detail < 1.0 { 0.0 } else { detail };
        let above = (self.lander.position.length() - ground.floor(self.lander.position, detail)).max(0.0);
        // The ship slows everyone who comes near it.
        let hull = ground.body.hull();
        let middle = self.center + self.lander.position + up * HULL_MIDDLE;
        let mut beside = bodies.ship.distance(self.aboard(middle));
        if hull.is_some() {
            beside = beside.min(bodies.ship.tender_gap(middle, self.clock));
        }
        let beside = beside - HULL_RADIUS;
        let beside = beside.max(0.0) * 0.65;
        let clear = above.min(beside * (1.0 + beside / 20_000.0));
        if c.cancel {
            self.course = None;
        }
        let steers = c.travel != DVec2::ZERO || c.climb > 0.1 || c.cancel || self.course.is_some();
        self.ferry = self.ferry.filter(|f| !steers && (f.alone || c.climb < -0.1));

        let look_before = self.look;
        self.steady(ground, up, dt);
        let roof = if self.level { up } else { self.roof };
        let mut wanted = match self.course {
            Some(mut course) => {
                course.time += dt;
                let v = self.follow(bodies, ground, &course, c, clear, up, dt);
                self.course = (!self.finished(bodies, ground, &course)).then_some(course);
                v
            }
            None => {
                self.turn_view(c.look, up);
                let roof = if self.level { up } else { self.roof };
                let right = self.look.cross(roof).normalize();
                let wish = self.look * c.travel.y + right * c.travel.x + roof * c.climb;
                wish.clamp_length_max(1.0) * if hull.is_some() { ship_speed(clear) } else { top_speed(clear) } * if c.fast { 2.2 } else { 1.0 }
            }
        };

        if let Some(mut f) = self.ferry {
            let left = ground.arc(up, f.to);
            f.stuck += dt;
            if left < f.left - 0.5 {
                (f.left, f.stuck) = (left, 0.0);
            }
            self.blocked = Some(f.why);
            // Right above the spot it should only be a moment.
            self.ferry = if f.stuck > if left < 1.0 { 1.2 } else { 2.5 } { self.find_ferry(ground, up, f.why, f.alone, f.tried + 1) } else { Some(f) };
            // Low over the ground, and down at the end.
            let height = if left > 5.0 { 2.0 + left * 0.01 } else { 0.0 };
            wanted = tangent(f.to, up) * (left * 0.35).clamp(1.2, 35.0 + left * 0.015) + up * ((height - above) * 1.5).clamp(-40.0, 6.0);
        }

        // Under way nobody gets so far from the ship that it could leave them behind.
        if self.voyage.is_some() && hull.is_some() {
            let off = middle - bodies.ship.berth.position;
            let away = off.normalize_or(up);
            wanted -= away * (wanted.dot(away) - (LEASH - off.length()) * 0.5).max(0.0);
        }

        // Sinking slows with height, so the last metres are always gentle.
        let sink = -wanted.dot(up);
        let gentle = 0.36 * above + 0.45;
        if sink > gentle {
            wanted += up * (sink - gentle);
        }
        if above < 30.0 && c.climb < 0.1 && self.course.is_none() && self.ferry.is_none() {
            let side = wanted - up * wanted.dot(up);
            wanted -= side * (1.0 - smooth(above / 30.0)) * 0.5;
        }

        // In space the lander coasts: it takes a while to gather way and to lose it.
        let coast = 1.6 * smooth((clear - 1.0e6) / 5.0e6);
        let ease = if self.course.is_some() { 0.5 } else { 0.45 } + coast;
        let mut v = self.lander.velocity.lerp(wanted, 1.0 - (-dt / ease).exp());
        if hull.is_none() {
            v = self.stay_above(ground, v, up);
        }
        self.lander.velocity = v;
        let mut moved = self.lander.position + v * dt;
        if let Some(hull) = hull {
            let middle = self.center + moved + up * HULL_MIDDLE;
            let push = hull.keep_out(middle, HULL_RADIUS, self.clock) - middle;
            // Off the wall, and no further into it.
            moved += push;
            v -= push.normalize_or_zero() * v.dot(push.normalize_or_zero()).min(0.0);
            self.lander.velocity = v;
        } else {
            let push = ground.keep_off(moved) - moved;
            moved += push;
            v -= push.normalize_or_zero() * v.dot(push.normalize_or_zero()).min(0.0);
            self.lander.velocity = v;
            if push.length() > 0.01 && above < 100.0 && c.climb < -0.1 {
                self.blocked = Some(Hint::TooSteep);
                if self.ferry.is_none() {
                    self.ferry = self.find_ferry(ground, up, Hint::TooSteep, false, 0);
                }
            }
        }
        let mut new_up = moved.normalize();
        let mut new_floor = ground.floor(moved, detail);
        // On a mountain the ground is near however high it is.
        if detail > 0.0 && moved.length() - new_floor < 60.0 + 10.0 * detail {
            new_floor = ground.floor(moved, 0.0);
        }
        if ground.buried(new_up, moved.length() - ground.radius()).is_some_and(|deep| deep > 0.0) && new_floor > moved.length() + 30.0 {
            // Rock overhead: stay where there was room.
            moved = self.lander.position;
            (new_up, new_floor) = (up, ground.floor(moved, detail).min(moved.length()));
            self.lander.velocity = DVec3::ZERO;
        }
        self.lander.position = new_up * moved.length().clamp(new_floor, FARTHEST);
        // Near the ground the world turns under the lander. In space it does not.
        if self.level {
            self.lander.velocity = carry(self.lander.velocity, up, new_up);
            self.look = carry(self.look, up, new_up);
            self.guide = carry(self.guide, up, new_up);
        }
        self.lander.up = if self.level { new_up } else { self.roof };
        self.lander.heading = tangent(self.look, self.lander.up);

        // Lean into turns.
        let roof = if self.level { new_up } else { roof };
        let turned = signed_yaw(look_before, self.look, roof) / dt;
        let side = v.dot(self.look.cross(roof).normalize()) / top_speed(clear).max(1.0);
        let lean = (turned * 0.22 - side * 0.09).clamp(-0.22, 0.22) * smooth(clear / 25.0);
        self.bank += (lean - self.bank) * (1.0 - (-dt / 0.45).exp());

        let clear = self.lander.position.length() - new_floor;
        let slide = (v - new_up * v.dot(new_up)).length();
        if clear < 0.03 && v.dot(new_up) < 0.05 && slide < 4.0 {
            self.touch_down(ground, new_up, c);
        }
    }

    /// Look ahead along the path and climb early enough to clear what is there.
    fn stay_above(&self, ground: &Ground, mut v: DVec3, up: DVec3) -> DVec3 {
        let along = v - up * v.dot(up);
        let speed = along.length();
        if speed < 2.0 {
            return v;
        }
        let r = self.lander.position.length();
        for ahead in [0.4, 0.9, 1.6, 2.6] {
            let reach = speed * ahead;
            let dir = (self.lander.position + along * ahead).normalize();
            let margin = (speed * 0.22).min(60.0) * (ahead / 2.6);
            let need = ground.radius() + ground.top(dir, reach * 0.05) + margin;
            let climb = (need - r) / ahead;
            let rising = v.dot(up);
            if climb > rising && need > r - margin {
                v += up * (climb - rising);
            }
        }
        v
    }

    fn touch_down(&mut self, ground: &Ground, up: DVec3, c: &Controls) {
        let normal = ground_normal(ground, up, SKIDS);
        let slope = (1.0 - normal.dot(up).powi(2)).max(0.0).sqrt() / normal.dot(up);
        self.blocked = if ground.depth(up) > 0.3 {
            Some(Hint::Water)
        } else if slope > LANDABLE || beside_wall(ground, up) {
            Some(Hint::TooSteep)
        } else {
            None
        };
        if let Some(why) = self.blocked {
            // Nothing more to come of a course that ends here.
            let alone = self.course.take().is_some();
            if self.ferry.is_none() && (alone || c.climb < -0.1) {
                self.ferry = self.find_ferry(ground, up, why, alone, 0);
            }
            return;
        }
        if c.climb > 0.1 {
            return;
        }
        let impact = self.lander.velocity.dot(up).min(0.0);
        self.lander.velocity = DVec3::ZERO;
        self.lander.sag = dvec2(0.0, impact);
        self.course = None;
        self.ferry = None;
        self.glance = DVec2::ZERO;
        self.walked = false;
        self.mode = Mode::Parked;
    }

    /// The nearest dry ground that is flat enough and clear of rock, within thirty kilometres, leaving out the first few.
    fn find_ferry(&mut self, ground: &Ground, up: DVec3, why: Hint, alone: bool, tried: usize) -> Option<Ferry> {
        if self.clock - self.in_vain < 3.0 {
            return None;
        }
        let (a, b) = (up.any_orthonormal_vector(), up.cross(up.any_orthonormal_vector()));
        let good = |dir: &DVec3| {
            let level = |reach| ground_normal(ground, *dir, reach).dot(*dir) > 0.93;
            // Room to come down a step beside it, too.
            let free = |dir: DVec3| {
                let stands = dir * (ground.radius() + ground.height(dir));
                ground.keep_off(stands).distance(stands) < 0.01
            };
            ground.depth(*dir) < 0.3 && level(SKIDS) && level(4.0) && !beside_wall(ground, *dir) && free(*dir) && [a, -a, b, -b].iter().all(|way| free(ground.over(*dir, *way, 0.8)))
        };
        let spots = (0..312).map(|i| {
            let turn = i as f64 * 2.399_963;
            ground.over(up, a * turn.cos() + b * turn.sin(), 3.0 * 1.03f64.powi(i))
        });
        let to = spots.filter(good).nth(tried * 3);
        if to.is_none() {
            self.in_vain = self.clock;
        }
        to.map(|to| Ferry { why, to, alone, left: f64::MAX, stuck: 0.0, tried })
    }

    /// Legs compress, the hull leans to the ground, then everything is still.
    fn settle(&mut self, ground: &Ground, dt: f64) {
        let l = &mut self.lander;
        let up = l.position.normalize();
        let rest = ground.radius() + seat(ground, up, l.heading);
        let r = l.position.length();
        l.position = up * (r + (rest - r) * (1.0 - (-dt / 0.35).exp()));
        l.up = l.up.lerp(ground_normal(ground, up, SKIDS), 1.0 - (-dt / 0.45).exp()).normalize();
        l.sag = spring(l.sag, 5.0, 0.55, dt);
        self.bank *= (-dt / 0.3).exp();
    }

    // Courses --------------------------------------------------------------

    /// Keep track of which named places can be seen, a few times a second.
    fn look_about(&mut self, world: &World, ground: &Ground, dt: f64) {
        let bodies = world.bodies;
        if self.course.is_some() {
            self.sighted = f64::MIN;
            self.wish = None;
            return;
        }
        let eye = self.own_eye().position;
        if self.clock - self.sighted > 0.25 {
            self.sighted = self.clock;
            if matches!(self.mode, Mode::Parked) || self.body == SHIP {
                for place in Place::all() {
                    if place != Place::Home && place.is_at(bodies, self.body, eye) && !self.been.contains(&place) {
                        self.been.push(place);
                    }
                }
            }
            // On foot, leaves and the lander itself get in the way.
            let hull = (self.center + self.lander.position + self.lander.up * HULL_MIDDLE, HULL_RADIUS);
            let hull = Some(&hull).filter(|_| matches!(self.mode, Mode::Walk(_)));
            let leaves = world.leaves.iter().filter(|_| !matches!(self.mode, Mode::Fly));
            let screens: Vec<_> = leaves.chain(hull).map(|(at, radius)| (eye - *at, *radius)).collect();
            let open = |place: &Place| {
                let toward = (self.stands(bodies, *place) - eye).normalize();
                !screens.iter().any(|(from, radius)| ray_to_sphere(*from, toward, *radius).is_some_and(|t| t > 0.0))
            };
            let seen = Place::all().filter(open).filter(|p| self.can_see(bodies, ground, *p, eye));
            self.sights = seen.map(|place| self.sight(bodies, place, eye)).collect();
        }
        // On the ground a look at a far place is a wish.
        let wish = if matches!(self.mode, Mode::Fly) {
            None
        } else {
            let off = |s: &Sight| self.look.angle_between(s.at - eye) - GLANCE.max(self.reach(bodies, s.place, eye));
            let away = |s: &&Sight| !s.place.is_at(bodies, self.body, eye) && self.is_new(s.place);
            self.sights.iter().filter(away).filter(|s| off(s) < 0.0).min_by(|a, b| off(a).total_cmp(&off(b))).map(|s| s.place)
        };
        self.wished = if wish == self.wish { self.wished + dt } else { 0.0 };
        self.wish = wish;
    }

    /// Where a place is right now, in planet space. Only the ship ever moves.
    fn stands(&self, bodies: &Bodies, place: Place) -> DVec3 {
        match self.carry {
            Some(carry) if place == Place::Ship => carry.now.position,
            _ => place.position(bodies),
        }
    }

    /// Whether to point a place out: never visited, and near enough to be more than a speck. The ship is that until someone
    /// has been aboard. From then on it is the way home, from every world it does not hang over.
    fn is_new(&self, place: Place) -> bool {
        self.been.contains(&place) == (place == Place::Ship && self.body != self.port)
    }

    fn sight(&self, bodies: &Bodies, place: Place, eye: DVec3) -> Sight {
        let round = matches!(place, Place::Moon | Place::Ember | Place::Home);
        Sight { place, at: self.stands(bodies, place), wide: if round { self.reach(bodies, place, eye) - 0.02 } else { 0.0 } }
    }

    /// How far from its middle a look still means a place, radians.
    fn reach(&self, bodies: &Bodies, place: Place, eye: DVec3) -> f64 {
        match place {
            Place::Spot(_) => 0.09,
            // Over another world it is a speck in front of that world, which is what a glance means then.
            Place::Ship => if self.body == self.port { 0.09 } else { 0.012 },
            _ => {
                let world = &bodies.list()[place.world().unwrap_or(PLANET)];
                (world.radius() / world.center().distance(eye)).min(1.0).asin() + 0.02
            }
        }
    }

    /// Whether a place is in sight and can be flown to from here.
    fn can_see(&self, bodies: &Bodies, ground: &Ground, place: Place, eye: DVec3) -> bool {
        let to = self.stands(bodies, place) - eye;
        let toward = to.normalize();
        if self.body == SHIP {
            // A crossing to the planet ends in the usual landing. The other places there have to be chosen from above.
            // Once the ship has been moved, the way out leads through its new neighbourhood first.
            return self.carry.is_none() && matches!(place, Place::HORN | Place::Moon | Place::Ember) && bodies.ship.lets_go(eye, toward);
        }
        // From another world, a place on the planet is too small to tell from the planet.
        let here = match place {
            Place::Spot(i) => self.body == PLANET && (eye - self.center).length() - ground.radius() < SPOTS[i].below,
            Place::Ship => true,
            _ => place.world() != Some(self.body),
        };
        if !here {
            return false;
        }
        let from = eye - self.center;
        if ray_to_sphere(from, toward, ground.radius()).is_some_and(|t| t < to.length() * 0.98) {
            return false;
        }
        let mut worlds = bodies.list().into_iter().filter(|b| b.hull().is_none());
        if place == Place::Ship && worlds.any(|b| ray_to_sphere(eye - b.center(), toward, b.radius()).is_some_and(|t| t < to.length())) {
            return false;
        }
        // Mountains hide what is low in the sky.
        let mut far = 40.0;
        while far < to.length() * 0.97 && far < 400_000.0 {
            let at = from + toward * far;
            let height = at.length() - ground.radius();
            if height > 13_000.0 && toward.dot(at) > 0.0 {
                break;
            }
            if ground.body.height(at.normalize(), far * 0.02) > height {
                return false;
            }
            far *= 1.06;
        }
        true
    }

    fn choose_course(&mut self, bodies: &Bodies, c: &Controls, dt: f64) {
        let (Some(aim), true, false) = (self.aim, c.act, self.spent) else { return };
        self.held += dt;
        if self.held >= HOLD_SECONDS {
            self.spent = true;
            self.held = 0.0;
            match (&self.mode, aim) {
                (Mode::Walk(_), Aim::Across { to, .. }) => self.set_sail(bodies, to),
                _ => self.set_course(bodies, aim),
            }
        }
    }

    /// The other worlds hang over the table at the helm. Whichever is looked at from close by is where the ship would go.
    fn look_for_globe(&self, bodies: &Bodies) -> Option<Aim> {
        if self.body != SHIP || self.voyage.is_some() {
            return None;
        }
        let eye = self.own_eye().position;
        let looks = |i: usize| {
            let (place, radius) = GLOBES[i];
            let place = bodies.ship.berth.outside(place.as_dvec3());
            let far = place.distance(eye);
            let off = self.look.angle_between(place - eye) - radius as f64 / far;
            (i != self.port && far < 3.6 && off < 0.05).then_some((off, Aim::Across { to: i, center: self.out(place) }))
        };
        (0..GLOBES.len()).filter_map(looks).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, aim)| aim)
    }

    /// What a held button would pick right now.
    fn look_for_place(&self, bodies: &Bodies, ground: &Ground) -> Option<Aim> {
        if self.body == SHIP {
            let eye = self.own_eye().position;
            let off = |s: &&Sight| self.look.angle_between(s.at - eye) - self.reach(bodies, s.place, eye);
            let near = self.sights.iter().filter(|s| off(s) < 0.0).min_by(|a, b| off(a).total_cmp(&off(b)))?;
            return Some(match near.place.world() {
                Some(to) => Aim::Across { to, center: near.at },
                None => Aim::Place(near.at),
            });
        }
        let eye = self.lander.position;
        let up = eye.normalize();
        let radius = ground.radius();
        let height = eye.length() - radius;
        // What stands far off is small, so a glance near it is enough. Of several, the one looked at most exactly is meant.
        let off = |at: DVec3| self.look.angle_between(at - self.center - eye);
        let choice = |s: &Sight| match s.place {
            Place::Ship => Aim::Across { to: SHIP, center: s.at },
            _ => Aim::Place(s.at),
        };
        let mut near: Vec<(f64, Aim)> = (self.sights.iter())
            .filter(|s| matches!(s.place, Place::Spot(_) | Place::Ship))
            .filter(|s| off(s.at) < self.reach(bodies, s.place, self.center + eye))
            .map(|s| (off(s.at), choice(s)))
            .collect();
        if self.body != PLANET {
            let landmark = ground.point(ground.body.landmark());
            let hidden = ray_to_sphere(eye, (landmark - eye).normalize(), radius).is_some_and(|t| t < landmark.distance(eye) * 0.98);
            near.extend((!hidden).then(|| (off(self.center + landmark), Aim::Place(self.center + landmark))));
        }
        if let Some(best) = near.iter().filter(|n| n.0 < 0.09).min_by(|a, b| a.0.total_cmp(&b.0)) {
            return Some(best.1);
        }
        // Some places are wide. From high up a look at any part of one means it.
        if height > 60_000.0
            && let Some(t) = ray_to_sphere(eye, self.look, radius)
        {
            let hit = (eye + self.look * t).normalize();
            let beside = |s: &&Sight| s.place.spot().map(|spot| (ground.arc(hit, s.at.normalize()), spot.wide)).filter(|(far, wide)| far < wide);
            let best = self.sights.iter().filter(|s| beside(s).is_some()).min_by(|a, b| off(a.at).total_cmp(&off(b.at)));
            if let Some(s) = best {
                return Some(Aim::Place(s.at));
            }
        }
        // The other body, when it is not behind this one.
        for (i, other) in bodies.list().iter().enumerate().filter(|(_, b)| b.hull().is_none()) {
            let to = other.center() - self.center - eye;
            let reach = (other.radius() / to.length()).asin() + 0.02;
            if i != self.body
                && self.sees(Place::of_world(i))
                && self.look.dot(to.normalize()) > reach.cos()
                && ray_to_sphere(eye, self.look, radius).is_none()
            {
                return Some(Aim::Across { to: i, center: other.center() });
            }
        }
        if let Some(t) = ray_to_sphere(eye, self.look, radius) {
            let hit = (eye + self.look * t).normalize();
            let place = ground.point(hit);
            return (height > 300.0 && ground.body.surface(hit, 200.0).water < ground.body.height(hit, 200.0))
                .then_some(Aim::Place(self.center + place));
        }
        (self.look.dot(up) > 0.35 && height < ground.orbit() * 0.7).then_some(Aim::Orbit)
    }

    pub fn set_course(&mut self, bodies: &Bodies, aim: Aim) {
        let list = bodies.list();
        let ground = &Ground::of(&*list[self.body]);
        let position = self.lander.position;
        let up = position.normalize();
        self.glance = DVec2::ZERO;
        self.guide = self.look;
        self.bound = self.called(bodies, aim);
        // From the ship the way to anywhere on the planet starts with the planet.
        let aim = if self.body == SHIP && matches!(aim, Aim::Place(_)) { Aim::Across { to: PLANET, center: DVec3::ZERO } } else { aim };
        self.course = Some(match aim {
            Aim::Orbit => {
                let ridge = bodies.planet.site().landmark;
                Course {
                    // Leaving the site, the ridge is what falls away below.
                    goal: Goal::Orbit {
                        look_back: if self.body == PLANET && ground.arc(up, ridge) < 40_000.0 {
                            ground.point(ridge)
                        } else {
                            position + tangent(self.look, up) * 4_000.0
                        },
                    },
                    time: 0.0,
                    range_rate: 0.0,
                    height_rate: 0.145,
                    arriving: false,
                }
            }
            Aim::Across { to, .. } => {
                Course { goal: Goal::Cross { to }, time: 0.0, range_rate: 0.0, height_rate: 0.23, arriving: false }
            }
            Aim::Place(place) => {
                let place = place - self.center;
                let near = ground.arc(place.normalize(), ground.body.landmark()) < 100.0;
                let chosen = |s: &&Spot| ground.arc(place.normalize(), (s.look)(&bodies.planet)) < 100.0;
                if self.body == PLANET && let Some(spot) = SPOTS.iter().find(chosen) {
                    let landing = spot.land.map_or_else(|| find_landing(ground, place, position), |land| land(&bodies.planet));
                    let landmark = if ground.arc(place.normalize(), landing) < 100.0 { outlook(ground, landing) } else { place };
                    let mut course = landing_course(ground, position, landmark, landing, LANDING_PACE);
                    if let (Goal::Land { way, .. }, Some((ahead, right))) = (&mut course.goal, spot.from) {
                        let onward = tangent(landmark, landing);
                        *way = (onward * ahead + onward.cross(landing) * right).normalize();
                    }
                    self.course = Some(course);
                    return;
                }
                let landing = if near { ground.body.landing() } else { find_landing(ground, place, position) };
                // On the moon it is the planet in the sky that is worth facing.
                let landmark = if self.body == MOON { ground.body.facing() } else { place };
                landing_course(ground, position, landmark, landing, LANDING_PACE)
            }
        });
    }

    fn finished(&self, bodies: &Bodies, ground: &Ground, course: &Course) -> bool {
        if let Goal::Cross { to: SHIP } = course.goal {
            return bodies.ship.berth.outside(bodies.ship.gate).distance(self.aboard(self.center + self.lander.position)) < 60.0;
        }
        matches!(course.goal, Goal::Orbit { .. })
            && self.lander.position.length() - ground.radius() > ground.orbit() * 0.985
    }

    /// Velocity that follows the course, plus whatever the player adds.
    #[allow(clippy::too_many_arguments)]
    fn follow(
        &mut self,
        bodies: &Bodies,
        ground: &Ground,
        course: &Course,
        c: &Controls,
        clear: f64,
        up: DVec3,
        dt: f64,
    ) -> DVec3 {
        let position = self.lander.position;
        let roof = if self.level { up } else { self.roof };
        let start = smooth(course.time / 5.0);
        let (velocity, target, pace) = match course.goal {
            Goal::Land { landmark, landing, way } => {
                let base = ground.radius() + ground.body.height(landing, 0.0);
                let height = (position.length() - base).max(0.0);
                let range = ground.arc(up, landing);
                // Swing in from the side that puts the landmark behind the landing. Close by,
                // curl round to the open side and drop onto the spot from there.
                let onward = tangent(landmark - landing * landmark.dot(landing), landing);
                let from = tangent(up - landing * up.dot(landing), landing);
                let round = 1.0 - smooth((from.dot(way) - 0.86) / 0.13);
                let aside = way * OPENING * round * smooth((height - 25.0) / 50.0);
                let gate = aside - onward * range * 0.45 * smooth((range - 150.0) / 400.0);
                // Never so far out that it would circle there.
                let wide = if landing == ground.body.landing() { ground.body.swing_out().min(range * 0.7) } else { 0.0 };
                let gate = gate + landing.cross(onward) * wide * smooth((range - 2_500.0) / 11_000.0);
                let gate = ground.over(landing, gate.normalize_or(way), gate.length());
                let towards = if range > 1.0 { tangent(gate - up * gate.dot(up), up) } else { DVec3::ZERO };
                // The last stretch closes faster, so the lander arrives rather than hovers.
                let near = 1.0 - smooth((height - 15.0) / 120.0);
                let along = range * (course.range_rate + near * 0.22);
                let down = height * (course.height_rate + near * 0.2) + 0.5;
                // Hold height until the spot is close enough to drop onto.
                let hold = smooth(1.6 - range / (height * 6.0 + 12.0));
                // Stay over the treetops until the open side is reached.
                let near_trees = if self.body == PLANET { smooth((range - 25.0) / 85.0) } else { 0.0 };
                let above = smooth((height - TREETOPS * near_trees) / 25.0);
                let hold = hold * (1.0 + (above - 1.0) * smooth(near_trees * 3.0));
                let pace = (along.hypot(down)).max(4.0);
                // Coming in from space both could ask for more than the lander has.
                let limit = if course.arriving && clear > 10_000.0 { (top_speed(clear) / pace).min(1.0) } else { 1.0 };
                let target = aim_point(position, landmark, up);
                let target = if self.body == PLANET && !course.arriving {
                    target
                } else {
                    // Watch the ground come up, then turn to what stands over it.
                    let low = 1.0 - smooth((height - 1_200.0) / 30_000.0);
                    // From far out that is the whole body, and only then a place on it.
                    let spot = ground.point(landing) * (1.0 - smooth((height - 1.0e6) / 7.0e6));
                    let spot = (spot - position).normalize_or(-up);
                    // Straight down has no level to turn about.
                    if low > 0.0 { swing(spot, target, low, up) } else { spot }
                };
                ((towards * along - up * down * hold) * limit, target, pace * limit)
            }
            Goal::Orbit { look_back } => {
                let height = position.length() - ground.radius();
                let left = (ground.orbit() - height).max(0.0);
                let rise = (course.height_rate * (clear + 25.0)).min(left * 0.25 + 400.0);
                let out = rise * 0.75 * smooth((clear - 200.0) / 4_000.0);
                let heading = tangent(self.look, up);
                let horizon = heading - up * 0.42 * smooth((height - 40_000.0) / 250_000.0);
                let back = look_back - position;
                let w = smooth((clear - 6_000.0) / 90_000.0);
                let target = back.normalize().lerp(horizon.normalize(), w).normalize();
                (up * rise + heading * out, target, rise.max(4.0))
            }
            // To a stop in front of the open bay.
            Goal::Cross { to: SHIP } => {
                let here = self.aboard(self.center + position);
                let turn = self.carry.filter(|_| self.body != SHIP).map_or(DQuat::IDENTITY, |c| c.turn());
                let there = turn * (bodies.ship.way_to_gate(here) - here);
                let pace = (0.3 * there.length()).min(top_speed(clear));
                let height = position.length() - ground.radius();
                let low = if self.body == SHIP { 0.0 } else { 1.0 - smooth((height - 60_000.0) / 300_000.0) };
                let way = (there.normalize_or(up) + up * low * 1.5).normalize();
                let target = turn * (bodies.ship.berth.position - here);
                (way * pace, target.normalize_or(up), pace.max(4.0))
            }
            Goal::Cross { to } => {
                let there = bodies.list()[to].center() - self.center - position;
                let straight = there.normalize();
                let pace = (course.height_rate * (clear + 25.0)).min(top_speed(clear));
                // Straight up first, then towards it, but never lower than a steady climb.
                let clearing = smooth((clear - 60.0) / 6_000.0);
                let shallow = (0.5 - straight.dot(up)).max(0.0) * (1.0 - smooth((clear - 3.0e5) / 1.5e6));
                let way = (up * (1.0 - clearing) + straight * clearing + up * shallow).normalize();
                // While the ground is still near, keep it in the lower half of the view.
                let low = 1.0 - smooth((clear - 12_000.0) / 60_000.0);
                let target = turned(straight, dvec2(0.0, -0.13 * low), roof);
                (way * pace, target, pace.max(4.0))
            }
        };

        // Sticks lean on the course instead of fighting it.
        let ahead = tangent(self.look, roof);
        let right = ahead.cross(roof);
        let pull = if c.travel.y < 0.0 { 1.0 + 0.8 * c.travel.y } else { 1.0 + 0.7 * c.travel.y };
        let nudge = right * c.travel.x * 0.55 + roof * c.climb * 0.6;
        let velocity = velocity * start * pull + nudge * pace * if c.fast { 1.5 } else { 1.0 };

        // Glance around freely. The view drifts back to the landmark on its own.
        if c.look.length() > 1e-5 {
            self.glance_idle = 0.0;
        }
        self.glance_idle += dt;
        self.glance += c.look;
        // In space it is worth turning right round.
        let round = if self.level { 2.6 } else { 3.3 };
        self.glance = self.glance.clamp(dvec2(-round, -1.2), dvec2(round, 1.2));
        let before = self.glance;
        self.glance *= (-dt * smooth((self.glance_idle - 0.7) / 1.2) / 0.8).exp();
        if !self.level {
            // From right behind, that would be a whirl.
            self.glance = before + (self.glance - before).clamp_length_max(1.1 * dt);
        }

        let ease = 1.0 - (-dt * smooth(course.time / 2.5) / 0.55).exp();
        self.guide = self.guide.lerp(target, ease).normalize();
        self.look = turned(self.guide, self.glance, roof);
        velocity
    }
}

impl Player {
    /// Turn in flight. Without a level the whole view tips, so nothing is out of reach.
    fn turn_view(&mut self, by: DVec2, up: DVec3) {
        if self.level {
            return self.turn(by, up);
        }
        let right = self.look.cross(self.roof).normalize();
        let tip = DQuat::from_axis_angle(right, by.y);
        let (look, roof) = (tip * self.look, tip * self.roof);
        self.look = (DQuat::from_axis_angle(roof, -by.x) * look).normalize();
        self.roof = roof.normalize();
    }

    fn turn(&mut self, by: DVec2, up: DVec3) {
        self.look = turned(self.look, by, up);
    }

    /// Where someone stands after stepping out: ahead and to the left.
    fn door(&self, ground: &Ground) -> DVec3 {
        let free = |dir: &DVec3| {
            let feet = ground.body.center() + *dir * (ground.radius() + ground.height(*dir));
            ground.body.hull().is_none_or(|h| h.keep_out_walker(feet, BODY) == feet) && ground.depth(*dir) <= WADE
        };
        let up = self.lander.position.normalize();
        let left = up.cross(self.lander.heading);
        let step = |a: f64, b: f64| ground.over(up, (self.lander.heading * a + left * b).normalize(), a.hypot(b));
        // The flattest of a few spots, so nobody steps onto a boulder.
        [(2.6, 1.6), (2.6, -1.6), (1.0, 3.0), (1.0, -3.0)]
            .map(|(a, b)| step(a, b))
            .into_iter()
            .filter(free)
            .max_by(|a, b| ground_normal(ground, *a, 0.6).dot(up).total_cmp(&ground_normal(ground, *b, 0.6).dot(up)))
            .unwrap_or_else(|| step(2.6, 1.6))
    }

    /// Which of the ship's cabins the walker stands in while it waits.
    fn lift_waits(&self, walker: &Walker, ship: &crate::ship::hull::Hull) -> Option<usize> {
        if self.body != SHIP || self.lift_way != 0.0 || walker.thrown {
            return None;
        }
        let feet = ship.berth.inside(self.center + walker.feet);
        [lift::LIFT, lift::CAR].into_iter().find(|i| lift::holds(*i, feet, self.lifts[*i] > 0.0))
    }

    /// Move the cabin on, with the walker in it.
    fn ride(&mut self, walker: &mut Walker, ship: &crate::ship::hull::Hull, dt: f64) {
        let whole = lift::seconds(self.line);
        let time = (self.lift() + self.lift_way * dt).clamp(0.0, whole);
        self.lifts[self.line] = time;
        let own = ship.berth.inside(self.center + walker.feet) - lift::HOMES[self.line].as_dvec3();
        let since = if self.lift_way > 0.0 { time } else { whole - time };
        let kept = lift::keep_in(dvec2(own.x, own.z), BODY, since);
        walker.feet += ship.berth.rotation * dvec3(kept.x - own.x, 0.0, kept.y - own.z);
        let there = if self.lift_way > 0.0 { whole } else { 0.0 };
        if time == there {
            self.lift_way = 0.0;
            if there > 0.0 {
                walker.shift(ship.lift_offset(self.line, there));
            }
        }
    }

    /// How far the cabin the player took last is on its way out, in seconds.
    pub fn lift(&self) -> f64 {
        self.lifts[self.line]
    }

    /// Which cabin that is, by its place in `lift::HOMES`.
    pub fn line(&self) -> usize {
        self.line
    }

    /// Whether it is on its way, with the player.
    pub fn riding(&self) -> bool {
        self.lift_way != 0.0
    }

    fn near_door(&self, walker: &Walker) -> bool {
        self.lander.position.distance(walker.feet) < 5.5
    }

    fn cockpit(&self) -> DVec3 {
        self.lander.position + self.lander.up * (COCKPIT + self.lander.sag.x)
    }

    /// Where the eye is in planet space, and what it sees.
    pub fn eye(&self) -> Eye {
        let own = self.own_eye();
        match self.carry.filter(|_| self.body == SHIP) {
            Some(c) => Eye { position: c.out(own.position), rotation: c.turn() * own.rotation, ..own },
            None => own,
        }
    }

    /// The same as it counts aboard: as if the ship had never left its first berth.
    pub fn own_eye(&self) -> Eye {
        let (position, roll) = match &self.mode {
            Mode::Fly | Mode::Parked => (self.cockpit(), self.bank),
            Mode::Walk(w) => {
                let (eye, roll) = w.eye(self.look, self.clock);
                (eye + self.carried, roll)
            }
            Mode::Climb { walker, out, time } => {
                let t = time / CLIMB_SECONDS;
                let t = smoother(if *out { t } else { 1.0 - t });
                let (outside, roll) = walker.eye(self.look, self.clock);
                // Out over the sill first, then down.
                let up = self.lander.up;
                let (a, b) = (self.cockpit(), outside);
                let drop = up * (b - a).dot(up);
                let flat = (b - a) - drop;
                (a + flat * smooth(t * 1.35) + drop * smooth(t * 1.35 - 0.35), roll * t)
            }
        };
        let roof = if self.level { position.normalize() } else { self.roof };
        let level = View::look_at(DVec3::ZERO, self.look, roof);
        let position = self.center + position;
        Eye { position, rotation: level * DQuat::from_rotation_z(-roll), fov_y: FOV * 0.36_f64.powf(smooth(self.zoom)) }
    }

    /// Which body the player is at, by its place in `Bodies::list`.
    pub fn body(&self) -> usize {
        self.body
    }

    /// The way the top of the view points.
    pub fn top(&self) -> DVec3 {
        if self.level { self.up() } else { self.roof }
    }

    /// Straight up from the nearest body.
    pub fn up(&self) -> DVec3 {
        (self.own_eye().position - self.center).normalize()
    }

    pub fn look(&self) -> DVec3 {
        self.look
    }

    /// Close enough to climb back in.
    pub fn near_lander(&self) -> bool {
        matches!(&self.mode, Mode::Walk(w) if self.near_door(w))
    }

    /// The name of what an aim points at, if it has one.
    fn called(&self, bodies: &Bodies, aim: Aim) -> Option<Place> {
        match aim {
            Aim::Orbit => None,
            Aim::Across { to, .. } => Some(Place::of_world(to)),
            Aim::Place(at) => Place::all().find(|p| p.spot().is_some() && p.position(bodies).distance(at) < 200.0),
        }
    }

    /// The name of the place under the crosshair.
    pub fn aimed_at(&self) -> Option<Place> {
        match self.aim {
            // One of the small globes at the helm.
            Some(Aim::Across { to, .. }) if self.walking() => Some(Place::of_world(to)),
            _ => self.aimed_sight().map(|s| s.place),
        }
    }

    /// The named place under the crosshair.
    pub fn aimed_sight(&self) -> Option<Sight> {
        let aim = self.aim?;
        let same = |s: &&Sight| match aim {
            Aim::Across { to, .. } => s.place.world() == Some(to),
            Aim::Place(at) => s.at.distance(at) < 200.0,
            Aim::Orbit => false,
        };
        self.sights.iter().find(same).copied()
    }

    /// Named places in sight that are worth pointing out, while there is no course.
    pub fn unvisited(&self) -> impl Iterator<Item = &Sight> {
        let free = matches!(self.mode, Mode::Fly) && self.course.is_none();
        self.sights.iter().filter(move |s| free && self.is_new(s.place) && s.place != Place::Home)
    }

    /// Whether a place is in sight from here.
    pub fn sees(&self, place: Place) -> bool {
        self.sights.iter().any(|s| s.place == place)
    }

    pub fn has_been(&self, place: Place) -> bool {
        self.been.contains(&place)
    }

    /// The button is held on the way somewhere.
    pub fn asks(&self) -> bool {
        self.was_acting && self.course.is_some_and(|c| c.time > 1.0)
    }

    /// The far place looked at for a while from the ground.
    pub fn wish(&self) -> Option<Place> {
        self.wish.filter(|_| self.wished > 1.2)
    }

    pub fn wished_sight(&self) -> Option<Sight> {
        self.sights.iter().find(|s| Some(s.place) == self.wish()).copied()
    }

    /// Where the course goes, if that has a name.
    pub fn bound_for(&self) -> Option<Place> {
        self.bound.filter(|_| self.course.is_some())
    }

    /// Seconds until the course ends, by flying it. Takes a while to work out.
    pub fn time_left(mut self, bodies: &Bodies) -> f64 {
        const DT: f64 = 1.0 / 30.0;
        let world = World::of(bodies);
        let mut time = 0.0;
        while self.course.is_some() && time < 900.0 {
            self.step(&world, &Controls::default(), DT);
            time += DT;
        }
        time
    }

    pub fn aim(&self) -> Option<Aim> {
        self.aim
    }

    /// 0 to 1 while the act button is setting a course.
    pub fn hold(&self) -> f64 {
        self.held / HOLD_SECONDS
    }

    /// The place being flown to.
    pub fn destination(&self) -> Option<DVec3> {
        match self.course?.goal {
            Goal::Land { landmark, .. } => Some(self.center + landmark),
            Goal::Orbit { .. } | Goal::Cross { .. } => None,
        }
    }

    pub fn on_course(&self) -> bool {
        self.course.is_some()
    }

    pub fn walking(&self) -> bool {
        matches!(self.mode, Mode::Walk(_))
    }

    pub fn aloft(&self) -> bool {
        matches!(self.mode, Mode::Fly)
    }

    pub fn parked(&self) -> bool {
        matches!(self.mode, Mode::Parked)
    }

    /// Eye height above the solid ground straight below, metres.
    pub fn clearance(&self, ground: &Ground) -> f64 {
        let eye = self.own_eye().position - self.center;
        let up = eye.length() - ground.radius();
        up - ground.under(eye.normalize(), up)
    }

    /// How far the soles are from the ground below them, or None when not standing.
    pub fn foot_gap(&self, ground: &Ground) -> Option<f64> {
        match &self.mode {
            Mode::Walk(w) if w.fall.is_none() => {
                let up = w.feet.length() - ground.radius();
                Some(up - ground.under(w.feet.normalize(), up))
            }
            _ => None,
        }
    }

    /// How they sit or stand, for the ear.
    pub fn stance(&self) -> Stance {
        let aloft = self.aloft();
        match &self.mode {
            Mode::Fly | Mode::Parked => Stance { aloft, ..Default::default() },
            Mode::Climb { out, time, .. } => {
                let t = smooth(time / CLIMB_SECONDS);
                Stance { aloft, out: if *out { t } else { 1.0 - t }, ..Default::default() }
            }
            Mode::Walk(w) => Stance { aloft, out: 1.0, steps: w.treads, force: w.tread },
        }
    }

    pub fn steps_taken(&self) -> u32 {
        match &self.mode {
            Mode::Walk(w) => w.steps,
            _ => 0,
        }
    }

    pub fn lander(&self) -> (DVec3, DQuat) {
        let (position, rotation) = self.own_lander();
        match self.carry.filter(|_| self.body == SHIP) {
            Some(c) => (c.out(position), c.turn() * rotation),
            None => (position, rotation),
        }
    }

    /// The same as it counts aboard, see `own_eye`.
    pub fn own_lander(&self) -> (DVec3, DQuat) {
        let l = &self.lander;
        (self.center + l.position + l.up * l.sag.x, View::look_at(DVec3::ZERO, tangent(l.heading, l.up), l.up))
    }

    /// Whether the player's last change of state was what this hint asks for.
    pub fn just_did(&self, hint: Hint) -> bool {
        match hint {
            Hint::SetCourse | Hint::ReturnToOrbit => {
                self.course.is_some_and(|c| c.time < 0.5) || self.voyage.as_ref().is_some_and(|(_, time)| *time < 0.5)
            }
            Hint::StepOut => matches!(self.mode, Mode::Climb { out: true, .. }),
            Hint::GetIn => matches!(self.mode, Mode::Climb { out: false, .. }),
            Hint::LiftOff => matches!(self.mode, Mode::Fly),
            Hint::TooSteep | Hint::Water => false,
            Hint::TakeLift => self.riding(),
        }
    }

    pub fn hint(&self) -> Option<Hint> {
        match &self.mode {
            Mode::Fly => self.blocked.or(match self.aim? {
                Aim::Place(_) | Aim::Across { .. } => Some(Hint::SetCourse),
                Aim::Orbit => Some(Hint::ReturnToOrbit),
            }),
            Mode::Parked => Some(if self.walked { Hint::LiftOff } else { Hint::StepOut }),
            Mode::Walk(w) if self.near_door(w) => Some(Hint::GetIn),
            Mode::Walk(_) if self.in_lift && !self.riding() => Some(Hint::TakeLift),
            Mode::Walk(_) if self.aim.is_some() => Some(Hint::SetCourse),
            _ => None,
        }
    }
}

// Walking ------------------------------------------------------------------

impl Walker {
    fn standing(ground: &Ground, dir: DVec3) -> Self {
        let r = ground.radius() + ground.height(dir);
        Self {
            gravity: ground.gravity(),
            feet: dir * r,
            velocity: DVec3::ZERO,
            ride: r,
            phase: 0.0,
            from: r,
            to: r,
            left: false,
            spring_up: 0.0,
            fall: None,
            thrown: false,
            sunk: false,
            dip: DVec2::ZERO,
            steps: 0,
            treads: 0,
            tread: 0.0,
        }
    }

    /// Put everything about where they stand somewhere else.
    fn shift(&mut self, by: DVec3) {
        let before = self.feet.length();
        self.feet += by;
        let rise = self.feet.length() - before;
        for r in [&mut self.ride, &mut self.from, &mut self.to] {
            *r += rise;
        }
    }

    fn step(&mut self, ground: &Ground, c: &Controls, look: DVec3, jump: bool, pull: f64, dt: f64) {
        let up = self.feet.normalize();
        let ahead = tangent(look, up);
        let right = ahead.cross(up);
        let mut wish = (ahead * c.travel.y + right * c.travel.x).clamp_length_max(1.0);
        // Backwards and sideways are slower than forwards.
        wish *= 1.0 - 0.3 * smooth(-wish.dot(ahead));

        // Whoever got into deep water may walk out.
        self.sunk = ground.depth(up) > WADE;
        let going = self.velocity.length();
        // Aboard, a deck ends at a wall. Behind that is no depth to be careful of, or to take a step down into.
        let here = ground.height(up);
        let ahead_of = |dir: DVec3| {
            let height = ground.height(dir);
            if ground.body.hull().is_some() && height < here - 100.0 { here } else { height }
        };
        let grade = |along: DVec3| {
            let at = |d: f64| ahead_of(ground.over(up, along, d));
            (at(0.7) - at(-0.3)) / 1.0
        };
        if self.thrown {
            wish *= if c.fast { 5.2 } else { 2.3 };
        } else if wish.length() > 0.01 {
            let along = wish.normalize();
            let grade = grade(along);
            // People slow on climbs and on steep drops, and are quickest just downhill.
            let ease = (-2.6 * (grade + 0.05).abs()).exp() / 0.88;
            wish *= if c.fast { 5.2 } else { 2.3 } * ease.clamp(0.12, 1.1);
            // Too steep to stand, or too deep to wade: no further that way.
            // Where everyone is light, hands help up steeper rock, at a crawl. So there is a way out of a hole.
            let steepest = if self.gravity < 5.0 { SCRAMBLE } else { STEEP };
            if grade > steepest || (!self.sunk && ground.depth(ground.over(up, along, 0.8)) > WADE) {
                wish = DVec3::ZERO;
            }
        }
        // Light feet: longer to start and stop, and long floating steps.
        let light = self.gravity < 5.0;
        if light && !c.fast {
            wish *= 1.25;
        }
        let grip = match (self.fall.is_some(), light) {
            (true, false) => 1.2,
            (true, true) => 3.0,
            (false, false) => 0.16,
            (false, true) => 0.35,
        };
        if self.thrown {
            // Steering bends the path but never adds more than walking speed.
            let most = going.max(wish.length());
            self.velocity = (self.velocity + wish * 0.6 * dt).clamp_length_max(most);
        } else {
            self.velocity = self.velocity.lerp(wish, 1.0 - (-dt / grip).exp());
        }

        let before = self.feet;
        let mut moved = before + self.velocity * dt;
        if let Some(hull) = ground.body.hull() {
            let center = ground.body.center();
            let push = hull.keep_out_walker(center + moved, BODY) - (center + moved);
            let out = push.normalize_or_zero();
            moved += push;
            self.velocity -= out * self.velocity.dot(out).min(0.0);
        }
        for t in ground.trunks {
            let gap = moved - t.base;
            if self.thrown && gap.dot(up) > t.height as f64 {
                continue;
            }
            let gap = gap - up * gap.dot(up);
            let touch = t.radius as f64 + BODY;
            if gap.length() < touch {
                // Slide round the bark instead of stopping dead.
                let out = gap.normalize_or(ahead);
                // Quicker than anyone runs, but no leap for someone who came down on top.
                moved += out * (touch - gap.length()).min(8.0 * dt);
                self.velocity -= out * self.velocity.dot(out).min(0.0);
            }
        }
        let mut dir = moved.normalize();
        let mut solid = ground.radius() + ground.height(dir);
        if self.thrown && before.length() < solid && grade(self.velocity.normalize_or(ahead)) > STEEP {
            // Into a wall: drop down its face.
            self.velocity = DVec3::ZERO;
            dir = up;
            solid = ground.radius() + ground.height(dir);
        }
        if !self.thrown && !self.sunk && ground.depth(dir) > WADE {
            // A run or a leap of one's own ends at the brink, as a step does.
            self.velocity = DVec3::ZERO;
            dir = up;
            solid = ground.radius() + ground.height(dir);
        }
        self.velocity = carry(self.velocity, up, dir);
        let speed = self.velocity.length();

        if jump && light {
            self.spring_up = 1.5;
        }
        self.spring_up -= dt;
        if (jump || self.spring_up > 0.0) && self.fall.is_none() {
            self.spring_up = 0.0;
            self.fall = Some(3.1);
        } else if light && self.fall.is_none() && wish.length() > 0.3 && speed > 0.6 {
            // Every step is a small leap. It follows the ground up and lets it drop away.
            let ahead = ground.radius() + ground.height(ground.over(dir, self.velocity.normalize(), speed * 0.6));
            let slope = ((ahead - solid) / 0.6).clamp(-1.0, 1.6);
            self.fall = Some(0.42 + 0.17 * speed + slope.max(0.0));
            self.left = !self.left;
            self.steps += 1;
        }
        if let Some(v) = self.fall {
            let v = v - self.gravity * pull * dt;
            let r = before.length() + v * dt;
            if r <= solid {
                self.fall = None;
                if self.thrown {
                    // Nobody touches down faster than they can run.
                    self.thrown = false;
                    self.velocity = self.velocity.clamp_length_max(5.2);
                }
                // Knees bend only so far.
                self.dip.y = v.max(-30.0) * if light { 0.4 } else { 0.55 };
                self.treads += 1;
                self.tread = (-v / 2.4).clamp(0.4, 3.0);
                (self.ride, self.from, self.to) = (solid, solid, solid);
                self.phase = 0.0;
                self.feet = dir * solid;
            } else {
                self.fall = Some(v);
                self.ride = r;
                self.feet = dir * r;
            }
        } else {
            self.feet = dir * solid;
            let stride = 0.5 + 0.21 * speed;
            self.phase += speed * dt / stride;
            if going < 0.12 && speed < 0.12 {
                // Standing still: gather the feet.
                self.phase = 0.0;
                (self.from, self.to) = (solid, solid);
            } else if self.phase >= 1.0 || self.from == self.to {
                if self.phase >= 1.0 {
                    self.phase -= 1.0;
                    self.left = !self.left;
                    self.steps += 1;
                    self.treads += 1;
                    self.tread = 0.6 + 0.17 * speed;
                    self.dip.y -= 0.05 + 0.035 * speed;
                }
                self.from = solid;
                let next = ground.over(dir, self.velocity.normalize(), stride * (1.0 - self.phase));
                self.to = ground.radius() + ahead_of(next);
            }
            // Hips travel in straight lines between footfalls, so small bumps
            // are stepped over and big ones are climbed.
            let line = self.from + (self.to - self.from) * self.phase;
            let ride = solid + (line - solid) * smooth(speed / 0.8);
            self.ride += (ride - self.ride) * (1.0 - (-dt / 0.09).exp());
            self.ride = self.ride.clamp(solid - 0.35, solid + 0.45);
        }
        self.dip = spring(self.dip, if light { 7.0 } else { 11.0 }, 0.6, dt);
    }

    /// Eye position and head roll.
    fn eye(&self, look: DVec3, clock: f64) -> (DVec3, f64) {
        use std::f64::consts::PI;
        let up = self.feet.normalize();
        let speed = self.velocity.length();
        let w = smooth(speed / 1.6) * if self.fall.is_some() { 0.0 } else { 1.0 };
        let arc = (PI * self.phase).sin();
        // Highest over the planted foot, lowest as the next one lands.
        let bob = (arc * arc - 0.5) * (0.022 + 0.010 * speed) * w;
        let side = if self.left { -1.0 } else { 1.0 } * arc * w;
        let breath = (clock * 1.5).sin() * 0.004 * (1.0 - w);
        let right = tangent(look, up).cross(up);
        let height = self.ride + EYE + bob + breath + self.dip.x;
        (up * height + right * side * 0.017, side * 0.004)
    }
}

// Small shared maths -------------------------------------------------------

/// The same beside the ship: slow enough to steer into a bay.
fn ship_speed(clear: f64) -> f64 {
    6.0 + 0.36 * clear
}

/// Metres per second at full stick. Rises with height so the ground always
/// passes at a similar angle. Far out it rises more slowly, so a crossing takes about a minute.
fn top_speed(clear: f64) -> f64 {
    (15.0 + 0.32 * clear).min(140_000.0) + 0.06 * (clear - 437_500.0).max(0.0)
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn smoother(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// A damped spring back to zero, as offset and speed.
fn spring(s: DVec2, frequency: f64, damping: f64, dt: f64) -> DVec2 {
    let speed = s.y - (s.x * frequency * frequency + s.y * 2.0 * damping * frequency) * dt;
    dvec2(s.x + speed * dt, speed)
}

/// Unit part of `v` along the ground.
pub fn tangent(v: DVec3, up: DVec3) -> DVec3 {
    let flat = v - up * v.dot(up);
    if flat.length_squared() > 1e-18 { flat.normalize() } else { up.any_orthonormal_vector() }
}

/// Keep a vector the same relative to the ground while "up" changes.
fn carry(v: DVec3, from: DVec3, to: DVec3) -> DVec3 {
    DQuat::from_rotation_arc(from, to) * v
}

/// The direction reached after going `metres` along the surface.
pub fn walk_over(dir: DVec3, heading: DVec3, metres: f64) -> DVec3 {
    let a = metres / PLANET_RADIUS;
    (dir * a.cos() + heading * a.sin()).normalize()
}

/// Surface distance between two directions.
pub fn arc(a: DVec3, b: DVec3) -> f64 {
    a.cross(b).length().atan2(a.dot(b)) * PLANET_RADIUS
}

/// Yaw right and pitch up, never past straight up or down.
fn turned(look: DVec3, by: DVec2, up: DVec3) -> DVec3 {
    let ahead = DQuat::from_axis_angle(up, -by.x) * tangent(look, up);
    let pitch = (look.dot(up).clamp(-1.0, 1.0).asin() + by.y).clamp(-1.5, 1.5);
    (ahead * pitch.cos() + up * pitch.sin()).normalize()
}

/// Part of the way from one look direction to another, as a head turns: round and up or
/// down. Almost opposite directions always go round the same way.
fn swing(a: DVec3, b: DVec3, t: f64, up: DVec3) -> DVec3 {
    use std::f64::consts::{FRAC_PI_2, TAU};
    let yaw = (signed_yaw(a, b, up) + FRAC_PI_2).rem_euclid(TAU) - FRAC_PI_2;
    let pitch = |v: DVec3| v.dot(up).clamp(-1.0, 1.0).asin();
    turned(a, dvec2(yaw, pitch(b) - pitch(a)) * t, up)
}

fn signed_yaw(a: DVec3, b: DVec3, up: DVec3) -> f64 {
    let (a, b) = (tangent(a, up), tangent(b, up));
    -a.cross(b).dot(up).atan2(a.dot(b))
}

pub fn surface_point(planet: &Planet, dir: DVec3) -> DVec3 {
    dir * (PLANET_RADIUS + planet.height(dir, 0.0))
}

fn ray_to_sphere(origin: DVec3, ray: DVec3, radius: f64) -> Option<f64> {
    let b = origin.dot(ray);
    let c = origin.length_squared() - radius * radius;
    let d = b * b - c;
    (d > 0.0 && b < 0.0).then(|| -b - d.sqrt()).filter(|t| *t > 0.0)
}

fn ground_normal(ground: &Ground, dir: DVec3, reach: f64) -> DVec3 {
    let a = dir.any_orthonormal_vector();
    let b = dir.cross(a);
    let h = |v: DVec3| ground.height(ground.over(dir, v, reach));
    let slope = |v: DVec3| (h(v) - h(-v)) / (2.0 * reach);
    (dir - a * slope(a) - b * slope(b)).normalize()
}

/// Whether rock rises next to a lander standing here, where its engines would touch it.
fn beside_wall(ground: &Ground, dir: DVec3) -> bool {
    let (a, b) = (dir.any_orthonormal_vector(), dir.cross(dir.any_orthonormal_vector()));
    let normal = ground_normal(ground, dir, SKIDS);
    let base = ground.height(dir);
    (0..8).any(|k| {
        let turn = k as f64 * std::f64::consts::TAU / 8.0;
        let way = a * turn.cos() + b * turn.sin();
        // Against the slope it stands on.
        let level = base - way.dot(normal) / dir.dot(normal) * PODS.0;
        ground.height(ground.over(dir, way, PODS.0)) - level > PODS.1
    })
}

/// Average ground under the four skids.
fn seat(ground: &Ground, dir: DVec3, heading: DVec3) -> f64 {
    let ahead = tangent(heading, dir);
    let side = dir.cross(ahead);
    let corner = |a: f64, b: f64| ground.height(ground.over(dir, (ahead * a + side * b).normalize(), SKIDS));
    [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)].iter().map(|(a, b)| corner(*a, *b)).sum::<f64>() / 4.0
}

/// Where a lander standing at `dir` rests, leaning with the ground.
pub fn parked(ground: &Ground, dir: DVec3, heading: DVec3) -> (DVec3, DQuat) {
    let up = ground_normal(ground, dir, SKIDS);
    let position = dir * (ground.radius() + seat(ground, dir, heading));
    (position, View::look_at(DVec3::ZERO, tangent(heading, up), up))
}

/// Both distances shrink together, so the ground always seems to rush at the
/// same pace. The end values set the glide angle.
fn landing_course(ground: &Ground, position: DVec3, landmark: DVec3, landing: DVec3, pace: f64) -> Course {
    let base = ground.radius() + ground.body.height(landing, 0.0);
    let height = (position.length() - base).max(60.0);
    let range = ground.arc(position.normalize(), landing).max(150.0);
    let time = ((height.hypot(range) / 25.0).ln() * pace).max(12.0);
    Course {
        goal: Goal::Land { landmark, landing, way: way_in(ground, landing, landmark) },
        time: 0.0,
        range_rate: (range / 60.0).ln().max(0.5) / time,
        height_rate: (height / 14.0).ln().max(0.5) / time,
        arriving: false,
    }
}

/// The side to land from: over open water if there is some, else with the landmark ahead.
fn way_in(ground: &Ground, landing: DVec3, landmark: DVec3) -> DVec3 {
    let onward = tangent(landmark, landing);
    let right = onward.cross(landing);
    let side = |i: usize| DQuat::from_axis_angle(landing, i as f64 * std::f64::consts::TAU / 24.0) * right;
    let open = |way: DVec3| {
        let wet = |i: &i32| ground.depth(ground.over(landing, way, 20.0 * *i as f64)) > 0.0;
        // Coming from behind keeps the landmark in view, so that breaks ties.
        (2..10).filter(wet).count() as f64 - way.dot(onward) * 1.5
    };
    let best = (0..24).map(side).max_by(|a, b| open(*a).total_cmp(&open(*b))).unwrap();
    if open(best) > 3.0 { best } else { -onward }
}

/// What stands highest in the view from a place, from the body's centre.
fn outlook(ground: &Ground, dir: DVec3) -> DVec3 {
    let (a, b) = (dir.any_orthonormal_vector(), dir.cross(dir.any_orthonormal_vector()));
    let base = ground.point(dir);
    let around = (0..32).flat_map(|k| {
        let turn = k as f64 * std::f64::consts::TAU / 32.0;
        [500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0].map(|far| ground.point(ground.over(dir, a * turn.cos() + b * turn.sin(), far)))
    });
    around.max_by(|a, b| (*a - base).normalize().dot(dir).total_cmp(&(*b - base).normalize().dot(dir))).unwrap()
}

/// Dry, flat ground near a place.
fn find_landing(ground: &Ground, place: DVec3, from: DVec3) -> DVec3 {
    let goal = place.normalize();
    let back = tangent(from, goal);
    let side = goal.cross(back);
    let score = |dir: DVec3, far: f64| {
        let s = ground.body.surface(dir, 0.0);
        let slope = 1.0 - [6.0, 3.5, SKIDS].map(|r| ground_normal(ground, dir, r).dot(dir)).into_iter().fold(1.0, f64::min);
        let wet = if s.water > s.height - 0.5 { 1e3 } else { 0.0 };
        slope * 60.0 + s.forest as f64 + far / 3_000.0 + wet
    };
    (0..240)
        .map(|i| {
            let far = 12.0 * i as f64;
            let turn = i as f64 * 2.399_963;
            let dir = ground.over(goal, back * turn.cos() + side * turn.sin(), far);
            (score(dir, far), dir)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap()
        .1
}

/// Where to look on the way in: the landmark, held where the ground below it
/// also fits. From high up it sits mid-frame. Once it towers it moves towards
/// the top, so the last seconds show both the landing and the summit.
fn aim_point(eye: DVec3, landmark: DVec3, up: DVec3) -> DVec3 {
    let to = landmark - eye;
    let pitch = (to.dot(up) / to.length()).asin();
    let pitch = if pitch > 0.0 { pitch * 0.55 - 0.06 } else { pitch - 0.06 * smooth(1.0 + pitch * 4.0) };
    let ahead = tangent(to, up);
    (ahead * pitch.cos() + up * pitch.sin()).normalize()
}

/// One planet and moon for all tests: loading them takes a while, and each holds 360 MB.
#[cfg(test)]
pub fn test_bodies() -> &'static Bodies {
    static BODIES: std::sync::LazyLock<Bodies> =
        std::sync::LazyLock::new(|| crate::trip::Sun::bodies(std::sync::Arc::new(Planet::new(1))));
    &BODIES
}

#[cfg(test)]
pub fn test_planet() -> &'static Planet {
    &test_bodies().planet
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1.0 / 30.0;

    #[test]
    fn trees_are_solid() {
        let planet = test_planet();
        let start = planet.site().landing;
        let ahead = tangent(planet.site().landmark, start);
        let base = surface_point(planet, walk_over(start, ahead, 6.0));
        let trunks = [Trunk { base, radius: 1.2, height: 30.0 }];
        let g = World { trunks: &trunks, ..World::of(test_bodies()) };
        let mut p = Player::on_foot(planet, start, ahead);
        for _ in 0..300 {
            p.step(&g, &Controls { travel: dvec2(0.1, 1.0), ..Default::default() }, DT);
            let away = p.eye().position - base;
            let up = base.normalize();
            assert!((away - up * away.dot(up)).length() > 1.5, "walked into the tree");
        }
        let past = (p.eye().position - base).dot(ahead);
        assert!(past > 2.0, "stuck on the tree at {past}");
    }

    /// Up and ahead from the landing, on the planet or the moon.
    fn standing_on(body: usize) -> (Player, DVec3, DVec3) {
        let bodies = test_bodies();
        let planet = test_planet();
        let (up, ahead) = match body {
            PLANET => (planet.site().landing, tangent(planet.site().landmark, planet.site().landing)),
            _ => (bodies.moon.landing(), tangent(DVec3::Y, bodies.moon.landing())),
        };
        let mut p = Player::on_foot(planet, up, ahead);
        let list = bodies.list();
        p.body = body;
        p.center = list[body].center();
        p.mode = Mode::Walk(Walker::standing(&Ground::of(&*list[body]), up));
        (p, up, ahead)
    }

    /// Steps until the walker is down again: seconds, metres along `ahead`, and the highest the eye went.
    fn until_down(p: &mut Player, world: &World, c: &Controls, ahead: DVec3) -> (f64, f64, f64) {
        let (start, up) = (p.eye().position, p.up());
        let (mut time, mut top) = (0.0, 0.0_f64);
        while matches!(&p.mode, Mode::Walk(w) if w.fall.is_some()) {
            p.step(world, c, DT);
            time += DT;
            top = top.max((p.eye().position - start).dot(up));
            assert!(time < 60.0, "never came down");
        }
        (time, (p.eye().position - start).dot(ahead), top)
    }

    /// A walker on the moon goes round boulders, not through them.
    #[test]
    fn boulders_are_solid() {
        let bodies = test_bodies();
        let moon = &*bodies.moon;
        let landing = moon.point(moon.landing(), 0.0);
        let stones = crate::terrain::rocks::solid(moon, landing, 90.0);
        assert!(stones.len() > 5, "only {} boulders by the landing", stones.len());
        let world = World { trunks: &stones, ..World::of(bodies) };
        for t in &stones {
            let up = t.base.normalize();
            let start = walk_over(up, -tangent(moon.landing(), up), 4.0);
            let (mut p, ..) = standing_on(MOON);
            p.look = tangent(up, start);
            p.mode = Mode::Walk(Walker::standing(&Ground::of(moon), start));
            for _ in 0..150 {
                p.step(&world, &Controls { travel: dvec2(0.0, 1.0), ..Default::default() }, DT);
            }
            let away = p.eye().position - moon.center() - t.base;
            assert!((away - up * away.dot(up)).length() > t.radius as f64, "walked into a boulder");
        }
    }

    /// Nor through the stones in the high snow, though the drift in the lee of one may lead up it.
    #[test]
    fn stones_in_the_snow_are_solid() {
        let planet = test_planet();
        let g = Ground::of(planet);
        let (pass, ahead) = planet.pass();
        let aside = ahead.cross(pass);
        let at = |a: f64, b: f64| (pass * PLANET_RADIUS + ahead * a + aside * b).normalize();
        let tall = |d: DVec3| planet.height(d, 0.0) - planet.height(d, 4.0);
        let mut found: Vec<DVec3> = Vec::new();
        for i in 0..200 * 200 {
            let d = at((i % 200) as f64 - 100.0, (i / 200) as f64 - 100.0);
            if tall(d) > 1.2 && found.iter().all(|f| g.arc(*f, d) > 8.0) {
                found.push(d);
            }
        }
        assert!(found.len() > 2, "only {} stones by the pass", found.len());
        let world = World::of(test_bodies());
        let (mut stopped, mut over) = (0, 0);
        for stone in &found {
            for k in 0..8 {
                let way = DQuat::from_axis_angle(*stone, k as f64 * std::f64::consts::FRAC_PI_4) * tangent(ahead, *stone);
                let start = walk_over(*stone, -way, 5.0);
                let mut p = Player::on_foot(planet, start, way);
                for _ in 0..150 {
                    p.look = tangent(way, p.up());
                    p.step(&world, &Controls { travel: dvec2(0.0, 1.0), ..Default::default() }, DT);
                    assert!(p.clearance(&g) > 1.0, "inside a stone");
                }
                if g.arc(start, p.up()) < 5.0 { stopped += 1 } else { over += 1 }
            }
        }
        println!("{} stones: stopped {stopped} times, went over or round {over} times", found.len());
        assert!(stopped > over, "stones hardly stop anyone: {stopped} of {}", stopped + over);
    }

    #[test]
    fn thrown_along_an_arc() {
        let level = |_: usize, _: DVec3| Some(10.0);
        for (body, gravity) in [(PLANET, 9.8), (MOON, 1.62)] {
            let (mut p, up, ahead) = standing_on(body);
            let world = World { drawn: Some(&level), ..World::of(test_bodies()) };
            p.step(&world, &Controls::default(), DT);
            p.throw(up * 14.0 + ahead * 9.0);
            let (time, far, top) = until_down(&mut p, &world, &Controls::default(), ahead);
            let expected = 2.0 * 14.0 / gravity;
            println!("body {body}: {time:.1} s, {far:.1} m along, {top:.1} m up");
            assert!((time / expected - 1.0).abs() < 0.05, "{time} s in the air, not {expected}");
            assert!((far / (expected * 9.0) - 1.0).abs() < 0.05, "{far} m along");
            assert!((top / (14.0 * 14.0 / 2.0 / gravity) - 1.0).abs() < 0.05, "{top} m up");
            for _ in 0..60 {
                p.step(&world, &Controls::default(), DT);
            }
            let list = world.bodies.list();
            let ground = Ground { drawn: Some(&|_| Some(10.0)), ..Ground::of(&*list[body]) };
            assert!(p.foot_gap(&ground).unwrap().abs() < 0.01);
            assert!((p.clearance(&ground) - EYE).abs() < 0.1);
        }
    }

    #[test]
    fn less_pull_glides_further() {
        let (mut p, up, ahead) = standing_on(PLANET);
        let level = |_: usize, _: DVec3| Some(10.0);
        let world = World { drawn: Some(&level), ..World::of(test_bodies()) };
        p.step(&world, &Controls::default(), DT);
        p.pull = 0.25;
        p.throw(up * 7.0 + ahead * 9.0);
        let (time, far, _) = until_down(&mut p, &world, &Controls::default(), ahead);
        assert!((5.4..6.0).contains(&time), "{time} s");
        assert!((49.0..54.0).contains(&far), "{far} m");
    }

    #[test]
    fn walls_and_trees_stop_a_thrown_walker() {
        let (mut p, up, ahead) = standing_on(PLANET);
        let floor = |_: usize, _: DVec3| Some(10.0);
        let wall = |_: usize, dir: DVec3| Some(if dir.dot(ahead) * PLANET_RADIUS > 12.0 { 60.0 } else { 10.0 });
        let throw = up * 14.0 + ahead * 9.0;
        let world = World { drawn: Some(&wall), ..World::of(test_bodies()) };
        p.step(&world, &Controls::default(), DT);
        p.throw(throw);
        let push = Controls { travel: dvec2(0.0, 1.0), ..Default::default() };
        let (_, far, top) = until_down(&mut p, &world, &push, ahead);
        assert!((11.0..12.1).contains(&far) && top < 11.0, "through the wall to {far} m, {top} m up");

        let base = walk_over(up, ahead, 12.0) * (PLANET_RADIUS + 10.0);
        for (height, wanted) in [(40.0, 9.0..11.0), (3.0, 24.0..27.0)] {
            let trunks = [Trunk { base, radius: 1.2, height }];
            let world = World { drawn: Some(&floor), trunks: &trunks, ..World::of(test_bodies()) };
            let (mut p, ..) = standing_on(PLANET);
            p.step(&world, &Controls::default(), DT);
            p.throw(throw);
            let (_, far, _) = until_down(&mut p, &world, &Controls::default(), ahead);
            assert!(wanted.contains(&far), "{far} m past a tree {height} m high");
        }
    }

    /// Thrown into a river, there is a way out again.
    #[test]
    fn walks_out_of_deep_water() {
        let planet = test_planet();
        let ground = Ground::of(planet);
        let home = planet.site().landing;
        let (a, b) = (home.any_orthonormal_vector(), home.cross(home.any_orthonormal_vector()));
        let deep = (0..4_000)
            .map(|i| {
                let turn = i as f64 * 2.399_963;
                ground.over(home, a * turn.cos() + b * turn.sin(), 5.0 * (i as f64).sqrt())
            })
            .find(|dir| (1.5..4.0).contains(&ground.depth(*dir)))
            .expect("no water near the landing");
        let world = World::of(test_bodies());
        let mut p = Player::on_foot(planet, deep, home);
        p.throw(deep * 2.0);
        for _ in 0..1_800 {
            p.look = tangent(home, p.up());
            p.step(&world, &Controls { travel: dvec2(0.0, 1.0), ..Default::default() }, DT);
            if ground.depth(p.up()) < 0.5 {
                return;
            }
        }
        panic!("still {} m under water", ground.depth(p.up()));
    }

    /// Every line in `SPOTS`: a look from as high as it is offered, a held button, and the lander stands there.
    #[test]
    fn the_lander_gets_to_every_spot() {
        let bodies = test_bodies();
        let planet = &bodies.planet;
        for (k, spot) in SPOTS.iter().enumerate() {
            for aside in [-0.6, 0.0, 0.6] {
                let (world, g) = (World::of(bodies), Ground::of(&**planet));
                let look = (spot.look)(planet);
                let mut p = Player::in_orbit(planet);
                if spot.below < ORBIT_HEIGHT || g.arc(p.up(), look) > 1.0e6 {
                    let height = (spot.below * 0.8).min(ORBIT_HEIGHT);
                    let away = DQuat::from_axis_angle(look, aside * 4.0) * tangent(p.lander.position, look);
                    let dir = g.over(look, away, height * 1.5);
                    (p.lander.position, p.roof, p.lander.up) = (dir * (g.radius() + height), dir, dir);
                }
                let start = p.lander.position;
                let east = tangent(look, start.normalize()).cross(look);
                p.look = (g.point(g.over(look, tangent(east, look), aside * spot.wide)) - start).normalize();
                let (held, free) = (Controls { act: true, ..Default::default() }, Controls::default());
                p.step(&world, &held, DT);
                assert_eq!(p.aimed_at(), Some(Place::Spot(k)), "looking {:.0} m beside {}", aside * spot.wide, spot.name);
                let (mut lowest, mut seconds) = (f64::MAX, 0.0);
                let mut goal = None;
                while !p.parked() {
                    p.step(&world, if seconds < 2.0 { &held } else { &free }, DT);
                    seconds += DT;
                    if let Some(Course { goal: Goal::Land { landmark, landing, .. }, .. }) = p.course {
                        goal = Some((landmark, landing));
                        if g.arc(p.lander.position.normalize(), landing) > 60.0 {
                            lowest = lowest.min(p.clearance(&g));
                        }
                    }
                    assert!(seconds < 240.0, "never down at {}, {:?}", spot.name, p.blocked);
                }
                let (landmark, landing) = goal.expect("no course");
                let dir = p.lander.position.normalize();
                let off = g.arc(dir, spot.land.map_or(landing, |land| land(planet)));
                println!("{}: down after {seconds:.0} s, {off:.1} m from the spot, never lower than {lowest:.0} m on the way", spot.name);
                assert!(off < 12.0, "{off} m from {}", spot.name);
                assert!(g.arc(dir, look) < 20_000.0, "{} is out of sight from its landing", spot.name);
                // Someone who starts low among mountains skims their ridges.
                let least = if spot.below < ORBIT_HEIGHT { 2.0 } else { 8.0 };
                assert!(lowest > least, "brushed something on the way to {}: {lowest} m", spot.name);
                assert!(p.lander.heading.dot(tangent(landmark, dir)) > 0.95, "looking away from {}", spot.name);
            }
        }
    }

    /// Wherever someone holds "down", they can soon step out, or are carried on to where they can.
    #[test]
    fn always_comes_to_rest() {
        const SPOTS: usize = 48;
        let bodies = test_bodies();
        let site = bodies.planet.site();
        // The river bank, the horn from foot to summit, the mountains, and the two other worlds.
        for (name, body, middle, range) in [
            ("river bank", PLANET, site.landing, 2_000.0),
            ("horn", PLANET, site.landmark, 1_500.0),
            ("mountains", PLANET, bodies.planet.haven().1, 12_000.0),
            ("moon", MOON, bodies.moon.landing(), 20_000.0),
            ("burning world", EMBER, bodies.ember.landing(), 8_000.0),
        ] {
            let east = middle.any_orthonormal_vector();
            // Seconds until down, metres carried, the longest time in one place, and the slope stood on.
            let down = |i: usize| {
                let list = bodies.list();
                let (world, g) = (World::of(bodies), &Ground::of(&*list[body]));
                let turn = i as f64 * 2.399_963;
                let dir = g.over(middle, east * turn.cos() + middle.cross(east) * turn.sin(), range * ((i as f64 + 0.5) / SPOTS as f64).sqrt());
                let start = g.radius() + g.top(dir, 0.0) + 12.0;
                let mut p = Player::flying(bodies, g.body.center() + dir * start, dir.any_orthonormal_vector());
                p.step(&world, &Controls::default(), DT);
                (p.level, p.roof, p.lander.up) = (true, dir, dir);
                let (mut since, mut mark, mut stuck, mut time) = (0.0, p.lander.position, 0.0f64, 0.0);
                while !p.parked() {
                    p.step(&world, &Controls { climb: -1.0, ..Default::default() }, DT);
                    time += DT;
                    since += DT;
                    if p.lander.position.distance(mark) > 1.0 {
                        (since, mark) = (0.0, p.lander.position);
                    }
                    stuck = stuck.max(since);
                    assert!(stuck < 4.0 && time < 180.0, "{name}: hangs over spot {i} after {time:.0} s, {:?}", p.blocked);
                }
                let up = p.lander.position.normalize();
                assert!(!beside_wall(g, up), "{name}: against a wall at spot {i}");
                p.step(&world, &Controls { act: true, ..Default::default() }, DT);
                for _ in 0..60 {
                    p.step(&world, &Controls::default(), DT);
                }
                assert!(p.walking(), "{name}: can't get out at spot {i}");
                [time, g.arc(dir, up), stuck, ground_normal(g, up, SKIDS).dot(up).acos().tan()]
            };
            let worst = std::thread::scope(|s| {
                let work: Vec<_> = (0..8).map(|k| s.spawn(move || (k..SPOTS).step_by(8).map(down).collect::<Vec<_>>())).collect();
                let all: Vec<_> = work.into_iter().flat_map(|w| w.join().unwrap()).collect();
                all.into_iter().reduce(|a, b| std::array::from_fn(|i| a[i].max(b[i]))).unwrap()
            });
            println!("{name}: down in {:.0} s at most, carried {:.0} m, still for {:.1} s, on a slope of {:.2}", worst[0], worst[1], worst[2], worst[3]);
        }
    }

    /// Full stick into whatever is ahead, from high to low, must never go under.
    #[test]
    fn never_through_the_ground() {
        let planet = test_planet();
        let (world, g) = (World::of(test_bodies()), Ground::of(planet));
        let mut p = Player::in_orbit(planet);
        let c = Controls { travel: dvec2(0.0, 1.0), fast: true, ..Default::default() };
        for i in 0..5_000 {
            p.step(&world, &Controls { climb: if i % 900 > 850 { 1.0 } else { 0.0 }, ..c }, DT);
            assert!(p.clearance(&g) > 1.0, "{} m at frame {i}", p.clearance(&g));
        }
    }

    /// Flying low over a place on the burning world.
    fn above_fire(dir: DVec3, height: f64, look: DVec3) -> Player {
        let bodies = test_bodies();
        let ground = Ground::of(&*bodies.ember);
        let mut p = Player::flying(bodies, bodies.ember.center() + dir * (ground.radius() + ground.height(dir) + height), look);
        p.step(&World::of(bodies), &Controls::default(), DT);
        (p.level, p.roof, p.lander.up) = (true, dir, dir);
        p
    }

    /// From the burning world the way to the moon and the ship leads past the planet.
    #[test]
    fn a_course_holds_past_other_bodies() {
        let bodies = test_bodies();
        for (to, center) in [(MOON, bodies.moon.center()), (SHIP, bodies.ship.berth.position)] {
            let mut p = above_fire(bodies.ember.landing(), 5.0, DVec3::X);
            p.set_course(bodies, Aim::Across { to, center });
            let mut time = 0.0;
            while p.on_course() {
                p.step(&World::of(bodies), &Controls::default(), DT);
                time += DT;
                assert!(time < 400.0, "still on the way to {to}");
            }
            assert_eq!(p.body, to, "lost the way after {time} s");
            assert!(to == SHIP || p.parked());
        }
    }

    /// Running and leaping straight at the fire ends at its edge, and there is a way back.
    #[test]
    fn nobody_runs_into_the_fire() {
        let bodies = test_bodies();
        let (world, ground) = (World::of(bodies), Ground::of(&*bodies.ember));
        let lake = bodies.ember.landmark();
        let mut shores = 0;
        for i in 0..16 {
            let way = DQuat::from_axis_angle(lake, i as f64 * 0.393) * tangent(DVec3::Y, lake);
            let fire = |far: f64| ground.body.surface(ground.over(lake, way, far), 0.0).bank;
            let far = (0..6_000).map(|k| 18_000.0 - 2.0 * k as f64).find(|far| (8.0..25.0).contains(&fire(*far)));
            // Some sides are fire all the way out.
            let Some(far) = far else { continue };
            shores += 1;
            let start = ground.over(lake, way, far);
            let (mut p, ..) = standing_on(MOON);
            (p.body, p.center) = (EMBER, bodies.ember.center());
            p.mode = Mode::Walk(Walker::standing(&ground, start));
            for k in 0..800 {
                let out = if k < 400 { -1.0 } else { 1.0 };
                p.look = tangent(tangent(p.up() - lake * p.up().dot(lake), p.up()) * out, p.up());
                let c = Controls { travel: dvec2(0.2, 1.0), fast: true, jump: k % 45 < 3, ..Default::default() };
                p.step(&world, &c, DT);
                assert!(ground.depth(p.up()) <= WADE, "in the fire on side {i} after {k} steps");
                if k == 399 {
                    p.lander.position = p.eye().position - p.center;
                }
            }
            let back = ground.arc(p.up(), p.lander.position.normalize());
            assert!(back > 4.0, "only {back} m back from the edge on side {i}");
        }
        assert!(shores > 10, "{shores} shores");
    }

    /// Full speed at the leaning claws, from every side.
    #[test]
    fn claws_are_solid() {
        let bodies = test_bodies();
        let (world, ground) = (World::of(bodies), Ground::of(&*bodies.ember));
        let lake = bodies.ember.landmark();
        let mut touched = 0;
        for i in 0..9 {
            let way = |turn: f64| DQuat::from_axis_angle(lake, turn) * tangent(DVec3::Y, lake);
            let to = ground.over(lake, way(i as f64 * 0.9), 1_500.0) * (ground.radius() + 2_000.0 + 600.0 * i as f64);
            let mut p = above_fire(ground.over(lake, way(i as f64 * 2.4), 1_000.0 * i as f64), 3_000.0, DVec3::X);
            for _ in 0..300 {
                p.look = (to - p.lander.position).normalize();
                p.step(&world, &Controls { travel: dvec2(0.0, 1.0), fast: true, ..Default::default() }, DT);
                let eye = p.eye().position - p.center;
                let deep = ground.buried(eye.normalize(), eye.length() - ground.radius()).unwrap_or(f64::MIN);
                assert!(deep < 0.0, "{deep} m inside a claw on flight {i}");
                touched += (deep > -40.0) as usize;
            }
        }
        assert!(touched > 50, "hardly came near: {touched}");
    }
}
