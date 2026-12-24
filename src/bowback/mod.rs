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
use shape::{Plan, Shine, Skin};
use walk::{Floor, Pose, Walker};

/// Cube subdivision with room for one pair per square, about 1.2 km.
const LEVEL: u32 = 13;
/// Metres from their shore at which a pair appears and is forgotten.
const NEAR: f64 = 800.0;
const GONE: f64 = 1000.0;
/// Up to here an animal wears its fine skin.
const FINE: f64 = 45.0;
/// Past here it moves in every third frame only, which nobody can tell, and past here nothing of it can be seen.
const SLOW: f64 = 100.0;
const LOST: f64 = 450.0;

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
        // The pair nearest to the landing keeps to its side of the river, where someone who steps out can reach it on foot.
        let home = cube_uv(site.landing, LEVEL);
        let at_landing = (home.0, home.1 as u32, home.2 as u32) == square;
        let spot = |i: u32| {
            if at_landing {
                let (r, a) = (190.0 + 500.0 * (i as f64 / 1500.0), i as f64 * 2.399_963);
                let ahead = tangent(site.landmark, site.landing);
                walk_over(site.landing, ahead * a.cos() + ahead.cross(site.landing) * a.sin(), r)
            } else {
                // Two irrational steps fill the square evenly.
                let at = |v: u32, step: f64| v as f64 + 0.1 + 0.8 * (i as f64 * step).fract();
                cube_dir(face, LEVEL, at(x, 0.754_877_666), at(y, 0.569_840_291))
            }
        };
        let within_reach = |d: DVec3| {
            let (long, way) = (arc(site.landing, d), tangent(d, site.landing));
            let wet = |k: usize| planet.surface(walk_over(site.landing, way, k as f64 * 8.0), 0.0);
            !at_landing || (1..(long / 8.0) as usize).map(wet).all(|s| s.water - s.height < 0.3)
        };
        let seed = (face as u64) << 60 | (x as u64) << 30 | y as u64;
        (0..1500).map(spot).filter(|d| good(*d) && within_reach(*d)).find_map(|d| Self::settle(planet, placement, d, seed))
    }

    /// Their rounds from a place by the water, if there is enough forest around it.
    fn settle(planet: &Arc<Planet>, placement: &Placement, middle: DVec3, seed: u64) -> Option<Self> {
        let site = planet.site();
        let map = Map::new(planet, middle, site.landmark);
        let shore = mind::shore(&map, DVec2::ZERO)?;
        // Halls, gaps and glades between 40 and 230 m from the water, in the order that makes a round of them.
        let inland = -dvec2(shore.2.sin(), shore.2.cos());
        let mut rooms: Vec<DVec2> = (placement.rooms_about(middle, 230.0).iter())
            .filter(|r| r.kin != Kin::Thicket)
            .map(|r| map.onto(r.mid * (PLANET_RADIUS + map.level)))
            .map(|p| dvec2(p.x, p.z))
            // Nobody stands where a lander comes down.
            .filter(|p| arc(map.dir(*p), site.landing) > 80.0)
            .filter(|p| (40.0..230.0).contains(&p.length()) && p.normalize().dot(inland) > -0.3 && map.depth(*p) == 0.0)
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
        Some(Self { map, shore, rounds: [first, second], seed })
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
    /// Where each was last bent, and frames since the start.
    bent: [Option<DVec3>; 2],
    turn: usize,
    /// For pictures: wait for the skins instead of showing nothing until they have grown.
    patient: bool,
}

/// What there is to hear of one.
#[derive(Clone, Copy, Debug)]
pub struct Heard {
    pub at: DVec3,
    pub treads: u32,
    pub drinks: bool,
}

/// What an animal looks like at one moment.
struct Seen {
    pose: Pose,
    shine: Shine,
}

impl Bowbacks {
    pub fn new(planet: Arc<Planet>, placement: Arc<Placement>) -> Self {
        Self { planet, placement, skins: None, growing: None, meshes: Vec::new(), vertices: Vec::new(), pair: None, search: Search::Idle, left: 0.0, bent: [None; 2], turn: 0, patient: false }
    }

    /// Find the pair of the square around `dir` without waiting for it to turn up. Returns where the first one stands,
    /// and the way from there out over the water.
    pub fn visit(&mut self, dir: DVec3) -> Option<(DVec3, DVec3)> {
        let (face, u, v) = cube_uv(dir, LEVEL);
        let pair = Pair::new(Home::find(&self.planet, &self.placement, (face, u as u32, v as u32))?);
        let first = &pair.animals[0].walker;
        let (at, yaw) = (first.at(), first.yaw());
        let there = pair.map.out(dvec3(at.x, pair.map.height(at), at.y));
        let water = pair.map.turn() * dvec3(yaw.sin(), 0.0, yaw.cos());
        self.search = Search::Done(pair.map.middle);
        self.patient = true;
        self.pair = Some(pair);
        Some((there, water))
    }

    /// Bring a pair to a place far off, where it stands against the light on the water for someone at `eye`. For
    /// pictures: it lives there as it would at home. Returns where.
    pub fn against(&mut self, eye: DVec3, light: DVec3) -> Option<DVec3> {
        let here = Map::new(&self.planet, eye.normalize(), light);
        let level = here.onto(eye).y;
        let ground = |p: DVec2| (here.height(p), here.depth(p));
        let trunks: Vec<(DVec2, f64)> = (self.placement.trunks_near(&self.planet, eye, 170.0).iter())
            .map(|t| (here.onto(t.base), t.radius as f64))
            .map(|(p, r)| (dvec2(p.x, p.z), r))
            .collect();
        let mut best = (f64::MIN, DVec2::ZERO);
        for turn in -28..=28 {
            let way = DVec2::from_angle(turn as f64 * 0.02).rotate(DVec2::Y);
            for metres in (60..=165).step_by(5).map(f64::from) {
                let at = way * metres;
                let (height, depth) = ground(at);
                let clear = (1..20).all(|k| {
                    let s = k as f64 / 20.0;
                    ground(at * s).0 < level + (height + 2.0 - level) * s
                });
                let hidden = trunks.iter().filter(|(p, r)| p.dot(way) < metres && p.dot(way) > 0.0 && p.perp_dot(way).abs() < r + 2.0).count();
                let water = (1..=12).filter(|k| ground(way * (metres + 12.0 * *k as f64)).1 > 0.1).count() as f64 / 12.0;
                if depth > 0.4 || !clear || height - level > 2.5 {
                    continue;
                }
                let score = 3.0 * water - 1.5 * hidden as f64 - (turn as f64 * 0.02).abs() * 3.0 - (metres - 105.0).abs() / 70.0;
                if score > best.0 {
                    best = (score, at);
                }
            }
        }
        if best.0 == f64::MIN {
            return None;
        }
        let middle = here.dir(best.1);
        self.pair = Some(Pair::new(Home::settle(&self.planet, &self.placement, middle, 7)?));
        self.search = Search::Done(middle);
        self.patient = true;
        Some(here.out(dvec3(best.1.x, ground(best.1).0, best.1.y)))
    }

    /// Let `dt` seconds pass for the pair that lives near `eye`, and hand what shows of it to `props`.
    /// `lander` is where it stands or flies.
    pub fn live(&mut self, gpu: &Gpu, props: &mut Props, forest: &Forest, eye: DVec3, lander: DVec3, flying: bool, dt: f64) {
        self.clear(props);
        let dir = eye.normalize();
        if eye.length() - PLANET_RADIUS > 9000.0 || eye.length() - PLANET_RADIUS - self.planet.height(dir, 200.0) > 400.0 {
            (self.pair, self.bent) = (None, [None; 2]);
            return;
        }
        if self.pair.as_ref().is_some_and(|p| arc(p.map.middle, dir) > GONE) {
            (self.pair, self.bent) = (None, [None; 2]);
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
            pair.step(&|at, reach| forest.obstacles(at, reach), Some(who), Some(lander), TICK);
        }
        let map = pair.map.clone();
        let seen = pair.animals.each_ref().map(|a| Seen { pose: a.walker.pose(), shine: a.mind.shine() });
        self.turn += 1;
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

    /// What there is to hear of both: where their heads are, how often a foot has come down, and whether they drink.
    pub fn heard(&self) -> Option<[Heard; 2]> {
        let pair = self.pair.as_ref()?;
        Some(pair.animals.each_ref().map(|a| Heard { at: pair.map.out(a.walker.face().0), treads: a.walker.treads, drinks: a.mind.doing == Doing::Drinking(true) }))
    }

    /// What both are doing and where their heads are, for tests and pictures.
    pub fn both(&self) -> Option<[(Doing, DVec3); 2]> {
        self.pair.as_ref().map(|p| p.animals.each_ref().map(|a| (a.mind.doing, p.map.out(a.walker.face().0))))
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
        let now = if self.patient { growing.recv().ok() } else { growing.try_recv().ok() };
        let Some(skins) = now else { return false };
        self.dress(gpu, props, skins);
        true
    }

    fn dress(&mut self, gpu: &Gpu, props: &mut Props, skins: Skins) {
        let rest = walk::standing(&skins[0].plan);
        self.meshes = (0..2)
            .map(|_| {
                [0, 1].map(|k| {
                    skins[k].bend(&rest.bones, &rest.drag, &Shine::default(), &mut self.vertices);
                    props.add(gpu, &self.vertices, &skins[k].indices)
                })
            })
            .collect();
        self.skins = Some(skins);
    }

    fn show(&mut self, gpu: &Gpu, props: &mut Props, map: &Map, which: usize, s: &Seen, eye: DVec3) {
        let at = map.out(s.pose.origin);
        let far = at.distance(eye);
        if far > LOST {
            self.bent[which] = None;
            return;
        }
        let coarse = (far > FINE) as usize;
        let as_before = self.bent[which].filter(|_| far > SLOW && !(self.turn + which).is_multiple_of(3));
        if let Some(at) = as_before {
            props.list.push(Prop { rotation: map.turn(), ..Prop::new(self.meshes[which][coarse], at) });
            return;
        }
        self.bent[which] = Some(at);
        let skins = self.skins.as_ref().expect("dressed before it shows");
        skins[coarse].bend(&s.pose.bones, &s.pose.drag, &s.shine, &mut self.vertices);
        let mesh = self.meshes[which][coarse];
        props.reshape(gpu, mesh, &self.vertices);
        props.list.push(Prop { rotation: map.turn(), ..Prop::new(mesh, at) });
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

    fn step(&mut self, obstacles: &dyn Fn(DVec3, f64) -> Vec<Trunk>, who: Option<Visitor>, lander: Option<DVec3>, dt: f64) {
        let others = self.animals.each_ref().map(|a| (a.walker.face().0, a.mind.alert()));
        for (i, a) in self.animals.iter_mut().enumerate() {
            let at = a.walker.at();
            let lander = lander.map(|l| self.map.onto(l));
            if a.asked.distance(at) > 4.0 {
                a.asked = at;
                a.trunks = obstacles(self.map.out(dvec3(at.x, self.map.height(at), at.y)), 20.0);
            }
            let wish = a.mind.think(&a.walker, who, Some(others[1 - i]), &Way { map: &self.map, trunks: &a.trunks, keep_off: [who.map(|w| (w.at, 5.0)), lander.map(|l| (l, 11.0)), Some((others[1 - i].0, 7.0))] }, dt);
            a.walker.step(&wish, &self.map, dt);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trip::tests::test_forest;

    const DT: f64 = 1.0 / 60.0;

    fn pair() -> Pair {
        let planet = crate::flight::test_bodies().planet.clone();
        let (face, u, v) = cube_uv(planet.site().landing, LEVEL);
        Pair::new(Home::find(&planet, test_forest(), (face, u as u32, v as u32)).expect("a pair lives by the landing"))
    }

    /// Five minutes of their own business: no foot slides or sinks, no trunk is walked through, and they get about.
    #[test]
    fn they_walk_the_forest() {
        let mut pair = pair();
        let (planet, map) = (pair.map.planet.clone(), pair.map.clone());
        let trunks = |at: DVec3, reach: f64| test_forest().trunks_near(&planet, at, reach);
        let start = pair.animals.each_ref().map(|a| a.walker.at());
        let mut far = [0.0f64; 2];
        let mut before = pair.animals.each_ref().map(|a| a.walker.planted().collect::<Vec<_>>());
        for tick in 0..(300.0 / DT) as usize {
            pair.step(&trunks, None, None, DT);
            for (i, a) in pair.animals.iter().enumerate() {
                let at = a.walker.at();
                far[i] = far[i].max(at.distance(start[i]));
                let now: Vec<_> = a.walker.planted().collect();
                for (leg, p) in &now {
                    let was = before[i].iter().find(|b| b.0 == *leg);
                    assert!(was.is_none_or(|w| w.1.distance(*p) < 1e-9), "foot {leg} slid");
                    assert!((p.y - map.height(dvec2(p.x, p.z))).abs() < 0.02, "foot {leg} is off the ground");
                }
                before[i] = now;
                if tick % 30 == 0 {
                    assert!(map.depth(at) < 0.6, "animal {i} went swimming");
                    let here = map.out(dvec3(at.x, map.height(at), at.y));
                    for t in trunks(here, 6.0) {
                        let p = map.onto(t.base);
                        let gap = dvec2(p.x, p.z).distance(at) - t.radius as f64;
                        assert!(gap > 0.3, "animal {i} is {gap:.1} m from bark after {:.0} s", tick as f64 * DT);
                    }
                }
            }
        }
        assert!(far.iter().all(|f| *f > 30.0), "they stayed where they were: {far:?}");
    }

    /// It looks at whoever comes near, and leaves when they come too close, without running.
    #[test]
    fn it_notices_you() {
        let mut pair = pair();
        let (planet, map) = (pair.map.planet.clone(), pair.map.clone());
        let trunks = |at: DVec3, reach: f64| test_forest().trunks_near(&planet, at, reach);
        let at = pair.animals[0].walker.at();
        let inland = -way2(pair.animals[0].walker.yaw());
        let stand = |pair: &mut Pair, metres: f64, seconds: f64| {
            let p = at + inland * metres;
            let who = Visitor { at: dvec3(p.x, map.height(p) + 1.7, p.y), flying: false };
            for _ in 0..(seconds / DT) as usize {
                pair.step(&trunks, Some(who), None, DT);
            }
            who.at
        };
        stand(&mut pair, 80.0, 3.0);
        assert!(matches!(pair.animals[0].mind.doing, Doing::Drinking(_)));
        let you = stand(&mut pair, 20.0, 6.0);
        assert_eq!(pair.animals[0].mind.doing, Doing::Watching);
        let (head, look) = pair.animals[0].walker.face();
        assert!(look.dot((you - head).normalize()) > 0.5, "it looks past you");
        let was = pair.animals[0].walker.at();
        stand(&mut pair, 9.0, 12.0);
        assert_eq!(pair.animals[0].mind.doing, Doing::Leaving);
        assert!(pair.animals[0].walker.at().distance(was) > 3.0);
        assert!(pair.animals[0].walker.speed < 1.5);
    }

    fn way2(yaw: f64) -> DVec2 {
        dvec2(yaw.sin(), yaw.cos())
    }
}
