//! How a bowback carries itself: feet first, then the body over them, then whatever hangs from the body.
//!
//! Works on a flat map in metres, y up. A foot that is down stays exactly where it was set until its turn comes. Both
//! ends of the back ride on springs over their own two feet, the hind end is led by the front one, and neck, tail and
//! moss come after. Nothing here is recorded: the same rules walk it over any ground.

use glam::{DQuat, DVec2, DVec3, Vec3, dvec2, dvec3, vec3};
use std::f64::consts::{PI, TAU};

use super::shape::{Bone, Plan};

/// Height of the ground at a place on the map.
pub trait Floor {
    fn height(&self, at: DVec2) -> f64;

    fn normal(&self, at: DVec2) -> DVec3 {
        let e = 0.35;
        let slope = |v: DVec2| (self.height(at + v) - self.height(at - v)) / (2.0 * e);
        dvec3(-slope(dvec2(e, 0.0)), 1.0, -slope(dvec2(0.0, e))).normalize()
    }
}

impl<F: Fn(DVec2) -> f64> Floor for F {
    fn height(&self, at: DVec2) -> f64 {
        self(at)
    }
}

/// Share of a stride that a foot spends on the ground. A little over three quarters: only one is ever in the air.
const DOWN: f64 = 0.76;
/// Metres a foot is lifted.
const LIFT: f64 = 0.62;
/// How far the body sinks below standing straight, so that no knee locks.
const CROUCH: f64 = 0.10;
/// The most a joint of the neck bends, radians.
const STIFF: f64 = 0.40;

/// What it is trying to do.
#[derive(Clone, Copy, Debug)]
pub struct Wish {
    /// Metres per second.
    pub speed: f64,
    /// Where to walk, as an angle from z towards x.
    pub heading: f64,
    pub head: Head,
    /// A place its face turns to.
    pub look: Option<DVec3>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Head {
    /// Low and ahead, nodding with the steps.
    Carried,
    /// Up, to see and be seen.
    Raised,
    /// Down at this place, to drink.
    Down(DVec3),
}

/// Pulled towards a goal by a spring and slowed by a damper.
#[derive(Clone, Copy, Debug, Default)]
struct Spring<T> {
    at: T,
    speed: T,
}

impl<T> Spring<T>
where
    T: Copy + std::ops::Sub<Output = T> + std::ops::Add<Output = T> + std::ops::Mul<f64, Output = T>,
{
    /// `quick` is in radians per second, `calm` is 1 for no overshoot.
    fn pull(&mut self, goal: T, quick: f64, calm: f64, dt: f64) {
        let force = (goal - self.at) * (quick * quick) - self.speed * (2.0 * calm * quick);
        self.speed = self.speed + force * dt;
        self.at = self.at + self.speed * dt;
    }
}

#[derive(Clone, Copy, Debug)]
struct Foot {
    /// Middle of the sole.
    at: DVec3,
    yaw: f64,
    /// Where it was picked up, while it is in the air.
    from: Option<(DVec3, f64)>,
    to: DVec3,
    /// How far through the air it is, 0 to 1.
    through: f64,
}

/// One end of the back.
#[derive(Clone, Copy, Debug, Default)]
struct End {
    at: DVec2,
    yaw: f64,
    /// Ground height it rides on, how far it leans to a side in metres, and how far it rolls.
    height: Spring<f64>,
    sway: Spring<f64>,
    roll: Spring<f64>,
}

impl End {
    fn ahead(&self) -> DVec3 {
        way(self.yaw)
    }
    fn left(&self) -> DVec3 {
        way(self.yaw + PI / 2.0)
    }
}

fn way(yaw: f64) -> DVec3 {
    dvec3(yaw.sin(), 0.0, yaw.cos())
}

fn turned(from: f64, to: f64) -> f64 {
    (to - from + PI).rem_euclid(TAU) - PI
}

fn flat(v: DVec3) -> DVec2 {
    dvec2(v.x, v.z)
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The skeleton at one moment, around `origin` on the map.
#[derive(Clone, Debug, Default)]
pub struct Pose {
    pub origin: DVec3,
    pub bones: Vec<Bone>,
    /// For each joint of back, neck and tail: how far what hangs there trails behind.
    pub drag: Vec<Vec3>,
}

pub struct Walker {
    plan: Plan,
    /// Along the body, where the hind and the front legs stand at rest.
    ends: [f64; 2],
    hind: End,
    front: End,
    pub speed: f64,
    /// How often a foot has come down.
    pub treads: u32,
    phase: f64,
    feet: Vec<Foot>,
    /// Where each leg comes in the stride.
    order: Vec<f64>,
    head: Spring<DVec3>,
    face: Spring<DVec3>,
    tail: Vec<DVec3>,
    trails: Vec<Spring<DVec3>>,
    /// How much every joint of the neck bends, up and down and to the sides.
    curl: DVec2,
    /// How far it has let its shoulders down to drink.
    bow: Spring<f64>,
    /// Middle of the back, which sinks and rises after its ends.
    arch: Spring<f64>,
}

impl Walker {
    pub fn new(plan: &Plan, at: DVec2, yaw: f64, floor: &impl Floor) -> Self {
        let mean = |front: bool| {
            let z: Vec<f64> = plan.legs.iter().filter(|l| l.front == front).map(|l| l.sole.z as f64).collect();
            z.iter().sum::<f64>() / z.len() as f64
        };
        let ends = [mean(false), mean(true)];
        let place = |z: f64| {
            let p = at + flat(way(yaw)) * z;
            End { at: p, yaw, height: Spring { at: floor.height(p), speed: 0.0 }, ..Default::default() }
        };
        let (hind, front) = (place(ends[0]), place(ends[1]));
        let feet = (plan.legs.iter())
            .map(|l| {
                let p = at + flat(way(yaw)) * l.sole.z as f64 + flat(way(yaw + PI / 2.0)) * l.sole.x as f64;
                let p = dvec3(p.x, floor.height(p), p.y);
                Foot { at: p, yaw, from: None, to: p, through: 0.0 }
            })
            .collect();
        // Left hind, left front, right hind, right front, evenly spread. More legs fill in between from the back.
        let mut z: Vec<f32> = plan.legs.iter().map(|l| l.sole.z).collect();
        z.sort_by(f32::total_cmp);
        z.dedup();
        let order = plan.legs.iter().map(|l| {
            let row = z.iter().position(|o| *o == l.sole.z).unwrap() as f64 / z.len() as f64 * 0.5;
            1.0 - (row + if l.sole.x > 0.0 { 0.0 } else { 0.5 })
        });
        let count = plan.back.len() + plan.neck.len() + plan.tail.len();
        let mut w = Self {
            order: order.collect(),
            plan: plan.clone(),
            ends,
            hind,
            front,
            speed: 0.0,
            treads: 0,
            phase: 0.0,
            feet,
            head: Spring::default(),
            face: Spring { at: way(yaw), speed: DVec3::ZERO },
            tail: Vec::new(),
            trails: vec![Spring::default(); count],
            curl: DVec2::ZERO,
            bow: Spring::default(),
            arch: Spring::default(),
        };
        w.head.at = w.head_goal(Head::Carried, None);
        w.tail = w.tail_goal();
        (0..40).for_each(|_| w.curl_up());
        let pose = w.joints();
        w.trails.iter_mut().zip(pose).for_each(|(t, j)| t.at = j);
        w
    }

    /// Between the shoulders, on the ground.
    pub fn at(&self) -> DVec2 {
        self.front.at
    }

    pub fn yaw(&self) -> f64 {
        self.front.yaw
    }

    pub fn face(&self) -> (DVec3, DVec3) {
        (*self.neck().last().unwrap(), self.face.at.normalize_or(DVec3::Z))
    }

    /// Soles that are on the ground.
    pub fn planted(&self) -> impl Iterator<Item = (usize, DVec3)> {
        self.feet.iter().enumerate().filter(|(_, f)| f.from.is_none()).map(|(i, f)| (i, f.at))
    }

    fn end(&self, front: bool) -> (&End, f64) {
        if front { (&self.front, self.ends[1]) } else { (&self.hind, self.ends[0]) }
    }

    /// Where a point of the resting body is now. Points between the ends follow both.
    fn carry(&self, p: Vec3) -> DVec3 {
        let u = (p.z as f64 - self.ends[0]) / (self.ends[1] - self.ends[0]);
        let k = u.clamp(0.0, 1.0);
        let base = |e: &End| dvec3(e.at.x, e.height.at - CROUCH, e.at.y) + e.left() * e.sway.at;
        let (h, f) = (base(&self.hind), base(&self.front));
        let ahead = (f - h).normalize();
        let roll = self.hind.roll.at + (self.front.roll.at - self.hind.roll.at) * k;
        let left = (self.hind.left().lerp(self.front.left(), k) + DVec3::Y * roll).normalize();
        let left = (left - ahead * left.dot(ahead)).normalize();
        let up = ahead.cross(left);
        // In a turn the back bows outwards, and its middle gives a little under every step.
        let bow = turned(self.hind.yaw, self.front.yaw).sin() * 0.8 * (1.0 - (2.0 * k - 1.0).powi(2));
        let between = h + (f - h) * k + ahead * (u - k) * (self.ends[1] - self.ends[0]);
        between - left * bow + left * p.x as f64 + up * (p.y as f64 + self.arch.at * (1.0 - (2.0 * k - 1.0).powi(2)))
    }

    fn head_goal(&self, head: Head, look: Option<DVec3>) -> DVec3 {
        let chest = self.carry(self.plan.neck[0].0);
        let rest = self.plan.neck.last().unwrap().0 - self.plan.neck[0].0;
        let reach = self.reach();
        let aside = look.map_or(0.0, |l| turned(self.front.yaw, f64::atan2(l.x - chest.x, l.z - chest.z))).clamp(-1.9, 1.9);
        // Its neck does part of the turning, the face the rest.
        let ahead = way(self.front.yaw + aside * 0.55);
        match head {
            Head::Down(p) => p,
            // No higher than its back: there its face is clear of the leaves and can be seen.
            Head::Raised => chest + ahead * reach * 0.72 + DVec3::Y * reach * 0.04,
            Head::Carried => {
                let nod = (self.phase * 2.0 * TAU).sin() * 0.14 * (self.speed / 1.1).min(1.0);
                chest + ahead * (rest.z as f64 + nod * 0.6) + DVec3::Y * (rest.y as f64 + nod)
            }
        }
    }

    fn reach(&self) -> f64 {
        self.plan.neck.windows(2).map(|w| w[0].0.distance(w[1].0) as f64).sum()
    }

    fn tail_goal(&self) -> Vec<DVec3> {
        self.plan.tail.iter().map(|j| self.carry(j.0)).collect()
    }

    fn stride(&self) -> f64 {
        1.6 + 1.6 * self.speed
    }

    pub fn step(&mut self, wish: &Wish, floor: &impl Floor, dt: f64) {
        // So much weight takes seconds to get going and to stop.
        let goal = wish.speed * (0.35 + 0.65 * turned(self.front.yaw, wish.heading).cos().max(0.0));
        self.speed += (goal - self.speed).clamp(-0.55 * dt, 0.42 * dt);
        let moving = self.speed > 0.05 || goal > 0.05;
        let off = turned(self.front.yaw, wish.heading);
        let most = 0.10 + 0.22 * (self.speed / 1.1).min(1.0);
        // On the spot it turns only when it has somewhere to go.
        if moving {
            self.front.yaw += (off * 0.8).clamp(-most, most) * dt;
        }
        self.front.at += flat(self.front.ahead()) * self.speed * dt;
        let long = self.ends[1] - self.ends[0];
        let lead = (self.front.at - self.hind.at).normalize_or(flat(self.front.ahead()));
        self.hind.at = self.front.at - lead * long;
        self.hind.yaw = f64::atan2(lead.x, lead.y);

        self.set_feet(moving, floor, dt);
        // Its neck alone does not reach the water: the whole bridge of its back comes down in front.
        let low = if let Head::Down(p) = wish.head { (self.front.height.at + self.bow.at + self.plan.neck[0].0.y as f64 - p.y - self.reach() * 0.93).clamp(0.0, 2.4) } else { 0.0 };
        self.bow.pull(low, 1.5, 1.0, dt);
        self.ride(dt);

        let head = self.head_goal(wish.head, wish.look);
        self.head.pull(head, if wish.head == Head::Carried { 2.6 } else { 1.9 }, 0.95, dt);
        self.curl_up();
        // The face is quicker than the neck that carries it.
        let face = match (wish.look, wish.head) {
            (_, Head::Down(_)) => self.front.ahead() * 0.55 - DVec3::Y,
            (Some(p), _) => (p - self.head.at).normalize_or(self.front.ahead()),
            _ => self.front.ahead() - DVec3::Y * 0.35,
        };
        // Never further round than a neck allows.
        let yaw = turned(self.front.yaw, f64::atan2(face.x, face.z)).clamp(-2.3, 2.3);
        let face = way(self.front.yaw + yaw) * flat(face).length() + DVec3::Y * face.y;
        self.face.pull(face.normalize(), 3.4, 0.9, dt);

        let goals = self.tail_goal();
        for i in 0..self.tail.len() {
            let late = if i == 0 { 1.0 } else { 1.0 - (-dt * 3.2 / i as f64).exp() };
            let to = self.tail[i].lerp(goals[i], late);
            self.tail[i] = if i == 0 {
                to
            } else {
                let long = self.plan.tail[i].0.distance(self.plan.tail[i - 1].0) as f64;
                self.tail[i - 1] + (to - self.tail[i - 1]).normalize_or(-DVec3::Y) * long
            };
        }
        let joints = self.joints();
        for (t, j) in self.trails.iter_mut().zip(joints) {
            t.pull(j, 4.2, 0.28, dt);
        }
    }

    fn set_feet(&mut self, moving: bool, floor: &impl Floor, dt: f64) {
        let home = |s: &Self, l: usize, later: f64| {
            let leg = &s.plan.legs[l];
            let (end, z) = s.end(leg.front);
            let rest = end.at + flat(end.ahead()) * (leg.sole.z as f64 - z) + flat(end.left()) * leg.sole.x as f64;
            rest + flat(end.ahead()) * s.speed * later
        };
        let airborne = self.feet.iter().any(|f| f.from.is_some());
        let astray = (0..self.feet.len()).any(|l| flat(self.feet[l].at).distance(home(self, l, 0.0)) > 0.75);
        if moving || airborne || astray {
            self.phase += dt * (self.speed / self.stride()).max(1.0 / 4.2);
        }
        let turn = self.stride() / self.speed.max(self.stride() / 4.2);
        for l in 0..self.feet.len() {
            let at = (self.phase + self.order[l]).rem_euclid(1.0);
            let through = ((at - DOWN) / (1.0 - DOWN)).clamp(0.0, 1.0);
            let (end, _) = self.end(self.plan.legs[l].front);
            let yaw = end.yaw;
            let left_to_go = (1.0 - through) * (1.0 - DOWN) * turn;
            let goal = home(self, l, left_to_go + DOWN * turn * 0.5);
            let f = &mut self.feet[l];
            if at < DOWN {
                if f.from.take().is_some() {
                    f.at = f.to;
                    f.yaw = yaw;
                    self.treads += 1;
                }
                continue;
            }
            if f.from.is_none() {
                if !(moving || astray) {
                    continue;
                }
                f.from = Some((f.at, f.yaw));
                f.to = dvec3(goal.x, floor.height(goal), goal.y);
            }
            f.through = through;
            if through < 0.7 {
                // It feels for its place while it is in the air, then commits.
                f.to = dvec3(goal.x, floor.height(goal), goal.y);
            }
            let (from, was) = f.from.unwrap();
            let along = smooth(through * 1.12 - 0.02);
            // Up quickly, down slowly: it is set, not dropped.
            let high = LIFT * (PI * through.powf(0.72)).sin().max(0.0);
            f.at = from.lerp(f.to, along);
            f.at.y = (from.y + (f.to.y - from.y) * smooth(through * 1.6)).max(floor.height(flat(f.at)) * high.min(0.12) / 0.12 + (1.0 - high.min(0.12) / 0.12) * f.at.y) + high;
            f.yaw = was + turned(was, yaw) * along;
        }
    }

    /// Let both ends of the back settle over their feet.
    fn ride(&mut self, dt: f64) {
        for front in [false, true] {
            let (end, z) = self.end(front);
            let (left, ahead) = (end.left(), end.ahead());
            let mut ground = 0.0;
            let mut lean = 0.0;
            let mut tilt = 0.0;
            let mut count = 0.0;
            let mut most = f64::MAX;
            for (leg, foot) in self.plan.legs.iter().zip(&self.feet).filter(|(l, _)| l.front == front) {
                let y = foot.from.map_or(foot.at.y, |(from, _)| from.y + (foot.to.y - from.y) * smooth(foot.through));
                ground += y;
                tilt += y * (leg.sole.x as f64).signum();
                count += 1.0;
                if foot.from.is_some() {
                    // Weight goes over to the legs that stand.
                    lean -= (leg.sole.x as f64).signum() * (PI * foot.through).sin();
                    continue;
                }
                // No higher than the legs on the ground can reach.
                let hip = dvec3(end.at.x, 0.0, end.at.y) + left * (leg.hip.x as f64 + end.sway.at) + ahead * (leg.hip.z as f64 - z);
                let long = (leg.hip.distance(leg.knee) + leg.knee.distance(leg.ankle)) as f64 * 0.992;
                let across = flat(hip).distance_squared(flat(foot.at));
                let up = (long * long - across).max(1.0).sqrt() + foot.at.y + leg.ankle.y as f64 - leg.hip.y as f64 + CROUCH;
                most = most.min(up);
            }
            let goal = (ground / count).min(most) - if front { self.bow.at } else { 0.0 };
            let end = if front { &mut self.front } else { &mut self.hind };
            end.height.pull(goal, 5.0, 0.8, dt);
            if end.height.at > most {
                end.height.at = most;
                end.height.speed = end.height.speed.min(0.0);
            }
            end.sway.pull(lean * 0.16, 3.6, 0.75, dt);
            end.roll.pull((tilt / 2.2 + lean * 0.05).clamp(-0.3, 0.3), 3.0, 0.8, dt);
        }
        let sink = -(self.hind.height.speed + self.front.height.speed) * 0.35;
        self.arch.pull(sink.clamp(-0.25, 0.25), 4.0, 0.35, dt);
    }

    /// Back, neck and tail, one point after the other.
    fn joints(&self) -> Vec<DVec3> {
        let mut out: Vec<DVec3> = self.plan.back.iter().map(|j| self.carry(j.0)).collect();
        out.extend(self.neck());
        out.extend(&self.tail);
        out
    }

    /// The neck goes on where the back leaves off and bends the same way at every joint, never more than `STIFF`: one
    /// clean curve, however low or high the head is.
    fn neck(&self) -> Vec<DVec3> {
        self.curved(self.curl)
    }

    fn curved(&self, curl: DVec2) -> Vec<DVec3> {
        let root = self.carry(self.plan.neck[0].0);
        let ahead = (root - self.carry(self.plan.back[self.plan.back.len() - 2].0)).normalize_or(DVec3::Z);
        let across = self.front.left();
        let across = (across - ahead * across.dot(ahead)).normalize_or(DVec3::X);
        let turn = DQuat::from_scaled_axis(across * curl.x + ahead.cross(across) * curl.y);
        let (mut p, mut dir) = (vec![root], ahead);
        for w in self.plan.neck.windows(2) {
            dir = turn * dir;
            p.push(p[p.len() - 1] + dir * w[0].0.distance(w[1].0) as f64);
        }
        p
    }

    /// Bend the neck so that the head comes as near as it can to where it should be.
    fn curl_up(&mut self) {
        for _ in 0..2 {
            let end = |c: DVec2| *self.curved(c).last().unwrap();
            let e = 1e-3;
            let here = end(self.curl);
            let (x, y) = ((end(self.curl + DVec2::X * e) - here) / e, (end(self.curl + DVec2::Y * e) - here) / e);
            let miss = self.head.at - here;
            let (a, b, c) = (x.dot(x) + 2.0, x.dot(y), y.dot(y) + 2.0);
            let (p, q) = (x.dot(miss), y.dot(miss));
            let by = dvec2(c * p - b * q, a * q - b * p) / (a * c - b * b);
            self.curl = (self.curl + by.clamp_length_max(0.05)).clamp_length_max(STIFF);
        }
    }

    pub fn pose(&self) -> Pose {
        let middle = (self.hind.at + self.front.at) * 0.5;
        let origin = dvec3(middle.x, (self.hind.height.at + self.front.height.at) * 0.5, middle.y);
        let near = |p: DVec3| (p - origin).as_vec3();
        let joints = self.joints();
        let (nb, nn) = (self.plan.back.len(), self.plan.neck.len());
        let mut bones = Vec::new();
        let side = |a: DVec3, b: DVec3, left: DVec3| {
            let along = (b - a).normalize_or(DVec3::Z);
            Bone { a: near(a), b: near(b), side: (left - along * left.dot(along)).normalize_or(DVec3::X).as_vec3() }
        };
        let (hind, front) = (self.hind.left() + DVec3::Y * self.hind.roll.at, self.front.left() + DVec3::Y * self.front.roll.at);
        for (i, w) in joints[..nb].windows(2).enumerate() {
            bones.push(side(w[0], w[1], hind.lerp(front, (i as f64 + 0.5) / (nb - 1) as f64)));
        }
        let look = self.face.at.normalize_or(DVec3::Z);
        let brow = DVec3::Y.cross(look).normalize_or(DVec3::X);
        for (i, w) in joints[nb..nb + nn].windows(2).enumerate() {
            bones.push(side(w[0], w[1], front.lerp(brow, (i as f64 + 0.6) / nn as f64)));
        }
        for w in joints[nb + nn..].windows(2) {
            bones.push(side(w[0], w[1], hind));
        }
        let top = joints[nb + nn - 1];
        bones.push(side(top, top + look * 0.5, brow));
        for (leg, foot) in self.plan.legs.iter().zip(&self.feet) {
            let (end, _) = self.end(leg.front);
            let hip = self.carry(leg.hip);
            let ahead = way(foot.yaw);
            // The heel comes up first and the toes come down first.
            let tip = if foot.from.is_some() { 0.75 * (PI * foot.through.powf(0.55)).sin().max(0.0) * (1.0 - 1.25 * foot.through) } else { 0.0 };
            let toes = (ahead * tip.cos() - DVec3::Y * tip.sin()).normalize();
            let up = toes.cross(way(foot.yaw + PI / 2.0));
            let ankle = foot.at + up * leg.ankle.y as f64;
            let (long, short) = (leg.hip.distance(leg.knee) as f64, leg.knee.distance(leg.ankle) as f64);
            let gap = ankle - hip;
            let d = gap.length().clamp((long - short).abs() + 0.05, (long + short) * 0.9995);
            let along = gap.normalize_or(-DVec3::Y);
            // Front knees point back a little, hind knees forward, all of them out.
            let pole = end.ahead() * if leg.front { -1.0 } else { 1.0 } + end.left() * (leg.hip.x as f64).signum() * 0.45;
            let pole = (pole - along * pole.dot(along)).normalize_or(DVec3::Z);
            let near_hip = (long * long - short * short + d * d) / (2.0 * d);
            let knee = hip + along * near_hip + pole * (long * long - near_hip * near_hip).max(0.0).sqrt();
            bones.push(side(hip, knee, end.left()));
            bones.push(side(knee, ankle, end.left()));
            bones.push(side(foot.at, foot.at + toes * 0.4, way(foot.yaw + PI / 2.0)));
        }
        let drag = self.trails.iter().zip(&joints).map(|(t, j)| (t.at - *j).clamp_length_max(0.9).as_vec3()).collect();
        Pose { origin, bones, drag }
    }
}

/// The skeleton of a plan as if it had just been set down on level ground.
pub fn standing(plan: &Plan) -> Pose {
    let bones = plan.rest();
    let drag = vec![vec3(0.0, 0.0, 0.0); plan.back.len() + plan.neck.len() + plan.tail.len()];
    Pose { origin: DVec3::ZERO, bones, drag }
}
