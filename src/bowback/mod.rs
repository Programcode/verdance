//! The bowback: one large, calm animal of the jungle. Standing still between the trunks it is one more arch of roots.
//!
//! `shape` is its body, `walk` how it carries that body, `mind` what it wants. This file finds places where a pair
//! lives, keeps the pair there while someone is near, and hands both to `Props` to draw. Far from any it costs nothing.

pub mod mind;
pub mod shape;
pub mod walk;

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use glam::{DMat3, DQuat, DVec2, DVec3, dvec2, dvec3};

use crate::flight::{arc, tangent, walk_over};
use crate::forest::place::{Kin, Placement, cube_dir, cube_uv};
use crate::forest::{Forest, Trunk};
use crate::gpu::Gpu;
use crate::planet::{PLANET_RADIUS, Planet};
use crate::props::{MeshId, Prop, Props, Vertex};
use mind::{Doing, Mind, Visitor, Way};
use shape::{Plan, Skin};
use walk::{Floor, Pose, Walker};

/// Cube subdivision with room for one pair per square, about 1.2 km.
const LEVEL: u32 = 13;
/// Metres from their shore at which a pair appears and is forgotten.
const NEAR: f64 = 520.0;
const GONE: f64 = 700.0;
/// Up to here an animal wears its fine skin.
const FINE: f64 = 45.0;

/// A flat map laid on the planet round one place: metres, y up.
#[derive(Clone)]
pub struct Map {
    planet: Arc<Planet>,
    middle: DVec3,
    axes: DMat3,
    level: f64,
}

impl Map {
    /// z points `ahead`.
    pub fn new(planet: &Arc<Planet>, middle: DVec3, ahead: DVec3) -> Self {
        let z = tangent(ahead, middle);
        Self { planet: planet.clone(), middle, axes: DMat3::from_cols(middle.cross(z), middle, z), level: planet.height(middle, 0.0) }
    }

    /// From the map to planet space, and back.
    pub fn out(&self, p: DVec3) -> DVec3 {
        self.middle * (PLANET_RADIUS + self.level) + self.axes * p
    }

    pub fn onto(&self, p: DVec3) -> DVec3 {
        self.axes.transpose() * (p - self.middle * (PLANET_RADIUS + self.level))
    }

    pub fn turn(&self) -> DQuat {
        DQuat::from_mat3(&self.axes)
    }

    fn dir(&self, at: DVec2) -> DVec3 {
        self.out(dvec3(at.x, 0.0, at.y)).normalize()
    }

    /// How deep the water is there.
    pub fn depth(&self, at: DVec2) -> f64 {
        let s = self.planet.surface(self.dir(at), 0.0);
        (s.water - s.height).max(0.0)
    }
}

impl Floor for Map {
    fn height(&self, at: DVec2) -> f64 {
        self.planet.height(self.dir(at), 0.0) - self.level - at.length_squared() / (2.0 * PLANET_RADIUS)
    }
}

/// Where a pair lives.
struct Home {
    map: Map,
    /// Where one stands to drink, a point on the water it reaches, and the way it faces.
    shore: (DVec2, DVec3, f64),
    /// Places each of them walks to.
    rounds: [Vec<DVec2>; 2],
    seed: u64,
}

impl Home {
    /// The pair of one square, if it has a shore in the forest.
    fn find(planet: &Arc<Planet>, placement: &Placement, square: (u8, u32, u32)) -> Option<Self> {
        let (face, x, y) = square;
        let site = planet.site();
        let good = |dir: DVec3| {
            let s = planet.surface(dir, 0.0);
            (4.0..14.0).contains(&s.bank) && s.forest > 0.6 && s.climb < 0.05 && s.height - s.river < 2.0
        };
        // Near the landing they keep to where someone who steps out and wanders off can meet them, but out of the first view.
        let home = cube_uv(site.landing, LEVEL);
        let at_landing = (home.0, home.1 as u32, home.2 as u32) == square;
        let spot = |i: u32| {
            if at_landing {
                let (r, a) = (130.0 + 330.0 * (i as f64 / 1500.0), i as f64 * 2.399_963);
                let ahead = tangent(site.landmark, site.landing);
                walk_over(site.landing, ahead * a.cos() + ahead.cross(site.landing) * a.sin(), r)
            } else {
                // Two irrational steps fill the square evenly.
                let at = |v: u32, step: f64| v as f64 + 0.1 + 0.8 * (i as f64 * step).fract();
                cube_dir(face, LEVEL, at(x, 0.754_877_666), at(y, 0.569_840_291))
            }
        };
        let seen = |d: DVec3| at_landing && placement.away(d) < 0.5;
        let middle = (0..1500).map(spot).find(|d| good(*d) && !seen(*d))?;
        let map = Map::new(planet, middle, site.landmark);
        let shore = mind::shore(&map, DVec2::ZERO)?;
        // Halls, gaps and glades between 40 and 230 m from the water, in the order that makes a round of them.
        let inland = -dvec2(shore.2.sin(), shore.2.cos());
        let mut rooms: Vec<DVec2> = (placement.rooms_about(middle, 230.0).iter())
            .filter(|r| r.kin != Kin::Thicket)
            .map(|r| map.onto(r.mid))
            .map(|p| dvec2(p.x, p.z))
            .filter(|p| (40.0..230.0).contains(&p.length()) && p.normalize().dot(inland) > 0.1 && map.depth(*p) == 0.0)
            .collect();
        rooms.sort_by(|a, b| inland.perp_dot(*a).atan2(inland.dot(*a)).total_cmp(&inland.perp_dot(*b).atan2(inland.dot(*b))));
        // Beside the middle of a room, where nothing lies in the way.
        let aside = |p: &DVec2| *p + dvec2(-p.y, p.x).normalize() * 13.0;
        let mine: Vec<DVec2> = rooms.iter().step_by(2).map(aside).collect();
        let other: Vec<DVec2> = rooms.iter().skip(1).step_by(2).map(aside).collect();
        if mine.is_empty() || other.is_empty() {
            return None;
        }
        let first = [vec![shore.0], mine].concat();
        // The second comes down to the water a little further along.
        let along = dvec2(inland.y, -inland.x);
        let second = [vec![shore.0 + along * 17.0 + inland * 6.0], other].concat();
        Some(Self { map, shore, rounds: [first, second], seed: (face as u64) << 60 | (x as u64) << 30 | y as u64 })
    }
}

struct Animal {
    walker: Walker,
    mind: Mind,
    trunks: Vec<Trunk>,
    asked: DVec2,
}

struct Pair {
    map: Map,
    animals: [Animal; 2],
}

/// Is there a pair around here? Worked out on a thread of its own, from this place.
enum Search {
    Idle,
    Waiting(DVec3, Receiver<Option<Home>>),
    Done(DVec3),
}

/// Fine and coarse.
type Skins = Arc<[Skin; 2]>;

/// The bowbacks near the player.
pub struct Bowbacks {
    planet: Arc<Planet>,
    placement: Arc<Placement>,
    skins: Option<Skins>,
    growing: Option<Receiver<Skins>>,
    /// For each animal of a pair its two meshes.
    meshes: Vec<[MeshId; 2]>,
    vertices: Vec<Vertex>,
    pair: Option<Pair>,
    search: Search,
    left: f64,
}

/// What an animal looks like at one moment.
struct Seen {
    pose: Pose,
    glow: f32,
}

impl Bowbacks {
    pub fn new(planet: Arc<Planet>, placement: Arc<Placement>) -> Self {
        Self { planet, placement, skins: None, growing: None, meshes: Vec::new(), vertices: Vec::new(), pair: None, search: Search::Idle, left: 0.0 }
    }

    /// Let `dt` seconds pass for the pair that lives near `eye`, and hand what shows of it to `props`.
    pub fn live(&mut self, gpu: &Gpu, props: &mut Props, forest: &Forest, eye: DVec3, flying: bool, dt: f64) {
        self.clear(props);
        let dir = eye.normalize();
        if eye.length() - PLANET_RADIUS > 9000.0 || eye.length() - PLANET_RADIUS - self.planet.height(dir, 200.0) > 400.0 {
            self.pair = None;
            return;
        }
        if self.pair.as_ref().is_some_and(|p| arc(p.map.middle, dir) > GONE) {
            self.pair = None;
            self.search = Search::Idle;
        }
        if self.pair.is_none() {
            self.look_for_home(dir);
        }
        if self.pair.is_none() || !self.dressed(gpu, props) {
            return;
        }
        let pair = self.pair.as_mut().unwrap();
        // Small steps, so that springs stay calm when frames do not.
        const TICK: f64 = 1.0 / 90.0;
        self.left = (self.left + dt).min(0.1);
        let who = Visitor { at: pair.map.onto(eye), flying };
        while self.left >= TICK {
            self.left -= TICK;
            pair.step(forest, who, TICK);
        }
        let map = pair.map.clone();
        let seen = pair.animals.each_ref().map(|a| Seen { pose: a.walker.pose(), glow: 0.35 + 1.3 * a.mind.stir as f32 });
        for (i, s) in seen.iter().enumerate() {
            self.show(gpu, props, &map, i, s, eye);
        }
    }

    /// Legs to walk into.
    pub fn solid(&self) -> Vec<Trunk> {
        let Some(pair) = &self.pair else { return Vec::new() };
        let feet = pair.animals.iter().flat_map(|a| a.walker.planted().map(|(_, p)| p));
        feet.map(|p| Trunk { base: pair.map.out(p), radius: 0.4, height: 5.0 }).collect()
    }

    /// What the first of the pair is doing and where it stands, for tests and pictures.
    pub fn first(&self) -> Option<(Doing, DVec3)> {
        self.pair.as_ref().map(|p| (p.animals[0].mind.doing, p.map.out(p.animals[0].walker.face().0)))
    }

    fn clear(&self, props: &mut Props) {
        props.list.retain(|p| !self.meshes.iter().flatten().any(|m| *m == p.mesh));
    }

    fn look_for_home(&mut self, dir: DVec3) {
        match &self.search {
            Search::Waiting(from, answer) => match answer.try_recv() {
                Ok(Some(home)) => {
                    if arc(home.map.middle, dir) < NEAR {
                        self.pair = Some(Pair::new(home));
                    }
                    self.search = Search::Done(*from);
                }
                Ok(None) | Err(TryRecvError::Disconnected) => self.search = Search::Done(*from),
                Err(TryRecvError::Empty) => {}
            },
            // A shore that was too far away may have come nearer after a while.
            Search::Done(from) if arc(*from, dir) < 200.0 => {}
            _ => {
                let (face, u, v) = cube_uv(dir, LEVEL);
                let square = (face, u as u32, v as u32);
                let (tell, answer) = channel();
                let (planet, placement) = (self.planet.clone(), self.placement.clone());
                std::thread::spawn(move || tell.send(Home::find(&planet, &placement, square)));
                self.search = Search::Waiting(dir, answer);
            }
        }
    }

    /// Have the skins been grown? Starts that the first time.
    fn dressed(&mut self, gpu: &Gpu, props: &mut Props) -> bool {
        if self.skins.is_some() {
            return true;
        }
        let growing = self.growing.get_or_insert_with(|| {
            let (tell, answer) = channel();
            std::thread::spawn(move || tell.send(Arc::new([0.105, 0.21].map(|fine| Skin::new(Plan::arch(), fine, 1)))));
            answer
        });
        let Ok(skins) = growing.try_recv() else { return false };
        self.dress(gpu, props, skins);
        true
    }

    fn dress(&mut self, gpu: &Gpu, props: &mut Props, skins: Skins) {
        let rest = walk::standing(&skins[0].plan);
        self.meshes = (0..2)
            .map(|_| {
                [0, 1].map(|k| {
                    skins[k].bend(&rest.bones, &rest.drag, &mut self.vertices);
                    props.add(gpu, &self.vertices, &skins[k].indices)
                })
            })
            .collect();
        self.skins = Some(skins);
    }

    fn show(&mut self, gpu: &Gpu, props: &mut Props, map: &Map, which: usize, s: &Seen, eye: DVec3) {
        let at = map.out(s.pose.origin);
        let coarse = (at.distance(eye) > FINE) as usize;
        let skins = self.skins.as_ref().expect("dressed before it shows");
        skins[coarse].bend(&s.pose.bones, &s.pose.drag, &mut self.vertices);
        let mesh = self.meshes[which][coarse];
        props.reshape(gpu, mesh, &self.vertices);
        props.list.push(Prop { rotation: map.turn(), glow: s.glow, ..Prop::new(mesh, at) });
    }
}

impl Pair {
    fn new(home: Home) -> Self {
        let Home { map, shore, rounds: [first, second], seed } = home;
        // One is drinking when it is first seen. The other stands off among the trees behind it.
        let start = shore.0 - dvec2(shore.2.sin(), shore.2.cos()) * Plan::arch().legs[0].sole.z as f64;
        let to = second[0] - shore.0;
        let back = shore.0 - dvec2(shore.2.sin(), shore.2.cos()) * 34.0 + to;
        let animal = |at: DVec2, yaw: f64, places: Vec<DVec2>, water: DVec3, drinks: bool| Animal {
            walker: Walker::new(&Plan::arch(), at, yaw, &map),
            mind: Mind::new(places, water, drinks, seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ drinks as u64),
            trunks: Vec::new(),
            asked: DVec2::INFINITY,
        };
        let sip = mind::shore(&map, second[0]).map_or(shore.1, |s| s.1);
        let animals = [animal(start, shore.2, first, shore.1, true), animal(back, shore.2 + 0.7, second, sip, false)];
        Self { map, animals }
    }

    fn step(&mut self, forest: &Forest, who: Visitor, dt: f64) {
        let others = self.animals.each_ref().map(|a| (a.walker.face().0, matches!(a.mind.doing, Doing::Watching | Doing::Leaving)));
        for (i, a) in self.animals.iter_mut().enumerate() {
            let at = a.walker.at();
            if a.asked.distance(at) > 4.0 {
                a.asked = at;
                a.trunks = forest.obstacles(self.map.out(dvec3(at.x, self.map.height(at), at.y)), 20.0);
            }
            let wish = a.mind.think(&a.walker, Some(who), Some(others[1 - i]), &Way { map: &self.map, trunks: &a.trunks }, dt);
            a.walker.step(&wish, &self.map, dt);
        }
    }
}
