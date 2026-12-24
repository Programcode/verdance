//! A stand-in for someone who was told nothing. It sees only the picture on the screen, turns towards what stands out
//! there, and knows about buttons only what the screen has said. For measuring what players find by themselves.

use glam::{DVec2, DVec3, dvec2};
use image::RgbImage;

use crate::body::Bodies;
use crate::flight::{Aim, Hint, Player};
use crate::input::Controls;
use crate::pilot::face;
use crate::places::Place;
use crate::view::View;

/// Something looked at stays boring for this long, and this far around. Seconds and radians.
const BORED: f64 = 75.0;
const AROUND: f64 = 0.12;
/// Seconds the eye rests on a thing.
const REST: f64 = 1.1;
/// Seconds without anything new after which going back somewhere will do.
const SETTLE_FOR_LESS: f64 = 60.0;
/// Seconds spent outside after a landing.
const OUTSIDE: f64 = 24.0;
/// Faintest difference to its surroundings that draws the eye, of the whole range of the screen.
const FAINT: f32 = 0.045;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Doing {
    /// In the air with nowhere to go yet.
    Searching,
    Travelling,
    /// Landed: get out, look around, get in, lift off.
    Landed,
    Outside,
    Leaving,
    Rising,
}

pub struct Curious {
    doing: Doing,
    /// Seconds spent doing it, and since the last new place.
    time: f64,
    without: f64,
    clock: f64,
    random: u64,
    /// Where the eye is going, and how long it has been there.
    target: Option<DVec3>,
    rested: f64,
    turning: DVec2,
    /// Directions already looked at, and when.
    seen: Vec<(DVec3, f64)>,
    /// Looks since the last turn of the whole body.
    looks: u32,
    sweep: f64,
    /// Places been to, in planet space.
    been: Vec<DVec3>,
    /// Buttons the screen has explained.
    knows_course: bool,
    /// Seconds spent on the line on the screen, if that is a new one, and whether to do what it says.
    reading: f64,
    line: String,
    willing: bool,
    /// Somewhere the screen said the lander can go, seen from the ground.
    wants: Option<DVec3>,
    /// What it noticed, chose and was told: seconds and words.
    pub diary: Vec<(f64, String)>,
}

impl Curious {
    pub fn new(seed: u64) -> Self {
        Self {
            doing: Doing::Searching,
            time: 0.0,
            without: 0.0,
            clock: 0.0,
            random: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x5851_F42D_4C95_7F2D,
            target: None,
            rested: 0.0,
            turning: DVec2::ZERO,
            seen: Vec::new(),
            looks: 0,
            sweep: 1.0,
            been: Vec::new(),
            knows_course: false,
            reading: 0.0,
            line: String::new(),
            willing: false,
            wants: None,
            diary: Vec::new(),
        }
    }

    fn chance(&mut self) -> f64 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        (self.random >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Whether it needs to see the screen now.
    pub fn wants_to_look(&self) -> bool {
        self.clock > 2.0 && self.target.is_none() && matches!(self.doing, Doing::Searching | Doing::Outside)
    }

    /// Choose what to turn to from what is on the screen, given how it looked a moment before.
    pub fn look(&mut self, before: &RgbImage, screen: &RgbImage, view: &View, p: &Player) {
        self.seen.retain(|s| self.clock - s.1 < BORED);
        let spots = standing_out(before, screen);
        let fresh: Vec<(DVec3, f32)> = (spots.into_iter())
            .map(|(at, strength)| (direction(view, at), strength))
            .filter(|(d, _)| self.seen.iter().all(|s| s.0.angle_between(*d) > AROUND))
            .collect();
        let sum: f64 = fresh.iter().map(|s| (s.1 as f64).powi(2)).sum();
        if self.looks < 4 && sum > 0.0 {
            // Usually the most striking thing, sometimes the next.
            let mut left = self.chance() * sum;
            for (d, strength) in &fresh {
                left -= (*strength as f64).powi(2);
                if left <= 0.0 {
                    self.target = Some(*d);
                    break;
                }
            }
            self.looks += 1;
        }
        if self.target.is_none() {
            // Nothing here: turn on, mostly level, now and then with the head up.
            self.looks = 0;
            if self.chance() < 0.12 {
                self.sweep = -self.sweep;
            }
            let height = match self.chance() {
                c if c < 0.5 => 0.05,
                c if c < 0.85 => 0.35,
                _ => 0.8,
            };
            let up = p.top();
            let flat = p.look().reject_from(up).normalize_or(up.any_orthonormal_vector());
            let round = glam::DQuat::from_axis_angle(up, -self.sweep * (0.8 + 0.5 * self.chance())) * flat;
            self.target = Some((round + up * height).normalize());
        }
        self.rested = 0.0;
    }

    fn change(&mut self, to: Doing) {
        self.doing = to;
        self.time = 0.0;
        self.target = None;
    }

    fn been_near(&self, bodies: &Bodies, place: DVec3) -> bool {
        // Flying to another world and standing on it are the same place.
        let far = if bodies.list().iter().any(|b| b.center().distance(place) < 1.0) { 2.5e6 } else { 40_000.0 };
        self.been.iter().any(|b| b.distance(place) < far)
    }

    /// `says` is the hint on the screen, if one can be read there. `invited` is whether a ring shows on what is aimed at.
    pub fn controls(&mut self, p: &Player, bodies: &Bodies, says: Option<(Hint, String)>, invited: bool, dt: f64) -> Controls {
        self.time += dt;
        self.clock += dt;
        let idle = Controls::default();
        let press = Controls { act: true, ..idle };
        if let Some((hint, words)) = &says {
            self.knows_course |= *hint == Hint::SetCourse;
            if !self.diary.iter().any(|d| d.1 == format!("reads: {words}")) {
                self.diary.push((self.clock, format!("reads: {words}")));
                // A new line stops the eye. Most people then do what it says, unless it is to leave.
                self.line = words.clone();
                self.reading = 0.0;
                let likely = match hint {
                    Hint::SetCourse => 0.9,
                    Hint::ReturnToOrbit => 0.3,
                    _ => 0.0,
                };
                self.willing = self.chance() < likely;
                if words.contains("fly to ") {
                    self.wants = Some(p.look());
                }
            }
            if *words == self.line && self.doing == Doing::Searching {
                self.reading += dt;
                let tries = self.willing && self.reading > 0.8 && !p.on_course();
                if self.reading < 0.8 || tries && self.reading < 2.5 {
                    self.without += dt;
                    self.turning = DVec2::ZERO;
                    return if tries { press } else { idle };
                }
            }
        }
        // The head follows the eye.
        let off = self.target.map_or(DVec2::ZERO, |t| face(p, t));
        let wanted = (off * 2.6).clamp_length_max(1.2);
        self.turning += (wanted - self.turning) * (1.0 - (-dt / 0.2).exp());
        let look = self.turning * dt;
        let there = self.target.is_some() && off.length() < 0.03;
        if there {
            self.rested += dt;
        }
        let done = there && self.rested > REST;
        match self.doing {
            Doing::Searching => {
                self.without += dt;
                if p.on_course() {
                    self.change(Doing::Travelling);
                    return idle;
                }
                if p.parked() {
                    self.been.push(p.eye().position);
                    self.change(Doing::Landed);
                    return idle;
                }
                let place = match p.aim() {
                    Some(Aim::Place(at)) => Some(at),
                    Some(Aim::Across { center, .. }) => Some(center),
                    _ => None,
                };
                if let (Some(at), true) = (place, there && self.rested > 0.5 && invited) {
                    let here = p.eye().position.distance(at) < 40_000.0;
                    let new = !self.been_near(bodies, at);
                    if self.knows_course && (new || self.without > SETTLE_FOR_LESS && !here) {
                        return Controls { look, ..press };
                    }
                }
                if done {
                    let looked = self.target.take().unwrap();
                    self.seen.push((looked, self.clock));
                }
                // Rising a little shows more.
                let climb = if self.without % 40.0 > 30.0 { 1.0 } else { 0.0 };
                Controls { look, climb, ..idle }
            }
            Doing::Travelling => {
                if !p.on_course() {
                    self.been.push(p.eye().position);
                    self.without = 0.0;
                    self.seen.clear();
                    self.change(if p.parked() { Doing::Landed } else { Doing::Searching });
                }
                idle
            }
            Doing::Landed => {
                if p.walking() {
                    self.change(Doing::Outside);
                    return idle;
                }
                if self.time > 3.0 && self.time % 1.0 < 0.2 { press } else { idle }
            }
            Doing::Outside => {
                if done {
                    let looked = self.target.take().unwrap();
                    self.seen.push((looked, self.clock));
                }
                // Told of somewhere to go, it soon gets in.
                if self.time > if self.wants.is_some() { OUTSIDE * 0.5 } else { OUTSIDE } {
                    self.change(Doing::Leaving);
                    self.seen.clear();
                }
                Controls { look, ..idle }
            }
            Doing::Leaving => {
                if p.parked() {
                    self.change(Doing::Rising);
                    return idle;
                }
                if p.near_lander() {
                    return if self.time % 1.0 < 0.2 { press } else { idle };
                }
                let yaw = face(p, p.lander().0 - p.eye().position).x;
                Controls { travel: dvec2(0.0, 1.0), look: dvec2(yaw, 0.0) * 3.0 * dt, ..idle }
            }
            Doing::Rising => {
                if self.time > 9.0 {
                    self.without = 0.0;
                    self.change(Doing::Searching);
                    self.target = self.wants.take();
                    self.rested = 0.0;
                }
                Controls { climb: 1.0, ..idle }
            }
        }
    }

    pub fn travelling(&self) -> bool {
        self.doing == Doing::Travelling
    }
}

/// What someone who knows the world would call the place, for the records.
pub fn called(bodies: &Bodies, aim: Aim) -> String {
    let at = |at: DVec3| Place::all().find(|p| p.spot().is_some() && p.position(bodies).distance(at) < 200.0);
    match aim {
        Aim::Orbit => "orbit".into(),
        Aim::Across { to, .. } => Place::of_world(to).name().into(),
        Aim::Place(place) if place.length() > 7.0e6 => "some ground on another world".into(),
        Aim::Place(place) => at(place).map_or("some ground", Place::name).into(),
    }
}

/// Where on the screen something differs from what is around it, strongest first: place from 0 to 1, and strength.
/// Brightness, two colour contrasts and what has changed since a moment before, at three sizes. Many equal things draw
/// the eye less than one odd one.
fn standing_out(before: &RgbImage, screen: &RgbImage) -> Vec<(DVec2, f32)> {
    let shrink = |p: &RgbImage| image::imageops::resize(p, 320, 180, image::imageops::FilterType::Triangle);
    let (small, old) = (shrink(screen), shrink(before));
    let (w, h) = (320usize, 180usize);
    let channel = |get: fn([f32; 3], [f32; 3]) -> f32| -> Vec<f32> {
        // Sums of everything above and to the left, so any box is four look-ups.
        let mut sums = vec![0.0f32; (w + 1) * (h + 1)];
        for y in 0..h {
            let mut row = 0.0;
            for x in 0..w {
                let at = |p: &RgbImage| p.get_pixel(x as u32, y as u32).0.map(|v| v as f32 / 255.0);
                row += get(at(&small), at(&old));
                sums[(y + 1) * (w + 1) + x + 1] = sums[y * (w + 1) + x + 1] + row;
            }
        }
        sums
    };
    let mean = |sums: &[f32], x: usize, y: usize, r: usize| {
        let (x0, x1, y0, y1) = (x.saturating_sub(r), (x + r + 1).min(w), y.saturating_sub(r), (y + r + 1).min(h));
        let at = |x: usize, y: usize| sums[y * (w + 1) + x];
        (at(x1, y1) - at(x0, y1) - at(x1, y0) + at(x0, y0)) / ((x1 - x0) * (y1 - y0)) as f32
    };
    let channels = [
        channel(|c, _| 0.3 * c[0] + 0.6 * c[1] + 0.1 * c[2]),
        channel(|c, _| c[0] - c[1]),
        channel(|c, _| c[2] - 0.5 * (c[0] + c[1])),
        channel(|c, o| (c[1] - o[1]).abs()),
    ];
    let mut total = vec![0.0f32; w * h];
    let mut most = vec![0.0f32; w * h];
    for sums in &channels {
        for (inner, outer) in [(0, 5), (2, 12), (6, 28)] {
            let map: Vec<f32> =
                (0..w * h).map(|i| (mean(sums, i % w, i / w, inner) - mean(sums, i % w, i / w, outer)).abs()).collect();
            let top = map.iter().copied().fold(0.0, f32::max);
            // The average of the tops of all patches: high when the picture is full of such things.
            let tops: Vec<f32> = (0..(w / 20) * (h / 20))
                .map(|c| {
                    let (cx, cy) = (c % (w / 20) * 20, c / (w / 20) * 20);
                    (0..400).map(|k| map[(cy + k / 20) * w + cx + k % 20]).fold(0.0, f32::max)
                })
                .collect();
            let usual = tops.iter().sum::<f32>() / tops.len() as f32;
            let odd = if top > 0.0 { ((top - usual) / top).powi(2) } else { 0.0 };
            for i in 0..w * h {
                total[i] += map[i] * odd;
                most[i] = most[i].max(map[i]);
            }
        }
    }
    let mut spots = Vec::new();
    for cy in 0..h / 12 {
        for cx in 0..w / 16 {
            let inside = (0..192).map(|k| (cx * 16 + k % 16, cy * 12 + k / 16));
            let (x, y) = inside.max_by(|a, b| total[a.1 * w + a.0].total_cmp(&total[b.1 * w + b.0])).unwrap();
            let at = dvec2((x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64);
            // The line of words is read, not looked at.
            if most[y * w + x] < FAINT || at.y > 0.84 && at.y < 0.94 && (at.x - 0.5).abs() < 0.22 {
                continue;
            }
            // What is near the middle is seen better.
            let out = (at - 0.5) * dvec2(16.0 / 9.0, 1.0);
            spots.push((at, total[y * w + x] * (-out.length_squared() / 0.32).exp() as f32));
        }
    }
    spots.sort_by(|a, b| b.1.total_cmp(&a.1));
    spots.truncate(6);
    spots
}

fn direction(view: &View, at: DVec2) -> DVec3 {
    let edge = (view.fov_y as f64 * 0.5).tan();
    let local = DVec3::new((at.x * 2.0 - 1.0) * edge * 16.0 / 9.0, (1.0 - at.y * 2.0) * edge, -1.0);
    (view.rotation * local).normalize()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One orange point among many white ones, and one thing on an empty sky.
    #[test]
    fn the_odd_one_out_is_seen_first() {
        let mut sky = RgbImage::new(640, 360);
        for i in 0..200u32 {
            let (x, y) = ((i * 7919) % 636 + 2, (i * 104_729) % 356 + 2);
            sky.put_pixel(x, y, image::Rgb([150, 150, 155]));
        }
        for k in 0..16 {
            sky.put_pixel(400 + k % 4, 120 + k / 4, image::Rgb([240, 120, 30]));
        }
        let at = standing_out(&sky, &sky)[0].0;
        assert!(at.distance(dvec2(402.0 / 640.0, 122.0 / 360.0)) < 0.02, "looked at {at}");
        let empty = RgbImage::from_pixel(640, 360, image::Rgb([90, 130, 200]));
        assert!(standing_out(&empty, &empty).is_empty());
    }
}
