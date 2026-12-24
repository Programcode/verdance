//! What sort of forest a spot belongs to, so that it changes as you walk through it.
//!
//! Away from the landing the jungle is split into rooms some 75 m across, and no two that touch
//! along a side are alike: dim halls under giants with an open floor, gaps where one fell and the
//! light comes in, thickets, glades where something glows, and old mixed forest. Gaps open towards
//! the landmark, so it shows through them, and towards the morning, so its low sun reaches the floor. Far from there each
//! opens its own way, or they would show from the air as lanes in step. `place` asks how a spot changes what would grow there.

use super::place::{Rng, cube_dir, cube_uv, patches, smooth};
use crate::flora::Kind;
use crate::planet::PLANET_RADIUS;
use glam::{DVec3, Vec3};

/// Cube subdivision with one room per square, about 76 m.
const LEVEL: u32 = 17;
/// Metres from the middle of a gap, towards the landmark and the morning sun, that are kept free of trees, and up to
/// where trees stay low enough to look over.
const SIGHT: f64 = 80.0;
const OVER: f64 = 290.0;
/// Metres from the landing up to where every gap opens towards the landmark, and from where each opens its own way.
const IN_STEP: f64 = 14_000.0;
const ASTRAY: f64 = 18_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kin {
    /// Mixed forest of every age.
    Old,
    /// Giants far apart over an open floor.
    Hall,
    /// A giant fell here.
    Gap,
    /// Young growth, too dense to see through.
    Thicket,
    /// Deep shade with a light of its own.
    Glade,
}

#[derive(Clone, Copy, Debug)]
pub struct Room {
    pub mid: DVec3,
    pub kin: Kin,
    pub hash: u64,
    /// Level direction towards the landmark, unless that is far away.
    pub sight: Vec3,
    /// And towards the low sun.
    pub dawn: Vec3,
}

impl Room {
    /// Can it change anything within `reach` metres of `dir`?
    pub fn matters(&self, dir: DVec3, reach: f64) -> bool {
        let own = if self.kin == Kin::Gap { OVER } else { 100.0 };
        (self.mid - dir).length() * PLANET_RADIUS < reach + own
    }
}

/// The mix of rooms at one spot. The five shares add up to 1.
#[derive(Clone, Copy, Debug, Default)]
pub struct Mood {
    /// 0 where the landing looks, 1 in the forest beyond.
    pub away: f32,
    pub hall: f32,
    pub gap: f32,
    pub thicket: f32,
    pub glade: f32,
    /// How far the roof is open: 1 where a giant fell, and along the view that leaves.
    pub open: f32,
    /// Metres that trees may grow tall without hiding the view from a gap.
    pub roof: f32,
}

pub struct Moods {
    landing: DVec3,
    ahead: DVec3,
    right: DVec3,
    landmark: DVec3,
    sun: DVec3,
}

impl Moods {
    pub fn new(landing: DVec3, ahead: DVec3, right: DVec3, landmark: DVec3, sun: DVec3) -> Self {
        Self { landing, ahead, right, landmark, sun }
    }

    /// The landing, its two banks and what stands behind them are laid out by hand: 0 there.
    pub fn away(&self, dir: DVec3) -> f32 {
        let from = (dir - self.landing) * PLANET_RADIUS;
        let d = from.length();
        if d > 700.0 {
            return 1.0;
        }
        let (ahead, right) = (from.dot(self.ahead) as f32, from.dot(self.right) as f32);
        // The trip looks across the river: from well to the left of the landmark all the way round to the sun on the right.
        let edge = if right > 0.0 { -0.25 * right } else { -0.6 * right };
        let watched = smooth(edge, edge + 0.2 * right.abs() + 10.0, ahead) * smooth(700.0, 500.0, d as f32);
        smooth(55.0, 95.0, d as f32) * (1.0 - watched)
    }

    /// Rooms that have a say within `reach` metres of `dir`.
    pub fn near(&self, dir: DVec3, reach: f64) -> Vec<Room> {
        let (face, u, v) = cube_uv(dir, LEVEL);
        // Squares shrink towards cube corners, to 0.7 at worst.
        let size = super::place::square_size(LEVEL) * 0.7;
        let wide = |d: f64| (d / size).ceil() as i64;
        let far = wide(reach + OVER);
        let close = wide(reach) + 1;
        let (cu, cv) = (u.floor() as i64, v.floor() as i64);
        let mut out = Vec::new();
        for y in cv - far..=cv + far {
            for x in cu - far..=cu + far {
                // Neighbours along a side always differ: halls join up, a gap or a thicket is never far.
                let mut rng = Rng::at(400, face, LEVEL, x as u32, y as u32);
                let kin = match ((x + 2 * y).rem_euclid(5), rng.unit()) {
                    (0 | 2, _) => Kin::Hall,
                    (1, _) => Kin::Gap,
                    (3, r) if r < 0.5 => Kin::Glade,
                    (3, _) => Kin::Thicket,
                    (_, r) if r < 0.3 => Kin::Thicket,
                    _ => Kin::Old,
                };
                // Further out only the view a gap opens can matter.
                if kin != Kin::Gap && ((x - cu).abs() > close || (y - cv).abs() > close) {
                    continue;
                }
                let at = |v: i64, r: f32| v as f64 + 0.5 + (r as f64 - 0.5) * 0.6;
                let mid = cube_dir(face, LEVEL, at(x, rng.unit()), at(y, rng.unit()));
                let hash = rng.bits();
                let astray = smooth(IN_STEP as f32, ASTRAY as f32, ((mid - self.landing).length() * PLANET_RADIUS) as f32) as f64;
                // Up to half a turn to either side.
                let level = |to: DVec3, chance: u64| {
                    let way = (to - mid * to.dot(mid)).normalize_or_zero();
                    let turn = astray * ((chance & 0xffff) as f64 / 65_536.0 * 2.0 - 1.0) * std::f64::consts::PI;
                    (way * turn.cos() + mid.cross(way) * turn.sin()).as_vec3()
                };
                let room = Room { mid, kin, hash, sight: level(self.landmark - mid, hash >> 16), dawn: level(self.sun, hash >> 40) };
                if room.matters(dir, reach) {
                    out.push(room);
                }
            }
        }
        out
    }

    pub fn at(&self, dir: DVec3, rooms: &[Room]) -> Mood {
        let away = self.away(dir);
        let mut mood = Mood { away, roof: 999.0, ..Default::default() };
        if away <= 0.0 || rooms.is_empty() {
            mood.away = 0.0;
            return mood;
        }
        // No straight edges between rooms, and no round holes.
        let ragged = (patches(dir, 23.0, 401) - 0.5) * 16.0;
        let from = |r: &Room| ((dir - r.mid) * PLANET_RADIUS).as_vec3();
        let nearest = rooms.iter().map(|r| from(r).length_squared()).fold(f32::MAX, f32::min).sqrt();
        // The nearest once their edges wobble: that moves none of them by more than 4 m.
        let far = (nearest + 20.0) * (nearest + 20.0);
        let edge = |r: &Room| from(r).length() + ragged * side(r);
        let first = rooms.iter().filter(|r| from(r).length_squared() < far).map(edge).fold(f32::MAX, f32::min);
        let mut total = 0.0;
        for r in rooms {
            let from = from(r);
            let away = from.length_squared();
            if away < far {
                let share = smooth(11.0, 0.0, edge(r) - first);
                total += share;
                match r.kin {
                    Kin::Old => {}
                    Kin::Hall => mood.hall += share,
                    Kin::Gap => mood.gap += share,
                    Kin::Thicket => mood.thicket += share,
                    Kin::Glade => mood.glade += share,
                }
            }
            if r.kin != Kin::Gap || away > (OVER * OVER) as f32 {
                continue;
            }
            mood.open = mood.open.max(smooth(22.0, 15.0, away.sqrt() + ragged * 0.6));
            for (way, wider) in [(r.sight, 0.05), (r.dawn, 0.0)] {
                let along = from.dot(way);
                if along < -2.0 {
                    continue;
                }
                let across = (from - way * along).length();
                // Crowns reach some ten metres into it from either side.
                let half = 13.0 + wider * along.max(0.0) + ragged * 0.2;
                mood.open = mood.open.max(smooth(half + 3.0, half - 1.0, across) * smooth(-2.0, 6.0, along) * smooth(SIGHT as f32, SIGHT as f32 - 20.0, along));
                if along > 0.0 {
                    // To the sides crowns may rise like the walls of a valley.
                    mood.roof = mood.roof.min(3.0 + 0.23 * along + 1.6 * (across - half).max(0.0));
                }
            }
        }
        if total > 0.0 {
            for share in [&mut mood.hall, &mut mood.gap, &mut mood.thicket, &mut mood.glade] {
                *share /= total;
            }
        }
        mood
    }
}

/// Which way the wobble of an edge pushes a room, so that what one side gains the other loses.
fn side(r: &Room) -> f32 {
    if r.hash & 1 == 0 { 0.5 } else { -0.5 }
}

impl Mood {
    /// Where no giant can root, on a sharp crest say, there are no halls or gaps between them: only low, dense growth.
    /// `treeless` and `sparse` go from 0 to 1. Where the forest thins out into the open, its rooms end too.
    pub fn on(mut self, treeless: f32, sparse: f32) -> Self {
        for share in [&mut self.hall, &mut self.gap, &mut self.glade, &mut self.thicket, &mut self.open] {
            *share *= 1.0 - treeless;
        }
        self.thicket += treeless;
        self.away *= 1.0 - sparse;
        self
    }

    /// `old` where forest is mixed, moving to what each kind of room wants.
    fn mix(&self, old: f32, hall: f32, gap: f32, thicket: f32, glade: f32) -> f32 {
        let rest = (1.0 - self.hall - self.gap - self.thicket - self.glade).max(0.0);
        let there = old * rest + hall * self.hall + gap * self.gap + thicket * self.thicket + glade * self.glade;
        1.0 + (there - 1.0) * self.away
    }

    /// Share of places for a canopy tree that carry one.
    pub fn trees(&self) -> f32 {
        self.mix(0.8, 0.66, 0.7, 0.45, 0.85) * (1.0 - self.open * self.away)
    }

    /// How large those trees grow that would reach `age` in mixed forest. Halls have a high roof and no young trees.
    pub fn tall(&self, age: f32) -> f32 {
        let hall = self.hall * self.away;
        (age + (1.26 - age) * hall) * self.mix(1.0, 1.0, 1.0, 0.85, 1.05)
    }

    /// Leaves that never see the sun are darker.
    pub fn dim(&self) -> f32 {
        1.0 - (0.3 * self.hall + 0.35 * self.glade) * (1.0 - self.open) * self.away
    }

    /// How much of what creeps over the floor is dead leaves: under a closed roof little else covers it.
    pub fn litter(&self) -> f32 {
        (0.8 * self.hall + 0.45 * self.glade + 0.3 * self.thicket) * (1.0 - self.open) * self.away
    }

    /// How much of a kind of plant grows here, 1 for what its rule says.
    pub fn grows(&self, kind: Kind) -> f32 {
        let lit = self.open * self.away;
        match kind {
            // Young trees would hide the view, and what lies in the gap.
            Kind::Midstorey => self.mix(0.6, 0.07, 0.7, 1.25, 0.12) * (1.0 - lit),
            Kind::TreeFern => self.mix(0.6, 0.08, 0.6, 1.6, 0.9) * (1.0 - lit),
            Kind::Shrub => self.mix(0.5, 0.03, 0.7, 4.0, 0.1),
            Kind::Broadleaf => self.mix(0.45, 0.05, 0.8, 1.1, 0.12),
            Kind::Fern => self.mix(0.5, 0.16, 0.7, 0.6, 0.45) + 0.4 * lit,
            Kind::Accent => self.mix(0.8, 0.1, 2.5, 0.5, 0.1) + lit,
            Kind::Grass => self.mix(0.6, 0.1, 1.0, 0.4, 0.1) + 0.5 * lit,
            Kind::Carpet => self.mix(0.6, 1.0, 0.9, 0.4, 1.0),
            Kind::Fungus => self.mix(1.0, 0.8, 0.2, 0.4, 1.3),
            Kind::Moss => self.mix(1.0, 1.2, 0.8, 0.6, 2.0),
            Kind::Log => self.mix(1.0, 2.0, 1.5, 0.5, 1.5),
            // Every room has its own, see `Placement::pieces`.
            Kind::Giant | Kind::Beacon => 1.0 - self.away,
            _ => 1.0,
        }
    }
}
