//! What there is to hear where the player is. Looks at the same world the player sees, a little of it each frame, and sums it
//! up in a `State` for the mixer. Everything here is plain arithmetic on the game's side, cheap enough to do every frame.

use std::f64::consts::{FRAC_PI_4, TAU};

use glam::{DVec2, DVec3, Vec3Swizzles, Vec4Swizzles, dvec2, vec3};

use super::mix::{Ground, State, Wave};
use crate::body::Bodies;
use crate::bowback::Heard;
use crate::flight::{EMBER, MOON, PLANET, SHIP};
use crate::planet::{PLANET_RADIUS, Surface, east_north_up};
use crate::ship::{self, lift};
use crate::storm;
use crate::terrain::locate;
use crate::view::View;
use crate::weather::Weather;

/// How the player sits or stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stance {
    /// Flying, as opposed to parked.
    pub aloft: bool,
    /// 0 in the lander, 1 outside, between while climbing in or out.
    pub out: f64,
    /// How often a foot has come down, and how hard the last time. 1 is an ordinary step.
    pub steps: u32,
    pub force: f64,
}

/// One frame of the game.
pub struct Here<'a> {
    pub bodies: &'a Bodies,
    pub view: &'a View,
    pub stance: Stance,
    /// Where the lander is, if it is not simply around the eye.
    pub lander: Option<DVec3>,
    pub ship: ship::State,
    /// The weather, if it is known, and the large animals that are near.
    pub clouds: Option<&'a Weather>,
    pub beasts: Option<[Heard; 2]>,
}

/// Ways to look for water and trees, all round.
const RAYS: usize = 12;
/// Metres to the first look along each and how much further every other one is.
const FIRST: f64 = 2.5;
const FURTHER: f64 = 1.55;
const LOOKS: usize = 16;
/// Looks at the ground in one frame.
const EACH_FRAME: usize = 5;
/// Thunder on its way here.
const ON_THE_WAY: usize = 24;
const SOUND: f64 = 343.0;

#[derive(Clone, Copy, Default)]
struct Ray {
    /// Nearest water this way: fresh, and the sea.
    fresh: Option<DVec3>,
    sea: Option<DVec3>,
    trees: f64,
    green: f64,
    /// The same while it is being worked out, and how many looks counted for the trees.
    found: [Option<DVec3>; 2],
    sum: [f64; 2],
    count: f64,
}

pub struct Ear {
    state: State,
    /// Eye and velocity a frame ago, from the middle of the body it was near.
    before: Option<(usize, DVec3, DVec3)>,
    /// A spot nearby that the map of `State::at` is measured from.
    anchor: Option<(usize, DVec3)>,
    rays: [Ray; RAYS],
    at: (usize, usize),
    under: Surface,
    under_at: DVec3,
    /// Nearest river: metres, its way, and rise over run along it.
    river: (f64, f64, f64),
    /// Stretches of the shore that are listened to.
    shores: [DVec3; 3],
    stance: Stance,
    flashes: [f64; 4],
    thunder: [(f64, f64, DVec3); ON_THE_WAY],
    clock: f64,
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Part of the way to a goal after `dt` seconds.
fn ease(dt: f64, seconds: f64) -> f64 {
    1.0 - (-dt / seconds).exp()
}

impl Default for Ear {
    fn default() -> Self {
        Self {
            state: State { on: 1.0, force: 1.0, ..Default::default() },
            before: None,
            anchor: None,
            rays: [Ray::default(); RAYS],
            at: (0, 0),
            under: Surface::default(),
            under_at: DVec3::ZERO,
            river: (1e4, 0.0, 0.0),
            shores: [DVec3::ZERO; 3],
            stance: Stance::default(),
            flashes: [f64::MIN; 4],
            thunder: [(f64::MAX, 0.0, DVec3::ZERO); ON_THE_WAY],
            clock: 0.0,
        }
    }
}

impl Ear {
    /// Listen for one frame that lasted `dt` seconds.
    pub fn hear(&mut self, here: &Here, dt: f64) -> State {
        if dt <= 0.0 {
            return self.state;
        }
        self.clock += dt;
        let list = here.bodies.list();
        let eye = here.view.eye;
        // The ship counts where it is now, everything else where it always is.
        let berth = here.ship.now.unwrap_or(here.bodies.ship.berth);
        let as_if = here.bodies.ship.berth.outside(berth.inside(eye));
        let away = |i: usize| list[i].away(if i == SHIP { as_if } else { eye });
        let body = (PLANET..=SHIP).min_by(|a, b| away(*a).total_cmp(&away(*b))).unwrap_or(PLANET);
        // Measured with the ship, or from the middle of the world.
        let place = if body == SHIP { berth.inside(eye) } else { eye - list[body].center() };
        let up = if body == SHIP { DVec3::Y } else { place.normalize() };
        let forward = here.view.rotation * DVec3::NEG_Z;
        let forward = if body == SHIP { berth.rotation.inverse() * forward } else { forward };
        let high = if body == SHIP { f64::MAX } else { list[body].altitude(eye) };
        let air = if body == PLANET { (-high.max(0.0) / 8_000.0).exp() } else { 0.0 };

        let (speed, pull) = match self.before {
            // A cut from one place to another is not a flight.
            Some((b, p, v)) if b == body && p.distance(place) < 200_000.0 => {
                let now = (place - p) / dt;
                (now, now - v)
            }
            _ => (DVec3::ZERO, DVec3::ZERO),
        };
        let first = self.before.is_none_or(|(b, p, _)| b != body || p.distance(place) > 200_000.0);
        self.before = Some((body, place, speed));
        let pull = pull.length() / dt;

        let s = &mut self.state;
        let was = std::mem::replace(&mut self.stance, here.stance);
        s.out = here.stance.out as f32;
        s.air = air as f32;
        s.sun = here.view.sun_dir.as_dvec3().dot(if body == SHIP { eye.normalize() } else { up }) as f32;

        // Things that happen.
        if here.stance.steps > was.steps && !first {
            s.steps += 1;
            s.force = here.stance.force as f32;
        }
        if was.aloft && !here.stance.aloft && !first {
            s.landings += 1;
            s.force = 0.9;
        }
        let open = s.doors % 2 == 1;
        if (!open && s.out > 0.0 && here.stance.out > was.out) || (open && here.stance.out < was.out) {
            // Two at once are none.
            s.doors += 1 + first as u32;
        }

        // A map that stays put, for everything that has a place of its own.
        let (east, north) = if body == SHIP { (DVec3::X, DVec3::NEG_Z) } else { let (e, n, _) = east_north_up(up); (e, n) };
        s.heading = forward.dot(east).atan2(forward.dot(north)) as f32;
        let anchor = match self.anchor {
            Some((b, a)) if b == body && a.distance(place) < 2_000.0 => a,
            _ => place,
        };
        self.anchor = Some((body, anchor));
        let off = place - anchor;
        s.at = dvec2(off.dot(east), off.dot(north)).as_vec2().to_array();

        // The ground below, and how far down it is.
        let above = match body {
            SHIP => 1.7,
            _ => (high - list[body].height(up, (high * 0.002).max(0.0)).max(if body == PLANET { 0.0 } else { f64::MIN })).max(0.0),
        };
        s.above = above as f32;
        let near_ground = body == PLANET && above < 2_500.0;
        if near_ground && self.under_at.distance(place) > (above * 0.05).max(0.7) {
            self.under_at = place;
            self.look_down(here, up, above);
        }
        if near_ground {
            self.look_round(here, place, [east, north]);
        }
        let s = &mut self.state;
        let slow = if first { 1.0 } else { ease(dt, 0.5) };
        let toward = |x: &mut f32, to: f64, by: f64| *x += ((to - *x as f64) * by) as f32;

        // Flight. Air pressure is felt and heard by its powers of ten.
        let fast = if body == SHIP { 0.0 } else { speed.length() };
        let press = 0.6 * air * fast * fast;
        let rush = ((press / 3.0).max(1.0).log10() / 6.4).min(1.0) * (1.0 - here.stance.out);
        toward(&mut s.rush, rush, ease(dt, 0.25));
        // Warm ground stirs the lowest few kilometres.
        let (storm, bolts) = storm::heard(here.view);
        let cloud = if body == PLANET { here.clouds.map_or(0.0, |c| c.thick(eye)) } else { 0.0 };
        toward(&mut s.cloud, cloud, ease(dt, 0.4));
        let rough = 0.22 + 0.45 * cloud + 0.45 * smooth(6_000.0, 2_500.0, high) * smooth(150.0, 700.0, above) + 0.5 * storm[0] as f64;
        toward(&mut s.rough, rough.min(1.0), slow);
        let hover = if here.stance.aloft { 0.42 * (list[body].gravity() / 9.8).sqrt().min(1.0) * smooth(2_500.0, 120.0, above) } else { 0.0 };
        let effort = if here.stance.aloft { 0.10 + hover + 0.42 * ((1.0 + pull / 20.0).ln() / 6.9).min(1.0) } else { 0.0 };
        toward(&mut s.engine, effort, ease(dt, if here.stance.aloft { 0.35 } else { 0.1 }));
        let heat = smooth(0.52, 0.85, rush);
        let warm = s.heat as f64;
        toward(&mut s.heat, heat, ease(dt, if heat > warm { 6.0 } else { 55.0 }));
        s.lander = here.lander.map_or(0.0, |l| l.distance(eye)) as f32;

        // Weather. Gusts are the same ones that bend the trees, see `wind_at` in forest.wgsl.
        let right = forward.cross(up).normalize_or(east);
        let gale = 1.0 + storm[3] as f64;
        // What grows around, and how much of the way round is water.
        let mean = self.rays.iter().map(|r| r.trees).sum::<f64>() / RAYS as f64;
        let trees = if near_ground { mean.powf(0.6) * smooth(1_500.0, 300.0, above) } else { 0.0 };
        toward(&mut s.trees, trees, slow);
        let green = self.rays.iter().map(|r| r.green).sum::<f64>() / RAYS as f64;
        toward(&mut s.green, if near_ground { green } else { 0.0 }, slow);
        let bare = if near_ground { smooth(900.0, 2_600.0, high - above) * (1.0 - 0.8 * mean) } else { 0.0 };
        toward(&mut s.bare, bare, slow);
        for (ear, side) in [-1.0, 1.0].into_iter().enumerate() {
            let gust = gust(place + right * side * 18.0, here.view.time) * gale * (1.0 + 0.5 * bare);
            // High up it never quite rests. Everywhere it comes quicker than it goes.
            let gust = gust.max(0.12 + 0.20 * bare) * (body == PLANET) as u32 as f64;
            let rises = gust > s.gusts[ear] as f64;
            toward(&mut s.gusts[ear], gust, ease(dt, if rises { 0.35 } else { 1.5 }));
        }
        toward(&mut s.rain, storm[1] as f64, ease(dt, 0.8));

        // Water.
        let way = |p: DVec3| { let d = p - place; d.dot(east).atan2(d.dot(north)) };
        let mut fresh = (1e4, 0.0, 0.0);
        let mut coast: [Option<(f64, f64, DVec3)>; 3] = [None; 3];
        if near_ground {
            fresh = self.river;
            for p in self.rays.iter().filter_map(|r| r.fresh) {
                let d = (p - place).reject_from(up).length();
                if d < fresh.0 {
                    fresh = (d, way(p), if d < self.river.0 - 30.0 { 0.0 } else { self.river.2 });
                }
            }
            let mut seen: Vec<_> = self.rays.iter().filter_map(|r| r.sea).map(|p| ((p - place).reject_from(up).length(), way(p), p)).collect();
            seen.sort_by(|a, b| a.0.total_cmp(&b.0));
            // The nearest stretch, and one further along to either side.
            coast[0] = seen.first().copied();
            if let Some(near) = coast[0] {
                let turn = |p: &&(f64, f64, DVec3)| (p.1 - near.1 + TAU * 1.5).rem_euclid(TAU) - TAU * 0.5;
                coast[1] = seen.iter().find(|p| (-1.9..-0.6).contains(&turn(p))).copied();
                coast[2] = seen.iter().find(|p| (0.6..1.9).contains(&turn(p))).copied();
            }
        }
        toward(&mut s.shore, fresh.0.min(400.0), slow);
        s.shore_way = fresh.1 as f32;
        toward(&mut s.runs, fresh.2, slow);
        for ((wave, shore), found) in s.waves.iter_mut().zip(&mut self.shores).zip(coast) {
            let Some((_, _, p)) = found else {
                toward(&mut wave.away, 4_000.0, ease(dt, 1.0));
                continue;
            };
            // Come from far off when there was none, and slide along the beach from then on.
            if wave.away > 3_600.0 || shore.distance(p) > 3_000.0 {
                *shore = p;
            }
            *shore = shore.lerp(p, ease(dt, 1.2));
            *wave = breaker(*shore, here.view.time);
            wave.away = (*shore - place).reject_from(up).length() as f32;
            wave.way = way(*shore) as f32;
        }

        for i in 0..2 {
            let beast = here.beasts.filter(|_| body == PLANET).map(|b| b[i]);
            s.beast_away[i] = beast.map_or(1e4, |b| b.at.distance(eye)) as f32;
            if let Some(b) = beast {
                s.beast_way[i] = way(b.at) as f32;
                s.beast_drinks[i] = b.drinks as u32 as f32;
                s.treads[i] = b.treads;
            }
        }

        // Thunder comes later than the light.
        for (flash, bolt) in self.flashes.iter_mut().zip(bolts) {
            // One stroke flickers several times.
            let dark = self.clock - *flash > 1.5;
            if bolt.w > 0.25 {
                *flash = self.clock;
            }
            if bolt.w > 0.25 && dark {
                let far = bolt.xyz().length() as f64 * 0.75;
                if far < 26_000.0 && air > 0.2 && let Some(free) = self.thunder.iter_mut().find(|t| t.0 == f64::MAX) {
                    *free = (self.clock + far / SOUND, far, bolt.xyz().as_dvec3().normalize());
                }
            }
        }
        if let Some(t) = self.thunder.iter_mut().find(|t| t.0 <= self.clock) {
            let to = if body == SHIP { berth.rotation.inverse() * t.2 } else { t.2 };
            s.thunders += 1;
            s.thunder = [t.1 as f32, to.dot(right) as f32];
            t.0 = f64::MAX;
        }

        // Other grounds.
        let (roof, hall) = if body == SHIP { aboard(place) } else { (0.0, 0.0) };
        let aboard = (body == SHIP) as u32 as f64;
        toward(&mut s.room, roof * here.stance.out, if first { 1.0 } else { ease(dt, 0.35) });
        toward(&mut s.hall, hall, slow);
        s.thrust = (here.ship.thrust.max(here.ship.brake) * aboard) as f32;
        let ride = [lift::LIFT, lift::CAR].map(|line| {
            let at = |t: f64| lift::offset(line, t);
            let whole = lift::seconds(line);
            let t = here.ship.lifts[line];
            if t <= 0.0 || t >= whole { 0.0 } else { (at((t + 0.05).min(whole)) - at((t - 0.05).max(0.0))).length() / 0.1 }
        });
        s.car = (ride[1] > ride[0]) as u32 as f32;
        toward(&mut s.ride, ride[0].max(ride[1]) * aboard, ease(dt, 0.12));
        let fire = if body == EMBER { smooth(260_000.0, 4_000.0, eye.distance(here.bodies.ember.fire())) * smooth(3_000.0, 0.0, above) } else { 0.0 };
        toward(&mut s.fire, fire, slow);
        s.ground = match body {
            PLANET => ground(&self.under),
            MOON => Ground { dust: 1.0, ..Default::default() },
            EMBER => Ground { crust: 1.0, ..Default::default() },
            _ => Ground { metal: 1.0, ..Default::default() },
        };
        *s
    }

    /// What is underfoot, and the river next to it.
    fn look_down(&mut self, here: &Here, up: DVec3, above: f64) {
        let planet = &here.bodies.planet;
        let detail = above * 0.03;
        let detail = if detail < 0.3 { 0.0 } else { detail };
        self.under = planet.surface(up, detail);
        let bank = self.under.bank as f64;
        if bank > 350.0 {
            self.river = (1e4, 0.0, 0.0);
            return;
        }
        let (east, north, _) = east_north_up(up);
        let step = |by: DVec3| planet.surface((up + by / PLANET_RADIUS).normalize(), 5.0);
        let (e, n) = (step(east * 6.0), step(north * 6.0));
        let away = dvec2(e.bank as f64 - bank, n.bank as f64 - bank).normalize_or(DVec2::Y);
        // Up and down the river from here.
        let along = (east * away.y - north * away.x) * 60.0;
        let fall = (step(along).river - step(-along).river).abs() / 120.0;
        self.river = (bank.max(0.0), (-away.x).atan2(-away.y), smooth(0.003, 0.05, fall));
    }

    /// Look a little further along the rays, for trees and water.
    fn look_round(&mut self, here: &Here, place: DVec3, [east, north]: [DVec3; 2]) {
        let planet = &here.bodies.planet;
        for _ in 0..EACH_FRAME {
            let (i, k) = self.at;
            let ray = &mut self.rays[i];
            // Never quite the same way twice.
            let way = (i as f64 + 0.35 * (self.clock * 7.0).sin()) * TAU / RAYS as f64;
            let toward = east * way.sin() + north * way.cos();
            let far = FIRST * FURTHER.powi(k as i32);
            let look = |far: f64| planet.surface((place + toward * far).normalize(), far * 0.08);
            let s = look(far);
            // The first steps say more about where the feet are than about where the player is.
            if (12.0..260.0).contains(&far) {
                ray.sum[0] += s.forest as f64;
                ray.sum[1] += (s.water <= s.height) as u32 as f64 * (s.moisture * 1.6).min(1.0) as f64 * (1.0 - (s.rock + s.snow + s.sand).min(1.0)) as f64;
                ray.count += 1.0;
            }
            let sea = s.height < 0.0 && s.water <= 0.0;
            let wet = s.water > s.height + 0.05;
            if wet && ray.found[sea as usize].is_none() {
                // Halve the way to where it begins a few times.
                let (mut dry, mut in_it) = (if k == 0 { 0.0 } else { far / FURTHER }, far);
                for _ in 0..5 {
                    let middle = (dry + in_it) * 0.5;
                    let s = look(middle);
                    if s.water > s.height + 0.05 { in_it = middle } else { dry = middle }
                }
                let dir = (place + toward * in_it).normalize();
                ray.found[sea as usize] = Some(dir * (PLANET_RADIUS + s.water));
            }
            if k + 1 < LOOKS {
                self.at.1 += 1;
                continue;
            }
            [ray.fresh, ray.sea] = std::mem::take(&mut ray.found);
            [ray.trees, ray.green] = ray.sum.map(|x| x / ray.count.max(1.0));
            (ray.sum, ray.count) = ([0.0; 2], 0.0);
            self.at = ((i + 5) % RAYS, 0);
        }
    }
}

/// How hard the wind blows on trees at a place. The same waves as `wind_at` in forest.wgsl.
fn gust(place: DVec3, time: f64) -> f64 {
    let p = place.map(|x| x.rem_euclid(4_096.0)) * (TAU / 4_096.0);
    let a = (p.dot(DVec3::new(17.0, -11.0, 13.0)) - time * 0.31).sin();
    let b = (p.dot(DVec3::new(-41.0, 53.0, 37.0)) - time * 0.83 + a * 1.3).sin();
    let c = (p.dot(DVec3::new(131.0, 97.0, -113.0)) - time * 1.9 + b).sin();
    (0.42 + 0.3 * a + 0.2 * b + 0.08 * c).clamp(0.05, 1.0)
}

/// What the mixer makes steps out of.
fn ground(s: &Surface) -> Ground {
    let water = smooth(0.02, 0.15, s.water - s.height) as f32;
    let snow = s.snow * (1.0 - water);
    let rock = s.rock * (1.0 - snow) * (1.0 - water);
    let sand = s.sand * (1.0 - rock) * (1.0 - snow) * (1.0 - water);
    let litter = (1.0 - water - snow - rock - sand).max(0.0) * (0.45 + 0.55 * s.forest.max(s.moisture));
    Ground { litter, sand, rock, snow, water, ..Default::default() }
}

/// Seconds from one wave to the next, as in surf.wgsl, which this follows so that what is heard is what is seen.
const BEAT: f64 = 9.5;

fn breaker(shore: DVec3, time: f64) -> Wave {
    let (_, u, v) = locate(shore.normalize());
    let p = dvec2(u, v).map(|x| ((x + 1.0) * PLANET_RADIUS * FRAC_PI_4).rem_euclid(4_096.0)) * (TAU / 4_096.0);
    let bend = p.dot(dvec2(17.0, 9.0)).sin() + 0.8 * (p.dot(dvec2(-11.0, 23.0)) + 1.7).sin() + 0.30 * (p.dot(dvec2(61.0, -38.0)) + 0.6).sin();
    let last = (time + bend) / BEAT;
    let size = |wave: f64| {
        let q = (vec3(wave as f32 + 7.0, 3.0, wave as f32 + 7.0) * 0.1031).fract_gl();
        let q = q + q.dot(q.yzx() + 33.33);
        let own = ((q.x + q.y) * q.z).rem_euclid(1.0) as f64;
        (0.55 + 0.45 * own) * (0.76 + 0.24 * (p.dot(dvec2(-23.0, 14.0)) + wave * 1.9).sin() + 0.13 * (p.dot(dvec2(83.0, 51.0)) + wave * 4.1).sin())
    };
    Wave { away: 0.0, way: 0.0, age: (last.rem_euclid(1.0) * BEAT) as f32, tall: size(last.floor()) as f32, next: size(last.floor() + 1.0) as f32 }
}

/// Whether a place aboard has a roof and air, and how large the room is, 0 a cabin to 1 the bay. On the ship's own axes.
fn aboard(p: DVec3) -> (f64, f64) {
    let end = lift::HOMES[lift::LIFT].as_dvec3() + lift::offset(lift::LIFT, f64::MAX);
    let from_end = (p - end).abs();
    if p.z > -31.0 {
        (1.0, 1.0)
    } else if p.z > -62.7 && p.y < 4.0 {
        (1.0, 0.12)
    } else if p.z > -90.0 && p.y < 17.0 {
        (1.0, 0.6)
    } else if p.z < -700.0 && p.x.abs() < 12.0 {
        (1.0, 0.35)
    } else if from_end.y < 6.0 && from_end.x.max(from_end.z) < 40.0 && from_end.x.max(from_end.z) > lift::HALF as f64 {
        // The platform at the bow tower lies open to space.
        (0.0, 0.0)
    } else {
        (1.0, 0.0)
    }
}
