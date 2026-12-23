//! The player: flying the lander, touching down, walking, and coming back.
//!
//! Everything here is plain simulation on f64 world positions. It never draws,
//! so the same code runs in the window, in tests and in scripted trips.

use crate::forest::Trunk;
use crate::input::Controls;
use crate::planet::{PLANET_RADIUS, Planet};
use crate::view::View;
use glam::{DQuat, DVec2, DVec3, dvec2};

/// Where a trip starts, metres above the sea.
pub const ORBIT_HEIGHT: f64 = 400_000.0;
/// Eye above the skids while flying or parked.
const COCKPIT: f64 = 2.6;
/// Skid spread from the middle of the lander.
const SKIDS: f64 = 1.9;
/// Steepest ground the lander rests on, as rise over run.
const LANDABLE: f64 = 0.42;
const EYE: f64 = 1.68;
/// How close the middle of a body gets to a tree.
const BODY: f64 = 0.45;
/// How long the act button is held to set a course.
const HOLD_SECONDS: f64 = 0.55;
const FOV: f64 = 0.96;
/// Getting in or out.
const CLIMB_SECONDS: f64 = 1.5;

/// Where the ground is. Tests and distant flight use the planet itself. Near the
/// ground the app passes what is drawn, so feet meet the visible surface.
pub struct Ground<'a> {
    pub planet: &'a Planet,
    pub drawn: Option<&'a dyn Fn(DVec3) -> Option<f64>>,
    /// Trees close enough to bump into.
    pub trunks: &'a [Trunk],
}

impl Ground<'_> {
    /// Metres above sea level of the solid ground.
    pub fn height(&self, dir: DVec3) -> f64 {
        self.drawn
            .and_then(|f| f(dir))
            .unwrap_or_else(|| self.planet.height(dir, 0.0))
    }

    /// Solid ground or water, whichever is higher.
    fn top(&self, dir: DVec3, detail: f64) -> f64 {
        if detail == 0.0 {
            return self.height(dir).max(self.planet.surface(dir, 0.0).water);
        }
        let s = self.planet.surface(dir, detail);
        s.height.max(s.water)
    }

    fn depth(&self, dir: DVec3) -> f64 {
        self.planet.surface(dir, 0.0).water - self.height(dir)
    }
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
}

impl Hint {
    pub const COUNT: usize = 7;
}

#[derive(Clone, Copy, Debug)]
struct Course {
    goal: Goal,
    time: f64,
    /// Remaining distance shrinks by this fraction each second.
    range_rate: f64,
    height_rate: f64,
}

#[derive(Clone, Copy, Debug)]
enum Goal {
    Land { landmark: DVec3, landing: DVec3 },
    Orbit { look_back: DVec3 },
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
    /// Vertical speed while in the air.
    fall: Option<f64>,
    dip: DVec2,
    steps: u32,
}

#[derive(Clone, Copy, Debug)]
enum Mode {
    Fly,
    Parked,
    Walk(Walker),
    /// Climbing in or out. The eye moves between two known places.
    Climb { walker: Walker, out: bool, time: f64 },
}

pub struct Player {
    mode: Mode,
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
    blocked: Option<Hint>,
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
            blocked: None,
        }
    }

    /// Put the player on foot at a place, for tests and shortcuts.
    pub fn on_foot(planet: &Planet, dir: DVec3, look: DVec3) -> Self {
        let mut p = Self::in_orbit(planet);
        let ground = Ground { planet, drawn: None, trunks: &[] };
        let heading = tangent(look, dir);
        let parked = walk_over(dir, -heading, 7.0);
        p.lander.position = parked * (PLANET_RADIUS + ground.height(parked));
        p.lander.up = ground_normal(&ground, parked, SKIDS);
        p.lander.heading = heading;
        p.look = look.normalize();
        p.mode = Mode::Walk(Walker::standing(&ground, dir));
        p
    }

    pub fn step(&mut self, ground: &Ground, controls: &Controls, dt: f64) {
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
        let far = self.lander.position.length() - PLANET_RADIUS > 60_000.0;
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
            self.substep(ground, &part, pressed && first, jump && first, dt / n);
        }
        if matches!(self.mode, Mode::Fly) {
            self.choose_course(ground.planet, controls, dt);
        } else {
            self.aim = None;
        }
    }

    fn substep(&mut self, ground: &Ground, c: &Controls, pressed: bool, jump: bool, dt: f64) {
        match self.mode {
            Mode::Fly => self.fly(ground, c, dt),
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
                walker.step(ground, c, self.look, jump, dt);
                self.look = carry(self.look, before, walker.feet.normalize());
                self.turn(c.look, walker.feet.normalize());
                self.mode = if pressed && self.near_door(&walker) {
                    self.spent = true;
                    Mode::Climb { walker, out: false, time: 0.0 }
                } else {
                    Mode::Walk(walker)
                };
            }
        }
    }

    // Flying ---------------------------------------------------------------

    fn fly(&mut self, ground: &Ground, c: &Controls, dt: f64) {
        let up = self.lander.position.normalize();
        // Skids up to the ground: the only distance that matters when landing.
        let detail = (self.lander.position.length() - PLANET_RADIUS).abs() * 0.001;
        let floor = PLANET_RADIUS + ground.top(up, if detail < 1.0 { 0.0 } else { detail });
        let clear = (self.lander.position.length() - floor).max(0.0);
        if c.cancel {
            self.course = None;
        }

        let look_before = self.look;
        let mut wanted = match self.course {
            Some(mut course) => {
                course.time += dt;
                let v = self.follow(ground, &course, c, clear, up, dt);
                self.course = (!self.finished(&course)).then_some(course);
                v
            }
            None => {
                self.turn(c.look, up);
                let right = self.look.cross(up).normalize();
                let wish = self.look * c.travel.y + right * c.travel.x + up * c.climb;
                wish.clamp_length_max(1.0) * top_speed(clear) * if c.fast { 2.2 } else { 1.0 }
            }
        };

        // Sinking slows with height, so the last metres are always gentle.
        let sink = -wanted.dot(up);
        let gentle = 0.36 * clear + 0.45;
        if sink > gentle {
            wanted += up * (sink - gentle);
        }
        if clear < 30.0 && c.climb < 0.1 && self.course.is_none() {
            let side = wanted - up * wanted.dot(up);
            wanted -= side * (1.0 - smooth(clear / 30.0)) * 0.5;
        }

        let ease = if self.course.is_some() { 0.5 } else { 0.45 };
        let mut v = self.lander.velocity.lerp(wanted, 1.0 - (-dt / ease).exp());
        v = self.stay_above(ground, v, up);
        self.lander.velocity = v;
        let moved = self.lander.position + v * dt;
        let new_up = moved.normalize();
        let new_floor = PLANET_RADIUS + ground.top(new_up, if detail < 1.0 { 0.0 } else { detail });
        self.lander.position = new_up * moved.length().clamp(new_floor, PLANET_RADIUS + 2.0e6);
        self.lander.velocity = carry(self.lander.velocity, up, new_up);
        self.look = carry(self.look, up, new_up);
        self.guide = carry(self.guide, up, new_up);
        self.lander.up = new_up;
        self.lander.heading = tangent(self.look, new_up);

        // Lean into turns.
        let turned = signed_yaw(look_before, self.look, new_up) / dt;
        let side = v.dot(self.look.cross(new_up).normalize()) / top_speed(clear).max(1.0);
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
            let need = PLANET_RADIUS + ground.top(dir, reach * 0.05) + margin;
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
        } else if slope > LANDABLE {
            Some(Hint::TooSteep)
        } else {
            None
        };
        if self.blocked.is_some() || c.climb > 0.1 {
            return;
        }
        let impact = self.lander.velocity.dot(up).min(0.0);
        self.lander.velocity = DVec3::ZERO;
        self.lander.sag = dvec2(0.0, impact);
        self.course = None;
        self.glance = DVec2::ZERO;
        self.walked = false;
        self.mode = Mode::Parked;
    }

    /// Legs compress, the hull leans to the ground, then everything is still.
    fn settle(&mut self, ground: &Ground, dt: f64) {
        let l = &mut self.lander;
        let up = l.position.normalize();
        let rest = PLANET_RADIUS + seat(ground, up, l.heading);
        let r = l.position.length();
        l.position = up * (r + (rest - r) * (1.0 - (-dt / 0.35).exp()));
        l.up = l.up.lerp(ground_normal(ground, up, SKIDS), 1.0 - (-dt / 0.45).exp()).normalize();
        l.sag = spring(l.sag, 5.0, 0.55, dt);
        self.bank *= (-dt / 0.3).exp();
    }

    // Courses --------------------------------------------------------------

    fn choose_course(&mut self, planet: &Planet, c: &Controls, dt: f64) {
        self.aim = if self.course.is_some() { None } else { self.look_for_place(planet) };
        let (Some(aim), true, false) = (self.aim, c.act, self.spent) else { return };
        self.held += dt;
        if self.held >= HOLD_SECONDS {
            self.spent = true;
            self.held = 0.0;
            self.set_course(planet, aim);
        }
    }

    /// What a held button would pick right now.
    fn look_for_place(&self, planet: &Planet) -> Option<Aim> {
        let eye = self.lander.position;
        let up = eye.normalize();
        let height = eye.length() - PLANET_RADIUS;
        let landmark = surface_point(planet, planet.site().landmark);
        let to = landmark - eye;
        let close = to.normalize().dot(self.look) > 0.09_f64.cos();
        if close && ray_to_sphere(eye, to.normalize(), PLANET_RADIUS).is_none_or(|t| t > to.length() * 0.98) {
            return Some(Aim::Place(landmark));
        }
        if let Some(t) = ray_to_sphere(eye, self.look, PLANET_RADIUS) {
            let hit = (eye + self.look * t).normalize();
            let place = surface_point(planet, hit);
            return (height > 300.0 && planet.surface(hit, 200.0).water < planet.height(hit, 200.0))
                .then_some(Aim::Place(place));
        }
        (self.look.dot(up) > 0.35 && height < ORBIT_HEIGHT * 0.7).then_some(Aim::Orbit)
    }

    pub fn set_course(&mut self, planet: &Planet, aim: Aim) {
        let position = self.lander.position;
        let up = position.normalize();
        self.glance = DVec2::ZERO;
        self.guide = self.look;
        self.course = Some(match aim {
            Aim::Orbit => Course {
                // Leaving the site, the ridge is what falls away below.
                goal: Goal::Orbit {
                    look_back: if arc(up, planet.site().landmark) < 40_000.0 {
                        surface_point(planet, planet.site().landmark)
                    } else {
                        position + tangent(self.look, up) * 4_000.0
                    },
                },
                time: 0.0,
                range_rate: 0.0,
                height_rate: 0.145,
            },
            Aim::Place(landmark) => {
                let landing = find_landing(planet, landmark, position);
                let ground = PLANET_RADIUS + planet.height(landing, 0.0);
                let height = (position.length() - ground).max(60.0);
                let range = arc(up, landing).max(150.0);
                // Both distances shrink together, so the ground always seems to
                // rush at the same pace. The end values set the glide angle.
                let time = ((height.hypot(range) / 25.0).ln() * 8.6).max(12.0);
                Course {
                    goal: Goal::Land { landmark, landing },
                    time: 0.0,
                    range_rate: (range / 60.0).ln().max(0.5) / time,
                    height_rate: (height / 14.0).ln().max(0.5) / time,
                }
            }
        });
    }

    fn finished(&self, course: &Course) -> bool {
        matches!(course.goal, Goal::Orbit { .. })
            && self.lander.position.length() - PLANET_RADIUS > ORBIT_HEIGHT * 0.985
    }

    /// Velocity that follows the course, plus whatever the player adds.
    fn follow(&mut self, ground: &Ground, course: &Course, c: &Controls, clear: f64, up: DVec3, dt: f64) -> DVec3 {
        let position = self.lander.position;
        let start = smooth(course.time / 5.0);
        let (velocity, target, pace) = match course.goal {
            Goal::Land { landmark, landing } => {
                let base = PLANET_RADIUS + ground.planet.height(landing, 0.0);
                let height = (position.length() - base).max(0.0);
                let range = arc(up, landing);
                // Swing in from the side that puts the landmark behind the landing.
                let onward = tangent(landmark - landing * landmark.dot(landing), landing);
                let gate = walk_over(landing, -onward, range * 0.45 * smooth(range / 400.0));
                let towards = if range > 1.0 { tangent(gate - up * gate.dot(up), up) } else { DVec3::ZERO };
                // The last stretch closes faster, so the lander arrives rather than hovers.
                let near = 1.0 - smooth((height - 15.0) / 120.0);
                let along = range * (course.range_rate + near * 0.22);
                let down = height * (course.height_rate + near * 0.2) + 0.5;
                // Hold height until the spot is close enough to drop onto.
                let hold = smooth(1.6 - range / (height * 6.0 + 12.0));
                let pace = (along.hypot(down)).max(4.0);
                (towards * along - up * down * hold, aim_point(position, landmark, up), pace)
            }
            Goal::Orbit { look_back } => {
                let height = position.length() - PLANET_RADIUS;
                let left = (ORBIT_HEIGHT - height).max(0.0);
                let rise = (course.height_rate * (clear + 25.0)).min(left * 0.25 + 400.0);
                let out = rise * 0.75 * smooth((clear - 200.0) / 4_000.0);
                let heading = tangent(self.look, up);
                let horizon = heading - up * 0.42 * smooth((height - 40_000.0) / 250_000.0);
                let back = look_back - position;
                let w = smooth((clear - 6_000.0) / 90_000.0);
                let target = back.normalize().lerp(horizon.normalize(), w).normalize();
                (up * rise + heading * out, target, rise.max(4.0))
            }
        };

        // Sticks lean on the course instead of fighting it.
        let ahead = tangent(self.look, up);
        let right = ahead.cross(up);
        let pull = if c.travel.y < 0.0 { 1.0 + 0.8 * c.travel.y } else { 1.0 + 0.7 * c.travel.y };
        let nudge = right * c.travel.x * 0.55 + up * c.climb * 0.6;
        let velocity = velocity * start * pull + nudge * pace * if c.fast { 1.5 } else { 1.0 };

        // Glance around freely. The view drifts back to the landmark on its own.
        if c.look.length() > 1e-5 {
            self.glance_idle = 0.0;
        }
        self.glance_idle += dt;
        self.glance += c.look;
        self.glance = self.glance.clamp(dvec2(-2.6, -1.2), dvec2(2.6, 1.2));
        self.glance *= (-dt * smooth((self.glance_idle - 0.7) / 1.2) / 0.8).exp();

        let ease = 1.0 - (-dt * smooth(course.time / 2.5) / 0.55).exp();
        self.guide = self.guide.lerp(target, ease).normalize();
        self.look = turned(self.guide, self.glance, up);
        velocity
    }
}

impl Player {
    fn turn(&mut self, by: DVec2, up: DVec3) {
        self.look = turned(self.look, by, up);
    }

    /// Where someone stands after stepping out: ahead and to the left.
    fn door(&self, ground: &Ground) -> DVec3 {
        let up = self.lander.position.normalize();
        let left = up.cross(self.lander.heading);
        let step = |a: f64, b: f64| walk_over(up, (self.lander.heading * a + left * b).normalize(), a.hypot(b));
        // The flattest of a few spots, so nobody steps onto a boulder.
        [(2.6, 1.6), (2.6, -1.6), (1.0, 3.0), (1.0, -3.0)]
            .map(|(a, b)| step(a, b))
            .into_iter()
            .max_by(|a, b| ground_normal(ground, *a, 0.6).dot(up).total_cmp(&ground_normal(ground, *b, 0.6).dot(up)))
            .unwrap()
    }

    fn near_door(&self, walker: &Walker) -> bool {
        self.lander.position.distance(walker.feet) < 5.5
    }

    fn cockpit(&self) -> DVec3 {
        self.lander.position + self.lander.up * (COCKPIT + self.lander.sag.x)
    }

    pub fn eye(&self) -> Eye {
        let (position, roll) = match &self.mode {
            Mode::Fly | Mode::Parked => (self.cockpit(), self.bank),
            Mode::Walk(w) => w.eye(self.look, self.clock),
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
        let up = position.normalize();
        let level = View::look_at(DVec3::ZERO, self.look, up);
        Eye { position, rotation: level * DQuat::from_rotation_z(-roll), fov_y: FOV * 0.36_f64.powf(smooth(self.zoom)) }
    }

    pub fn look(&self) -> DVec3 {
        self.look
    }

    /// Close enough to climb back in.
    pub fn near_lander(&self) -> bool {
        matches!(&self.mode, Mode::Walk(w) if self.near_door(w))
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
            Goal::Land { landmark, .. } => Some(landmark),
            Goal::Orbit { .. } => None,
        }
    }

    pub fn on_course(&self) -> bool {
        self.course.is_some()
    }

    pub fn walking(&self) -> bool {
        matches!(self.mode, Mode::Walk(_))
    }

    pub fn parked(&self) -> bool {
        matches!(self.mode, Mode::Parked)
    }

    /// Eye height above the solid ground straight below, metres.
    pub fn clearance(&self, ground: &Ground) -> f64 {
        let eye = self.eye().position;
        eye.length() - PLANET_RADIUS - ground.height(eye.normalize())
    }

    /// How far the soles are from the ground below them, or None when not standing.
    pub fn foot_gap(&self, ground: &Ground) -> Option<f64> {
        match &self.mode {
            Mode::Walk(w) if w.fall.is_none() => {
                Some(w.feet.length() - PLANET_RADIUS - ground.height(w.feet.normalize()))
            }
            _ => None,
        }
    }

    pub fn steps_taken(&self) -> u32 {
        match &self.mode {
            Mode::Walk(w) => w.steps,
            _ => 0,
        }
    }

    pub fn lander(&self) -> (DVec3, DQuat) {
        let l = &self.lander;
        let ahead = tangent(l.heading, l.up);
        (l.position + l.up * l.sag.x, View::look_at(DVec3::ZERO, ahead, l.up))
    }

    /// Whether the player's last change of state was what this hint asks for.
    pub fn just_did(&self, hint: Hint) -> bool {
        match hint {
            Hint::SetCourse | Hint::ReturnToOrbit => self.course.is_some_and(|c| c.time < 0.5),
            Hint::StepOut => matches!(self.mode, Mode::Climb { out: true, .. }),
            Hint::GetIn => matches!(self.mode, Mode::Climb { out: false, .. }),
            Hint::LiftOff => matches!(self.mode, Mode::Fly),
            Hint::TooSteep | Hint::Water => false,
        }
    }

    pub fn hint(&self) -> Option<Hint> {
        match &self.mode {
            Mode::Fly => self.blocked.or(match self.aim? {
                Aim::Place(_) => Some(Hint::SetCourse),
                Aim::Orbit => Some(Hint::ReturnToOrbit),
            }),
            Mode::Parked => Some(if self.walked { Hint::LiftOff } else { Hint::StepOut }),
            Mode::Walk(w) if self.near_door(w) => Some(Hint::GetIn),
            _ => None,
        }
    }
}

// Walking ------------------------------------------------------------------

impl Walker {
    fn standing(ground: &Ground, dir: DVec3) -> Self {
        let r = PLANET_RADIUS + ground.height(dir);
        Self {
            feet: dir * r,
            velocity: DVec3::ZERO,
            ride: r,
            phase: 0.0,
            from: r,
            to: r,
            left: false,
            fall: None,
            dip: DVec2::ZERO,
            steps: 0,
        }
    }

    fn step(&mut self, ground: &Ground, c: &Controls, look: DVec3, jump: bool, dt: f64) {
        let up = self.feet.normalize();
        let ahead = tangent(look, up);
        let right = ahead.cross(up);
        let mut wish = (ahead * c.travel.y + right * c.travel.x).clamp_length_max(1.0);
        // Backwards and sideways are slower than forwards.
        wish *= 1.0 - 0.3 * smooth(-wish.dot(ahead));

        let going = self.velocity.length();
        if wish.length() > 0.01 {
            let along = wish.normalize();
            let at = |d: f64| ground.height(walk_over(up, along, d));
            let grade = (at(0.7) - at(-0.3)) / 1.0;
            // People slow on climbs and on steep drops, and are quickest just downhill.
            let ease = (-2.6 * (grade + 0.05).abs()).exp() / 0.88;
            wish *= if c.fast { 5.2 } else { 2.3 } * ease.clamp(0.12, 1.1);
            // Too steep to stand: no further that way.
            if grade > 1.5 || ground.depth(walk_over(up, along, 0.8)).max(0.0) > 1.0 {
                wish = DVec3::ZERO;
            }
        }
        let grip = if self.fall.is_some() { 1.2 } else { 0.16 };
        self.velocity = self.velocity.lerp(wish, 1.0 - (-dt / grip).exp());

        let before = self.feet;
        let mut moved = before + self.velocity * dt;
        for t in ground.trunks {
            let gap = moved - t.base;
            let gap = gap - up * gap.dot(up);
            let touch = t.radius as f64 + BODY;
            if gap.length() < touch {
                // Slide round the bark instead of stopping dead.
                let out = gap.normalize_or(ahead);
                moved += out * (touch - gap.length());
                self.velocity -= out * self.velocity.dot(out).min(0.0);
            }
        }
        let dir = moved.normalize();
        self.velocity = carry(self.velocity, up, dir);
        let solid = PLANET_RADIUS + ground.height(dir);
        let speed = self.velocity.length();

        if jump && self.fall.is_none() {
            self.fall = Some(3.1);
        }
        if let Some(v) = self.fall {
            let v = v - 9.8 * dt;
            let r = before.length() + v * dt;
            if r <= solid {
                self.fall = None;
                self.dip.y = v * 0.55;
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
                    self.dip.y -= 0.05 + 0.035 * speed;
                }
                self.from = solid;
                let next = walk_over(dir, self.velocity.normalize(), stride * (1.0 - self.phase));
                self.to = PLANET_RADIUS + ground.height(next);
            }
            // Hips travel in straight lines between footfalls, so small bumps
            // are stepped over and big ones are climbed.
            let line = self.from + (self.to - self.from) * self.phase;
            let ride = solid + (line - solid) * smooth(speed / 0.8);
            self.ride += (ride - self.ride) * (1.0 - (-dt / 0.09).exp());
            self.ride = self.ride.clamp(solid - 0.35, solid + 0.45);
        }
        self.dip = spring(self.dip, 11.0, 0.6, dt);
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

/// Metres per second at full stick. Rises with height so the ground always
/// passes at a similar angle.
fn top_speed(clear: f64) -> f64 {
    (15.0 + 0.32 * clear).min(140_000.0)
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
    let h = |v: DVec3| ground.height(walk_over(dir, v, reach));
    let slope = |v: DVec3| (h(v) - h(-v)) / (2.0 * reach);
    (dir - a * slope(a) - b * slope(b)).normalize()
}

/// Average ground under the four skids.
fn seat(ground: &Ground, dir: DVec3, heading: DVec3) -> f64 {
    let ahead = tangent(heading, dir);
    let side = dir.cross(ahead);
    let corner = |a: f64, b: f64| ground.height(walk_over(dir, (ahead * a + side * b).normalize(), SKIDS));
    [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)].iter().map(|(a, b)| corner(*a, *b)).sum::<f64>() / 4.0
}

/// Where a lander standing at `dir` rests, leaning with the ground.
pub fn parked(ground: &Ground, dir: DVec3, heading: DVec3) -> (DVec3, DQuat) {
    let up = ground_normal(ground, dir, SKIDS);
    let position = dir * (PLANET_RADIUS + seat(ground, dir, heading));
    (position, View::look_at(DVec3::ZERO, tangent(heading, up), up))
}

/// Dry, flat ground near a place. The authored site has its own clearing.
fn find_landing(planet: &Planet, landmark: DVec3, from: DVec3) -> DVec3 {
    let site = planet.site();
    let goal = landmark.normalize();
    if arc(goal, site.landmark) < 100.0 {
        return site.landing;
    }
    let ground = Ground { planet, drawn: None, trunks: &[] };
    let back = tangent(from, goal);
    let side = goal.cross(back);
    let score = |dir: DVec3, far: f64| {
        let s = planet.surface(dir, 0.0);
        let slope = 1.0 - ground_normal(&ground, dir, 6.0).dot(dir);
        let wet = if s.water > s.height - 0.5 { 1e3 } else { 0.0 };
        slope * 60.0 + s.forest as f64 + far / 3_000.0 + wet
    };
    (0..240)
        .map(|i| {
            let far = 12.0 * i as f64;
            let turn = i as f64 * 2.399_963;
            let dir = walk_over(goal, back * turn.cos() + side * turn.sin(), far);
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

/// One planet for all tests: shaping it takes a while.
#[cfg(test)]
pub fn test_planet() -> &'static Planet {
    static PLANET: std::sync::LazyLock<Planet> = std::sync::LazyLock::new(|| Planet::new(1));
    &PLANET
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
        let g = Ground { planet, drawn: None, trunks: &trunks };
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

    /// Full stick into whatever is ahead, from high to low, must never go under.
    #[test]
    fn never_through_the_ground() {
        let planet = test_planet();
        let g = Ground { planet, drawn: None, trunks: &[] };
        let mut p = Player::in_orbit(planet);
        let c = Controls { travel: dvec2(0.0, 1.0), fast: true, ..Default::default() };
        for i in 0..5_000 {
            p.step(&g, &Controls { climb: if i % 900 > 850 { 1.0 } else { 0.0 }, ..c }, DT);
            assert!(p.clearance(&g) > 1.0, "{} m at frame {i}", p.clearance(&g));
        }
    }
}
