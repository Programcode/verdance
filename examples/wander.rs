//! Walk off from the landing and set down in other parts of the jungle, as a player might, and see what is there.
//!
//! cargo run --profile fast --example wander -- OUT [walk0 walk45 ... | hill slope river ridge horn edge ...] [--far 600] [--size 640x360]
//!
//! `walk45` starts 45 degrees to the right of the horn. `at45-300` stands 300 m out that way at once, looking on, and
//! `back45` comes from the far end towards the landing. `hall2` is the second nearest such room of the forest behind the
//! landing, also `gap`, `thicket`, `glade` and `old`, looking towards the horn. Without names it does everything. Walking and landing go through
//! the real controls, so what stops the stand-in player stops a person too.

use std::sync::Arc;

use glam::{DVec3, dvec2};
use verdance::capture::{FORMAT, Readback, settle};
use verdance::flight::{Player, World, arc, tangent, walk_over};
use verdance::forest::{Trees, place::Kin};
use verdance::gpu::Gpu;
use verdance::input::Controls;
use verdance::pilot::face;
use verdance::planet::{PLANET_RADIUS, Planet, east_north_up};
use verdance::renderer::Renderer;
use verdance::trip::Sun;
use verdance::view::View;

const DT: f64 = 1.0 / 60.0;
const SPOTS: [&str; 6] = ["hill", "slope", "river", "ridge", "horn", "edge"];

/// Rise over run across `step` metres.
fn steep(planet: &Planet, dir: DVec3, step: f64) -> f64 {
    let (east, north, _) = east_north_up(dir);
    let h = |v: DVec3| planet.height(walk_over(dir, v, step), step * 0.5);
    f64::hypot(h(east) - h(-east), h(north) - h(-north)) / (2.0 * step)
}

/// Places to land that are nothing like the lake shore, found by what they are.
fn spot(planet: &Planet, name: &str) -> DVec3 {
    let site = planet.site();
    let (east, north, _) = east_north_up(site.valley);
    // Metres east and north of the middle of the valley.
    let at = |x: f64, y: f64| (site.valley + (east * x + north * y) / PLANET_RADIUS).normalize();
    let around = |middle: DVec3, near: f64, far: f64| {
        (0..4000).map(move |i| {
            let (s, c) = (i as f64 * 2.399_963).sin_cos();
            let r = (near * near + (far * far - near * near) * (i as f64 + 0.5) / 4000.0).sqrt();
            (middle + (east * c + north * s) * r / PLANET_RADIUS).normalize()
        })
    };
    let woods = |d: &DVec3| planet.surface(*d, 0.0).forest > 0.7;
    let best = |all: Vec<DVec3>, score: &dyn Fn(DVec3) -> f64| all.into_iter().max_by(|a, b| score(*a).total_cmp(&score(*b))).expect("no such place");
    let proud = |d: DVec3| planet.height(d, 60.0) - (0..8).map(|k| (k as f64 * 0.785).sin_cos()).map(|(s, c)| planet.height(walk_over(d, east * c + north * s, 260.0), 60.0)).sum::<f64>() / 8.0;
    match name {
        "hill" => best(around(site.landing, 1500.0, 6000.0).filter(woods).filter(|d| steep(planet, *d, 20.0) < 0.25).collect(), &proud),
        "slope" => best(around(site.landing, 1500.0, 6000.0).filter(woods).collect(), &|d| -(steep(planet, d, 60.0) - 0.42).abs()),
        "river" => best(around(at(-5_400.0, 3_700.0), 0.0, 900.0).filter(woods).collect(), &|d| -(planet.surface(d, 0.0).bank as f64 - 16.0).abs()),
        // Where the ground turns up into the wall furthest from the horn.
        "ridge" => best(around(site.valley, 3000.0, 11_000.0).filter(woods).filter(|d| arc(*d, site.landmark) > 6000.0 && steep(planet, *d, 25.0) < 0.3).collect(), &|d| {
            (0..8).map(|k| (k as f64 * 0.785).sin_cos()).map(|(s, c)| planet.height(walk_over(d, east * c + north * s, 500.0), 60.0)).fold(f64::MIN, f64::max) - planet.height(d, 60.0)
        }),
        "horn" => {
            let to = tangent(site.landmark, site.landing);
            let foot = (0..800).map(|k| walk_over(site.landing, to, 600.0 + k as f64 * 10.0)).find(|d| steep(planet, *d, 60.0) > 0.6).unwrap_or(site.landmark);
            best(around(foot, 0.0, 500.0).filter(woods).filter(|d| steep(planet, *d, 25.0) < 0.35).collect(), &|d| -arc(d, foot))
        }
        // A way off from water that cannot be seen yet: the river in two places, and a brook that is only a few metres across.
        "shore2" => best(around(at(-2_600.0, 5_100.0), 0.0, 900.0).filter(woods).collect(), &|d| -(planet.surface(d, 0.0).bank as f64 - 70.0).abs()),
        "shore" => best(around(at(-5_400.0, 3_700.0), 0.0, 900.0).filter(woods).collect(), &|d| -(planet.surface(d, 0.0).bank as f64 - 70.0).abs()),
        "brook" => best(around(at(1_500.0, 8_000.0), 0.0, 900.0).filter(woods).filter(|d| steep(planet, *d, 20.0) < 0.3).collect(), &|d| -(planet.surface(d, 0.0).bank as f64 - 55.0).abs()),
        "edge" => {
            // Out through the gap and away until most of the trees are gone.
            let share = |d: DVec3| (0..12).map(|k| (k as f64 * 0.5236).sin_cos()).map(|(s, c)| planet.surface(walk_over(d, east * c + north * s, 150.0), 0.0).forest).sum::<f32>() / 12.0;
            best(around(site.valley, 12_000.0, 70_000.0).filter(|d| planet.surface(*d, 0.0).water < 0.0).collect(), &|d| -((share(d) - 0.45).abs() as f64) - arc(d, site.valley) / 3.0e6)
        }
        _ => panic!("no spot called {name}"),
    }
}

struct Scene {
    gpu: Gpu,
    renderer: Renderer,
    camera: Readback,
    planet: Arc<Planet>,
    bodies: verdance::body::Bodies,
    trees: Trees,
    out: std::path::PathBuf,
    notes: Vec<String>,
}

impl Scene {
    fn step(&mut self, p: &mut Player, c: &Controls) {
        self.trees.follow(&self.renderer.forest, p.eye().position);
        p.step(&World { bodies: &self.bodies, drawn: None, trunks: &self.trees.near, leaves: &self.trees.crowns }, c, DT);
    }

    fn picture(&mut self, p: &Player, name: &str, note: String) {
        let eye = p.eye();
        let view = View {
            eye: eye.position,
            rotation: eye.rotation,
            fov_y: eye.fov_y as f32,
            sun_dir: Sun::new(&self.planet).at(105.0).as_vec3(),
            time: 105.0,
        };
        let loaded = settle(&self.gpu, &mut self.renderer, &view);
        self.renderer.lander.pose = Some(p.lander());
        self.camera.draw(&self.gpu, &mut self.renderer, &view, 2).save(self.out.join(format!("{name}.png"))).unwrap();
        let stats = self.renderer.forest.stats(&self.gpu);
        let s = self.planet.surface(eye.position.normalize(), 0.0);
        let trunks = self.renderer.forest.trunks_near(eye.position, 25.0).len();
        let line = format!(
            "{name}: {note}, slope {:.2}, forest {:.2}, damp {:.2}, sand {:.2}, rock {:.2}, bank {:.0}, {trunks} trunks in 25 m, {} k triangles, {} k in shadows{}",
            steep(&self.planet, eye.position.normalize(), 8.0), s.forest, s.moisture, s.sand, s.rock, s.bank.min(999.0),
            stats.triangles / 1000, stats.shadow_triangles.iter().sum::<u64>() / 1000, if loaded { "" } else { ", NOT LOADED" },
        );
        println!("{line}");
        self.notes.push(line);
        // Which kinds cost most.
        let mut kinds: Vec<_> = stats.triangles_by_kind.iter().map(|(k, n)| (n.iter().sum::<u64>() / 1000, k, n.map(|n| n / 1000))).collect();
        kinds.sort_by_key(|k| std::cmp::Reverse(k.0));
        let kinds: Vec<_> = kinds.iter().take(7).map(|(_, k, n)| format!("{k} {n:?}")).collect();
        self.notes.push(format!("    crowd {:.1}, tree detail {:.2}, {}; shadows {:?}", stats.crowd, stats.tree_detail, kinds.join(", "), stats.shadow_triangles.iter().map(|n| n / 1000).collect::<Vec<_>>()));
    }

    /// Head for somewhere on foot and look where that leads, with a picture every `every` metres.
    fn walk(&mut self, p: &mut Player, name: &str, heading: DVec3, far: f64, every: f64) {
        let start = p.eye().position.normalize();
        let goal = walk_over(start, tangent(heading, start), far + 400.0) * (PLANET_RADIUS + self.planet.height(start, 100.0));
        let (mut seconds, mut walked, mut stuck, mut stops) = (0.0, 0.0, 0.0, 0);
        let (mut detour, mut side, mut next, mut turned) = (0.0, 1.0, every, 1.25);
        let mut before = p.eye().position;
        while next < far + 1.0 && seconds < 60.0 + far {
            let at = p.eye().position;
            let up = p.up();
            let way = tangent(goal - at, up);
            let way = if detour > 0.0 { glam::DQuat::from_axis_angle(up, side * turned) * way } else { way };
            // People look a little up in a forest.
            let turn = face(p, (way + up * 0.07).normalize());
            let c = Controls { travel: dvec2(0.0, 1.0), fast: true, look: (turn * 5.0).clamp_length_max(2.5) * DT, ..Default::default() };
            self.step(p, &c);
            let moved = p.eye().position.distance(before);
            before = p.eye().position;
            (seconds, walked) = (seconds + DT, walked + moved);
            detour -= DT;
            stuck = if moved < 0.012 { stuck + DT } else { (stuck - DT).max(0.0) };
            if stuck > 0.6 {
                // Something is in the way: go round it, keeping to one side. Out of a pocket the way leads back, and a
                // side that leads nowhere is given up for the other.
                stops += 1;
                turned = if detour > 0.0 { turned + 0.45 } else { 1.25 };
                if turned > 2.8 {
                    (side, turned) = (-side, 1.25);
                }
                (stuck, detour) = (0.0, f64::min(1.5 + stops as f64 * 0.5, 6.0));
            }
            let gone = arc(start, before.normalize());
            if gone >= next && detour <= 0.0 {
                self.picture(p, &format!("{name}-{next:03.0}"), format!("{seconds:.0} s, {walked:.0} m walked, stopped {stops} times"));
                next += every;
            }
        }
        if next < far + 1.0 {
            let gone = arc(start, before.normalize());
            self.picture(p, &format!("{name}-stop"), format!("GAVE UP after {seconds:.0} s at {gone:.0} m, {walked:.0} m walked, stopped {stops} times"));
        }
    }

    fn land(&mut self, name: &str) {
        let dir = spot(&self.planet, name);
        let home = self.planet.site().landing;
        let mut p = Player::flying(&self.bodies, dir * (PLANET_RADIUS + self.planet.height(dir, 0.0) + 160.0), tangent(self.planet.site().landmark, dir) - dir * 0.25);
        let far = arc(dir, home) / 1000.0;
        self.picture(&p, &format!("{name}-0-above"), format!("{far:.1} km from the landing"));
        let mut seconds = 0.0;
        while !p.parked() && seconds < 90.0 {
            self.step(&mut p, &Controls { climb: -1.0, ..Default::default() });
            seconds += DT;
        }
        for _ in 0..90 {
            let level = -p.look().dot(p.up()) + 0.05;
            self.step(&mut p, &Controls { look: dvec2(0.0, level * 3.0 * DT), ..Default::default() });
        }
        let at = p.lander().0;
        let touching = self.renderer.forest.trunks_near(at, 12.0).iter().map(|t| t.base.distance(at) - t.radius as f64).fold(f64::MAX, f64::min);
        self.picture(&p, &format!("{name}-1-seat"), format!("{} after {seconds:.0} s, nearest bark {:.1} m", if p.parked() { "down" } else { "NOT DOWN" }, touching.min(99.0)));
        for i in 0..240 {
            self.step(&mut p, &Controls { act: i < 12, ..Default::default() });
        }
        if p.walking() {
            let ahead = p.look();
            self.walk(&mut p, &format!("{name}-2"), ahead, 120.0, 60.0);
        } else {
            self.notes.push(format!("{name}: COULD NOT GET OUT"));
        }
    }
}

fn room(name: &str) -> Option<(Kin, usize)> {
    let kins = [("hall", Kin::Hall), ("gap", Kin::Gap), ("thicket", Kin::Thicket), ("glade", Kin::Glade), ("old", Kin::Old)];
    let (kin, n) = kins.into_iter().find_map(|(k, kin)| Some((kin, name.strip_prefix(k)?)))?;
    Some((kin, n.parse::<usize>().unwrap_or(1).max(1) - 1))
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = std::path::PathBuf::from(args.next().expect("give an output folder"));
    let (mut size, mut far, mut names) = ((640, 360), 600.0, Vec::new());
    while let Some(a) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| panic!("{a} needs a value"));
        match a.as_str() {
            "--size" => {
                let v = value();
                let (w, h) = v.split_once('x').expect("--size looks like 640x360");
                size = (w.parse().unwrap(), h.parse().unwrap());
            }
            "--far" => far = value().parse().unwrap(),
            _ => names.push(a),
        }
    }
    if names.is_empty() {
        names = (0..8).map(|i| format!("walk{}", i * 45)).chain(SPOTS.map(String::from)).collect();
    }
    std::fs::create_dir_all(&out).unwrap();
    let gpu = Gpu::new(&verdance::gpu::instance(), None);
    let planet = Arc::new(Planet::new(1));
    let renderer = Renderer::new(&gpu, planet.clone(), size, FORMAT);
    let camera = Readback::new(&gpu, size);
    let bodies = Sun::bodies(planet.clone());
    let mut scene = Scene { gpu, renderer, camera, planet: planet.clone(), bodies, trees: Trees::default(), out, notes: Vec::new() };
    for name in names {
        let site = planet.site();
        let towards = |degrees: f64| glam::DQuat::from_axis_angle(site.landing, -degrees.to_radians()) * tangent(site.landmark, site.landing);
        if let Some((degrees, away)) = name.strip_prefix("at").and_then(|n| n.split_once('-')) {
            let heading = towards(degrees.parse().unwrap());
            let there = walk_over(site.landing, heading, away.parse().unwrap());
            let p = Player::on_foot(&planet, there, tangent(heading, there) + there * 0.07);
            scene.picture(&p, &name, "standing".into());
        } else if name.starts_with("shore") || name == "brook" {
            let from = spot(&planet, &name);
            let (east, north, _) = east_north_up(from);
            let bank = |v: DVec3| planet.surface(walk_over(from, v, 15.0), 0.0).bank as f64;
            let down = (east * (bank(-east) - bank(east)) + north * (bank(-north) - bank(north))).normalize();
            let mut p = Player::on_foot(&planet, from, down);
            scene.walk(&mut p, &name, walk_over(from, down, 500.0), 90.0, 15.0);
        } else if let Some((kin, n)) = room(&name) {
            let behind = walk_over(site.landing, towards(200.0), 350.0);
            let rooms = scene.renderer.forest.placement.rooms_about(behind, 250.0);
            let r = rooms.iter().filter(|r| r.kin == kin).nth(n).expect("no such room near");
            let there = walk_over(r.mid, r.sight.as_dvec3(), -16.0);
            let p = Player::on_foot(&planet, there, r.sight.as_dvec3() + there * 0.12);
            scene.picture(&p, &name, format!("{:.0} m from the landing", arc(there, site.landing)));
        } else if let Some(degrees) = name.strip_prefix("back") {
            let from = walk_over(site.landing, towards(degrees.parse().unwrap()), far + 150.0);
            let mut p = Player::on_foot(&planet, from, tangent(site.landing, from));
            scene.walk(&mut p, &name, site.landing, far, 100.0);
        } else if let Some(degrees) = name.strip_prefix("walk").and_then(|d| d.parse::<f64>().ok()) {
            let heading = towards(degrees);
            let mut p = Player::on_foot(&planet, site.landing, heading);
            scene.walk(&mut p, &name, heading, far, 100.0);
        } else {
            scene.land(&name);
        }
    }
    std::fs::write(scene.out.join("notes.txt"), scene.notes.join("\n")).unwrap();
}
