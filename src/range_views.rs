//! Still views of the snowy range and of the beach on the horn's coast, the second and third places to land, and of the
//! cliffs by the horn from nearer than the trip goes.

use std::sync::Arc;

use glam::{DQuat, DVec3};

use crate::flight::{tangent, walk_over};
use crate::planet::{PLANET_RADIUS, Planet};
use crate::trip::{Script, Sun};
use crate::view::View;

pub const SHOTS: [&str; 16] = [
    "range-far", "range-falling", "range-near", "range-landed", "range-lake", "range-belts", "range-woods", "range-meadow",
    "coast-far", "coast-falling", "coast-air", "coast-landed", "coast-surf",
    "cliff-near", "cliff-foot", "cliff-ring",
];

/// Seconds on the trip's clock at which all of them are taken.
const WHEN: f64 = 105.0;

pub struct RangeViews {
    planet: Arc<Planet>,
    pass: DVec3,
    sun: DVec3,
    /// Eye and the point it looks at.
    eyes: Vec<(DVec3, DVec3)>,
}

impl RangeViews {
    pub fn new(planet: Arc<Planet>) -> Self {
        let (pass, look) = planet.pass();
        let right = look.cross(pass);
        let above = |dir: DVec3, metres: f64| {
            let s = planet.surface(dir, 0.0);
            dir * (PLANET_RADIUS + s.height.max(s.water) + metres)
        };
        let at = |ahead: f64, aside: f64| (pass + (look * ahead + right * aside) / PLANET_RADIUS).normalize();
        let high = |ahead: f64, aside: f64, metres: f64| at(ahead, aside) * (PLANET_RADIUS + metres);
        // Where the saddle begins to fall away.
        let brink = (0..60).map(|k| at(k as f64 * 5.0, 0.0)).find(|d| planet.height(*d, 8.0) < planet.height(pass, 8.0) - 2.5).unwrap_or(pass);
        // Coming from the horn's side.
        let from_home = tangent(planet.site().valley, pass) * 0.86 + tangent(planet.site().valley, pass).cross(pass) * 0.5;
        let back = |metres: f64, up: f64| walk_over(pass, from_home.normalize(), metres) * (PLANET_RADIUS + up);
        let mut eyes = vec![
            (back(95_000.0, 100_000.0), above(pass, 0.0)),
            (back(34_000.0, 30_000.0), above(pass, 0.0)),
            (high(-4_200.0, 1_500.0, planet.height(pass, 0.0) + 2_300.0), high(1_500.0, 0.0, planet.height(pass, 0.0) - 200.0)),
            (above(brink, 1.7), high(6_000.0, 0.0, planet.height(pass, 0.0) - 550.0)),
        ];
        // By the lake, a little nearer to the water than where the lander sets down.
        let (landing, wall) = planet.haven();
        let ahead = tangent(wall, landing);
        eyes.push((above(walk_over(landing, ahead, 12.0), 1.7), walk_over(landing, ahead, 900.0) * (PLANET_RADIUS + planet.height(landing, 0.0) + 130.0)));
        let sun = Sun::new(&planet).at(WHEN);
        // Level spots in two of the belts, facing the highest skyline that the sun is not behind.
        let middle = planet.range();
        let (east, north, _) = crate::planet::east_north_up(middle);
        let spot = |climb: f32| {
            let score = |d: &DVec3| {
                let s = planet.surface(*d, 0.0);
                let lie = |a: DVec3| (planet.height(walk_over(*d, a, 25.0), 8.0) - planet.height(walk_over(*d, -a, 25.0), 8.0)).abs() / 50.0;
                -8.0 * (s.climb - climb).abs() as f64 - 3.0 * lie(tangent(east, *d)).max(lie(tangent(north, *d))) - 2.0 * (s.water > s.height) as u32 as f64 + 1.5 * s.moisture as f64
            };
            let all = (0..6_000).map(|i| {
                let (r, a) = (40_000.0 * (i as f64 / 6_000.0).sqrt(), i as f64 * 2.399_963);
                walk_over(middle, east * a.cos() + north * a.sin(), r)
            });
            all.map(|d| (score(&d), d)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1
        };
        let skyline = |d: DVec3| {
            let from = planet.height(d, 0.0);
            let rise = |way: DVec3| (2..40).map(|k| (planet.height(walk_over(d, way, k as f64 * 150.0), 60.0) - from) / (k as f64 * 150.0)).fold(0.0, f64::max);
            let ways = (0..24).map(|k| DQuat::from_axis_angle(d, k as f64 * std::f64::consts::TAU / 24.0) * tangent(pass, d));
            ways.max_by(|a, b| (rise(*a) - 0.3 * a.dot(sun)).total_cmp(&(rise(*b) - 0.3 * b.dot(sun)))).unwrap()
        };
        let stand = |d: DVec3| {
            let ahead = skyline(d);
            (above(d, 1.7), walk_over(d, ahead, 1_500.0) * (PLANET_RADIUS + planet.height(d, 0.0) + 230.0))
        };
        // By the brook, along the water towards the higher mountains.
        let meadow = planet.meadow();
        let round = |k: u32| DQuat::from_axis_angle(meadow, k as f64 * std::f64::consts::TAU / 32.0) * tangent(pass, meadow);
        let water = (0..32).map(round).min_by(|a, b| [*a, *b].map(|w| planet.surface(walk_over(meadow, w, 24.0), 0.0).bank).into_iter().reduce(|x, y| x - y).unwrap().total_cmp(&0.0)).unwrap();
        let shore = walk_over(meadow, water, 17.5);
        let along = water.cross(meadow);
        let ahead = if skyline(meadow).dot(along) > 0.0 { along } else { -along };
        // From the air down the valley, as far back as nothing stands in the way.
        let over = planet.height(meadow, 0.0) + 520.0;
        let open = |r: f64| (1..30).all(|k| planet.height(walk_over(meadow, -ahead, r * k as f64 / 30.0), 60.0) < over - 520.0 * (1.0 - k as f64 / 30.0).max(0.3));
        let back = (4..12).map(|k| k as f64 * 300.0).take_while(|r| open(*r)).last().unwrap_or(900.0);
        eyes.push((walk_over(meadow, -ahead, back) * (PLANET_RADIUS + over), walk_over(meadow, ahead, 900.0) * (PLANET_RADIUS + over - 330.0)));
        // A few steps on from there, past the trunk of a tree.
        let woods = spot(0.30);
        eyes.push(stand(walk_over(woods, skyline(woods), 9.0)));
        eyes.push((above(shore, 1.7), walk_over(shore, (ahead + 0.45 * water).normalize(), 1_500.0) * (PLANET_RADIUS + planet.height(shore, 0.0) + 170.0)));
        // Out over the sea and down to the beach, then to the edge of the water.
        let (beach, stack) = planet.beach();
        let (out, side) = (tangent(stack, beach), tangent(stack, beach).cross(beach));
        let off = |ahead: f64, aside: f64| (beach + (out * ahead + side * aside) / PLANET_RADIUS).normalize();
        eyes.extend([
            (off(150_000.0, 60_000.0) * (PLANET_RADIUS + 190_000.0), above(beach, 0.0)),
            (off(17_000.0, -9_000.0) * (PLANET_RADIUS + 26_000.0), above(off(2_500.0, 1_500.0), 0.0)),
            (off(-260.0, 420.0) * (PLANET_RADIUS + 190.0), above(off(700.0, -120.0), 0.0)),
            (above(beach, 1.7), above(off(900.0, 260.0), 40.0)),
            (above(off(20.0, 0.0), 1.7), above(off(150.0, 260.0), -4.0)),
        ]);
        // The horn's face as the lander sees it from 300 m, its foot from over the trees, and the ring across the valley.
        let site = planet.site();
        let steep = |d: DVec3, way: DVec3| (planet.height(walk_over(d, way, 20.0), 8.0) - planet.height(walk_over(d, -way, 20.0), 8.0)) / 40.0;
        let to = tangent(site.landmark, site.landing);
        let level = 0.4 * planet.height(site.landmark, 0.0) + 0.6 * planet.height(site.landing, 0.0);
        let hit = (0..2_000).map(|k| k as f64 * 5.0).find(|r| planet.height(walk_over(site.landing, to, *r), 8.0) > level).unwrap_or(3_000.0);
        eyes.push((walk_over(site.landing, to, hit - 300.0) * (PLANET_RADIUS + level), walk_over(site.landing, to, hit) * (PLANET_RADIUS + level + 20.0)));
        // The first place on the way from `d` where the ground turns up into a wall, and how open and sunny it is there.
        let (east, north, _) = crate::planet::east_north_up(site.valley);
        let wall = |d: DVec3, way: DVec3, from: f64, enough: f64| {
            let r = (0..1_100).map(|k| from + k as f64 * 10.0).find(|r| steep(walk_over(d, way, *r), way) > enough)?;
            let trees = (1..6).map(|k| planet.surface(walk_over(d, way, r - 12.0 * k as f64), 0.0).forest as f64).sum::<f64>() / 5.0;
            let foot = walk_over(d, way, r - 25.0);
            let (low, up) = (planet.height(foot, 8.0) + 6.0, sun.dot(foot));
            let rise = (planet.height(walk_over(foot, way, 300.0), 8.0) - low) / 300.0;
            let lit = (1..200).all(|k| planet.height(walk_over(foot, tangent(sun, foot), k as f64 * 25.0), 8.0) < low + k as f64 * 25.0 * up);
            Some((walk_over(d, way, r), way, 2.5 * rise - 2.0 * trees - 1.5 * way.dot(sun) + 3.0 * lit as u32 as f64))
        };
        let ways = |n: i32| (0..n).map(move |k| (k as f64 * std::f64::consts::TAU / n as f64).sin_cos()).map(|(s, c)| east * c + north * s);
        let foot = wall(site.landing, to, 600.0, 1.3);
        let ring = ways(48).filter_map(|w| wall(site.valley, w, 1_000.0, 0.8)).filter(|(d, ..)| d.angle_between(site.landmark) * PLANET_RADIUS > 3_500.0);
        let best = |a: (DVec3, DVec3, f64), b: (DVec3, DVec3, f64)| if b.2 > a.2 { b } else { a };
        for (found, back, up) in [(foot, 20.0, 50.0), (ring.reduce(best), 260.0, 90.0)] {
            let (d, way, _) = found.expect("no wall by the horn");
            eyes.push((above(walk_over(d, -way, back), up), above(walk_over(d, way, 60.0), 0.3 * up)));
        }
        Self { planet, pass, sun, eyes }
    }
}

/// One second for each view, in the order of `SHOTS`.
impl Script for RangeViews {
    fn duration(&self) -> f64 {
        SHOTS.len() as f64
    }
    fn shot_time(&self, name: &str) -> Option<f64> {
        SHOTS.iter().position(|s| *s == name).map(|i| i as f64)
    }
    fn view(&self, time: f64) -> View {
        let (eye, target) = self.eyes[(time as usize).min(self.eyes.len() - 1)];
        View { eye, rotation: View::look_at(eye, target, eye.normalize()), fov_y: 0.95, sun_dir: self.sun.as_vec3(), time: WHEN }
    }
    fn lander(&self, _: f64) -> Option<(DVec3, DQuat)> {
        None
    }
    fn chapter(&self, time: f64) -> &'static str {
        SHOTS[(time as usize).min(SHOTS.len() - 1)]
    }
    fn clearance(&self, eye: DVec3) -> f64 {
        eye.length() - PLANET_RADIUS - self.ground(eye).2
    }
    fn ground(&self, eye: DVec3) -> (usize, DVec3, f64) {
        let dir = eye.normalize();
        (0, dir, self.planet.height(dir, 0.0))
    }
    fn distance(&self, eye: DVec3) -> f64 {
        eye.angle_between(self.pass) * PLANET_RADIUS
    }
    fn on_foot(&self, time: f64) -> bool {
        matches!(time as usize, 3 | 4 | 6 | 7 | 11 | 12)
    }
}
