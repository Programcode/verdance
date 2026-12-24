//! Look at the bowback without waiting for a landing.
//!
//! cargo run --profile fast --example bowback -- OUT sketch            all plans and a stride, drawn plainly on the processor
//! cargo run --profile fast --example bowback -- OUT light [PLAN ...]  standing in the jungle against the morning sun
//! cargo run --profile fast --example bowback -- OUT meet            walk up to the pair that lives nearest to the landing
//! cargo run --profile fast --example bowback -- OUT clip [SECONDS]    a walk through the jungle, 24 pictures a second

use std::path::Path;
use std::sync::Arc;

use glam::{DQuat, DVec2, DVec3, Vec3, dvec2, dvec3, vec3};
use image::{Rgb, RgbImage};
use verdance::bowback::{Bowbacks, Map};
use verdance::bowback::shape::{PLANS, Plan, Shine, Skin};
use verdance::bowback::walk::{Floor, Head, Pose, Walker, Wish, standing};
use verdance::capture::{FORMAT, Readback, settle};
use verdance::flight::{arc, tangent, walk_over};
use verdance::gpu::Gpu;
use verdance::planet::{PLANET_RADIUS, Planet};
use verdance::props::{Prop, Vertex};
use verdance::renderer::Renderer;
use verdance::trip::{Sun, Trip};
use verdance::view::View;

const SHINE: Shine = Shine { calm: 0.07, stir: 0.0, clock: 0.0 };

/// Paint a skin onto part of a picture, seen level from `turn` radians round, `scale` pixels to a metre.
fn sketch(skin: &Skin, pose: &Pose, floor: &impl Floor, picture: &mut RgbImage, foot: (f32, f32), turn: f32, scale: f32) {
    let mut v: Vec<Vertex> = Vec::new();
    skin.bend(&pose.bones, &pose.drag, &SHINE, &mut v);
    let (right, away) = (vec3(turn.cos(), 0.0, -turn.sin()), vec3(turn.sin(), 0.0, turn.cos()));
    let (w, h) = picture.dimensions();
    let mut depth = vec![f32::MAX; (w * h) as usize];
    let lift = pose.origin.y as f32;
    let place = |p: Vec3| vec3(foot.0 + p.dot(right) * scale, foot.1 - (p.y + lift) * scale, p.dot(away));
    let sun = (vec3(0.4, 0.8, 0.0) + right * 0.5 - away * 0.4).normalize();
    // The ground as a line under it.
    for x in 0..(12.0 * scale) as i32 {
        let along = x as f32 / scale - 6.0;
        let at = pose.origin + (right * along).as_dvec3();
        let y = foot.1 - floor.height(dvec2(at.x, at.z)) as f32 * scale;
        let x = (foot.0 + along * scale) as i32;
        if (0..w as i32).contains(&x) && (0.0..h as f32).contains(&y) {
            picture.put_pixel(x as u32, y as u32, Rgb([90, 80, 60]));
        }
    }
    for t in skin.indices.chunks(3) {
        let c = [0, 1, 2].map(|i| v[t[i] as usize]);
        let p = c.map(|c| place(c.pos));
        let area = (p[1] - p[0]).truncate().perp_dot((p[2] - p[0]).truncate());
        if area.abs() < 1e-6 {
            continue;
        }
        let lo = p[0].min(p[1]).min(p[2]).floor().max(Vec3::ZERO.with_z(f32::MIN));
        let hi = p[0].max(p[1]).max(p[2]).ceil();
        for y in lo.y as u32..(hi.y.max(0.0) as u32).min(h - 1) + 1 {
            for x in lo.x as u32..(hi.x.max(0.0) as u32).min(w - 1) + 1 {
                let q = vec3(x as f32 + 0.5, y as f32 + 0.5, 0.0);
                let k = [0, 1, 2].map(|i| (p[(i + 1) % 3] - q).truncate().perp_dot((p[(i + 2) % 3] - q).truncate()) / area);
                if k.iter().any(|k| *k < 0.0) {
                    continue;
                }
                let z = k[0] * p[0].z + k[1] * p[1].z + k[2] * p[2].z;
                let at = (y * w + x) as usize;
                if z >= depth[at] {
                    continue;
                }
                depth[at] = z;
                let n = (c[0].normal * k[0] + c[1].normal * k[1] + c[2].normal * k[2]).normalize_or(Vec3::Y);
                let light = 0.35 + 0.25 * n.y + 1.6 * n.dot(sun).max(0.0);
                let color = [0, 1, 2].map(|i| {
                    let a: f32 = (0..3).map(|j| c[j].color[i] * k[j]).sum();
                    ((a * (light + c[0].glow)).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8
                });
                picture.put_pixel(x, y, Rgb(color));
            }
        }
    }
}

fn sketches(out: &Path) {
    let level = |_: DVec2| 0.0;
    let bumpy = |p: DVec2| 0.22 * (p.x * 0.9).sin() + 0.28 * (p.y * 0.55).sin() + 0.12 * (p.y * 1.7 + p.x).sin();
    let paper = |w, h| RgbImage::from_pixel(w, h, Rgb([196, 200, 196]));
    let mut all = paper(1500, 1290);
    for (i, (name, plan)) in PLANS.iter().enumerate() {
        let start = std::time::Instant::now();
        let skin = Skin::new(plan(), 0.09, 1);
        println!("{name}: {} vertices, {} triangles, built in {:.0?}", skin.len(), skin.triangles(), start.elapsed());
        let y = 415.0 + 430.0 * i as f32;
        for (x, turn) in [(300.0, 1.571), (780.0, 0.75), (1130.0, 3.141), (1350.0, 0.0)] {
            sketch(&skin, &standing(&skin.plan), &level, &mut all, (x, y), turn, 42.0);
        }
    }
    all.save(out.join("plans.png")).unwrap();

    let skin = Skin::new(Plan::arch(), 0.105, 1);
    let mut heads = paper(1600, 500);
    let pose = standing(&skin.plan);
    let top = skin.plan.neck.last().unwrap().0;
    for (i, turn) in [-1.571f32, -2.2, -2.7, -3.141].into_iter().enumerate() {
        // Shifted so that the head is in the middle, whichever way it is turned.
        let (x, scale) = (200.0 + 400.0 * i as f32, 260.0);
        let mut one = paper(400, 500);
        sketch(&skin, &pose, &level, &mut one, (200.0 + (top.z + 0.5) * turn.sin() * scale, 250.0 + (top.y - 0.35) * scale), turn, scale);
        image::imageops::replace(&mut heads, &one, x as i64 - 200, 0);
    }
    heads.save(out.join("heads.png")).unwrap();

    let mut strip = paper(1800, 1200);
    let mut walker = Walker::new(&skin.plan, dvec2(0.0, 0.0), 0.0, &bumpy);
    let mut wish = Wish { speed: 1.1, heading: 0.0, head: Head::Carried, look: None };
    let mut slid: f64 = 0.0;
    let mut before: Vec<(usize, DVec3)> = Vec::new();
    let mut v = Vec::new();
    let mut bend = std::time::Duration::ZERO;
    for tick in 0..60 * 26 {
        let seconds = tick as f64 / 60.0;
        if seconds > 14.0 {
            // Someone stands to its left. It stops, looks, and later goes on to the right.
            wish = Wish { speed: 0.0, heading: 0.0, head: Head::Raised, look: Some(walker_side()) };
        }
        if seconds > 20.0 {
            wish = Wish { speed: 1.0, heading: -1.6, head: Head::Carried, look: None };
        }
        walker.step(&wish, &bumpy, 1.0 / 60.0);
        let now: Vec<_> = walker.planted().collect();
        for (l, at) in &now {
            if let Some((_, was)) = before.iter().find(|b| b.0 == *l) {
                slid = slid.max(was.distance(*at));
            }
        }
        before = now;
        // One stride in eight pictures, then the stop and the turn.
        let shown = [8.0, 8.35, 8.7, 9.05, 9.4, 9.75, 10.1, 10.45, 14.8, 16.0, 18.5, 24.5];
        if let Some(i) = shown.iter().position(|s| (s * 60.0) as usize == tick) {
            let pose = walker.pose();
            let start = std::time::Instant::now();
            skin.bend(&pose.bones, &pose.drag, &SHINE, &mut v);
            bend += start.elapsed();
            let turn = if i < 8 { 1.571 } else { 2.5 };
            sketch(&skin, &pose, &bumpy, &mut strip, (225.0 + 450.0 * (i % 4) as f32, 370.0 + 400.0 * (i / 4) as f32), turn, 42.0);
        }
    }
    println!("a foot that is down slid {:.4} m at most, bending the skin takes {:.0?}", slid, bend / 12);
    strip.save(out.join("stride.png")).unwrap();
}

fn walker_side() -> DVec3 {
    dvec3(12.0, 1.7, 18.0)
}

/// Come out of the forest behind the one that drinks, stand still a while, and then come too close. `film` is the part
/// to draw at 24 pictures a second, or there is one every five seconds.
fn meet(out: &Path, gpu: &Gpu, planet: &Arc<Planet>, renderer: &mut Renderer, camera: &Readback, sun: DVec3, film: Option<(f64, f64)>) {
    let landing = planet.site().landing;
    let mut pair = Bowbacks::new(planet.clone(), renderer.forest.placement.clone());
    let high = |dir: DVec3| dir * (PLANET_RADIUS + planet.height(dir, 0.0) + 1.7);
    let look = |dir: DVec3, at: DVec3, time: f64, renderer: &mut Renderer, name: Option<String>, pair: &mut Bowbacks, dt: f64| {
        let eye = high(dir);
        let start = std::time::Instant::now();
        pair.live(gpu, &mut renderer.props, &renderer.forest, eye, high(landing), false, dt);
        let took = start.elapsed();
        if let Some(name) = name {
            let v = View { eye, rotation: View::look_at(eye, at, dir), fov_y: 0.95, sun_dir: sun.as_vec3(), time };
            settle(gpu, renderer, &v);
            camera.draw(gpu, renderer, &v, if film.is_some() { 1 } else { 2 }).save(out.join(format!("{name}.png"))).unwrap();
        }
        took
    };
    let start = std::time::Instant::now();
    let (there, water) = pair.visit(landing).expect("a pair lives near the landing");
    let there = there.normalize();
    println!("found after {:.0?}, {:.0} m from the landing", start.elapsed(), arc(there, landing));
    while renderer.props.list.is_empty() {
        look(there, landing, 105.0, renderer, None, &mut pair, 0.0);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // Out of the trees, not along the shore.
    let away = tangent(-water + 0.45 * water.cross(there), there);
    let from = |metres: f64| walk_over(there, away, metres);
    let mut slow = std::time::Duration::ZERO;
    let mut before = [None; 2];
    let mut gaze = landing;
    for tick in 0..60 * 100 {
        let t = tick as f64 / 60.0;
        // In from 60 m to 22, a long wait, then on to 9.
        let metres = if t < 28.0 { (60.0 - 1.4 * t).max(22.0) } else if t < 50.0 { 22.0 } else { (22.0 - 1.4 * (t - 50.0)).max(9.0) };
        let seen = pair.both().unwrap();
        // The eyes follow the nearer one, a little late.
        let near = seen.iter().map(|s| s.1).min_by(|a, b| a.distance(high(from(metres))).total_cmp(&b.distance(high(from(metres))))).unwrap();
        gaze = if tick == 0 { near } else { gaze.lerp(near, 0.03) };
        let at = gaze;
        let filmed = film.is_some_and(|(from, to)| t >= from && t < to);
        let name = if filmed { (tick == 0 || tick * 24 / 60 != (tick - 1) * 24 / 60).then(|| format!("clip_{:04}", tick * 24 / 60)) } else { (film.is_none() && tick % 300 == 0).then(|| format!("meet_{:02.0}", t)) };
        let took = look(from(metres), at, 105.0 + t, renderer, name, &mut pair, 1.0 / 60.0);
        slow = slow.max(took);
        for (i, (doing, at)) in seen.into_iter().enumerate() {
            if before[i] != Some(doing) {
                println!("at {t:4.1} s, {} {:4.1} m away: {doing:?}", ["first", "second"][i], at.distance(high(from(metres))));
                before[i] = Some(doing);
            }
        }
    }
    println!("the longest it took to move them was {slow:.1?}");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = Path::new(args.first().expect("give an output folder"));
    std::fs::create_dir_all(out).unwrap();
    let mode = args.get(1).map_or("sketch", String::as_str);
    if mode == "sketch" {
        return sketches(out);
    }
    let size = if mode == "far" { (960, 540) } else { (640, 360) };
    let gpu = Gpu::new(&verdance::gpu::instance(), None);
    let planet = Arc::new(Planet::new(1));
    let mut renderer = Renderer::new(&gpu, planet.clone(), size, FORMAT);
    let camera = Readback::new(&gpu, size);
    let site = planet.site();
    let sun = Sun::new(&planet).at(105.0);
    // In the dim hall of `jungle-hall`, looking into the sun.
    let towards = DQuat::from_axis_angle(site.landing, -f64::to_radians(135.0)) * tangent(site.landmark, site.landing);
    let here = walk_over(site.landing, towards, 100.0);
    let map = Map::new(&planet, here, sun);
    let eye = map.out(dvec3(0.0, map.height(dvec2(0.0, 0.0)) + 1.7, 0.0));
    let view = |look: DVec3, time: f64| View { eye, rotation: View::look_at(eye, map.out(look), here), fov_y: 0.8, sun_dir: sun.as_vec3(), time };
    let wanted: Vec<_> = PLANS.iter().filter(|p| args.len() < 3 || args[2..].iter().any(|a| a == p.0)).collect();
    if mode == "light" {
        for (name, plan) in wanted {
            let skin = Skin::new(plan(), 0.09, 1);
            let (mut v, at) = (Vec::new(), dvec2(3.0, 18.0));
            let walker = Walker::new(&skin.plan, at, 1.45, &map);
            let pose = walker.pose();
            skin.bend(&pose.bones, &pose.drag, &SHINE, &mut v);
            let mesh = renderer.props.add(&gpu, &v, &skin.indices);
            renderer.props.list = vec![Prop { rotation: map.turn(), ..Prop::new(mesh, map.out(pose.origin)) }];
            let look = view(dvec3(at.x, pose.origin.y + 3.4, at.y), 105.0);
            settle(&gpu, &mut renderer, &look);
            camera.draw(&gpu, &mut renderer, &look, 4).save(out.join(format!("{name}.png"))).unwrap();
        }
        return;
    }
    if mode == "far" {
        // Far off in the walk of the trip.
        let trip = Trip::through(&planet, &renderer.forest.placement);
        let v = trip.view(144.0);
        settle(&gpu, &mut renderer, &v);
        let mut pair = Bowbacks::new(planet.clone(), renderer.forest.placement.clone());
        let at = pair.against(v.eye, v.sun_dir.as_dvec3()).expect("somewhere to stand");
        println!("{:.0} m off", at.distance(v.eye));
        for i in 0..2 {
            for _ in 0..100 * (1 + 9 * i) {
                pair.live(&gpu, &mut renderer.props, &renderer.forest, v.eye, site.landing * PLANET_RADIUS, false, 0.1);
                std::thread::sleep(std::time::Duration::from_millis(3 * (1 - i)));
            }
            println!("{:?}", pair.both());
            camera.draw(&gpu, &mut renderer, &v, 2).save(out.join(format!("far_{i}.png"))).unwrap();
        }
        return;
    }
    if mode == "face" {
        // Stand before the one that drinks until it looks, then look closer.
        let mut pair = Bowbacks::new(planet.clone(), renderer.forest.placement.clone());
        let (there, water) = pair.visit(site.landing).expect("a pair lives near the landing");
        // From several places, because leaves hang in the way of most.
        for (i, side) in [1.6, 0.7, 0.2, -0.3, -0.8, -1.7].into_iter().enumerate() {
            let there = there.normalize();
            let spot = walk_over(there, tangent(water * 0.6 + water.cross(there) * side, there), 14.0);
            let ground = planet.surface(spot, 0.0);
            let eye = spot * (PLANET_RADIUS + ground.height.max(ground.water) + 1.7);
            for _ in 0..60 {
                pair.live(&gpu, &mut renderer.props, &renderer.forest, eye, site.landing * PLANET_RADIUS, false, 0.1);
            }
            let (doing, head) = pair.both().unwrap()[0];
            println!("{doing:?}, {:.1} m away", head.distance(eye));
            for (name, fov_y) in [("near", 0.95), ("close", 0.25)] {
                let v = View { eye, rotation: View::look_at(eye, head, spot), fov_y, sun_dir: sun.as_vec3(), time: 105.0 };
                settle(&gpu, &mut renderer, &v);
                camera.draw(&gpu, &mut renderer, &v, 4).save(out.join(format!("face_{name}_{i}.png"))).unwrap();
            }
        }
        return;
    }
    if mode == "meet" {
        let time = |i: usize| args.get(i).map(|s| s.parse().expect("seconds"));
        return meet(out, &gpu, &planet, &mut renderer, &camera, sun, time(2).zip(time(3)));
    }
    // It comes in from the right, stops when it has seen someone, looks, and goes on its way.
    let long: f64 = args.get(2).map_or(16.0, |s| s.parse().expect("seconds"));
    let skin = Skin::new(Plan::arch(), 0.11, 1);
    let mut walker = Walker::new(&skin.plan, dvec2(-9.0, 21.0), 1.5, &map);
    let mut v = Vec::new();
    let pose = walker.pose();
    skin.bend(&pose.bones, &pose.drag, &SHINE, &mut v);
    let mesh = renderer.props.add(&gpu, &v, &skin.indices);
    let face = map.out(dvec3(0.0, map.height(DVec2::ZERO) + 1.7, 0.0));
    let look = view(dvec3(1.0, 4.0, 20.0), 105.0);
    settle(&gpu, &mut renderer, &look);
    for frame in 0..(long * 24.0) as usize {
        let seconds = frame as f64 / 24.0;
        let wish = match seconds {
            s if s < 7.0 => Wish { speed: 1.25, heading: 1.5, head: Head::Carried, look: None },
            s if s < 12.5 => Wish { speed: 0.0, heading: 1.5, head: Head::Raised, look: Some(map.onto(face)) },
            _ => Wish { speed: 1.1, heading: 0.9, head: Head::Carried, look: None },
        };
        for _ in 0..5 {
            walker.step(&wish, &map, 1.0 / 120.0);
        }
        let pose = walker.pose();
        skin.bend(&pose.bones, &pose.drag, &SHINE, &mut v);
        renderer.props.reshape(&gpu, mesh, &v);
        renderer.props.list = vec![Prop { rotation: map.turn(), ..Prop::new(mesh, map.out(pose.origin)) }];
        camera.draw(&gpu, &mut renderer, &View { time: 105.0 + seconds, ..look }, 1).save(out.join(format!("clip_{frame:04}.png"))).unwrap();
    }
}
