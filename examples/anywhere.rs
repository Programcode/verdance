//! Land at spots spread over the whole planet, none of them near a place that was made for landing, and see what is there.
//!
//! cargo run --profile fast --example anywhere -- OUT [FIRST LAST] [--orbit]
//!
//! For each spot a picture from 2 km up and one from the ground at eye height, and with `--orbit` one from 120 km. The same
//! spots every time. The sun stands where it does at the hour of that spot's day when it is closest to 30 degrees up.

use std::sync::Arc;

use glam::{DQuat, DVec3};
use verdance::capture::{FORMAT, Readback, settle};
use verdance::flight::{arc, tangent, walk_over};
use verdance::gpu::Gpu;
use verdance::planet::{PLANET_RADIUS, Planet, east_north_up};
use verdance::renderer::Renderer;
use verdance::trip::Sun;
use verdance::view::View;

const SPOTS: usize = 12;

/// Evenly over the sphere, turned by a fixed amount, then the first dry land near each point.
fn spots(planet: &Planet) -> Vec<DVec3> {
    let site = planet.site();
    let known = [site.landmark, planet.range(), planet.meadow(), planet.beach().0];
    let turn = DQuat::from_euler(glam::EulerRot::XYZ, 1.234, 0.567, 2.345);
    let point = |i: usize| {
        let y = 1.0 - (2.0 * i as f64 + 1.0) / 40.0;
        let (s, c) = (i as f64 * 2.399_963).sin_cos();
        turn * DVec3::new((1.0 - y * y).sqrt() * c, y, (1.0 - y * y).sqrt() * s)
    };
    let all: Vec<DVec3> = (0..40)
        .map(point)
        .filter(|d| planet.height(*d, 1_000.0) > 15.0 && known.iter().all(|k| arc(*d, *k) > 700_000.0))
        .map(|d| landing(planet, d))
        .collect();
    (0..SPOTS).map(|i| all[i * all.len() / SPOTS]).collect()
}

/// The flattest dry ground within 2 km, as the lander picks it.
fn landing(planet: &Planet, goal: DVec3) -> DVec3 {
    let (east, north, _) = east_north_up(goal);
    let score = |d: DVec3, far: f64| {
        let s = planet.surface(d, 0.0);
        let h = |v: DVec3| planet.height(walk_over(d, v, 6.0), 0.0);
        let slope = f64::hypot(h(east) - h(-east), h(north) - h(-north)) / 12.0;
        60.0 * (1.0 - 1.0 / (1.0 + slope * slope).sqrt()) + s.forest as f64 + far / 3_000.0 + if s.water > s.height - 0.5 { 1e3 } else { 0.0 }
    };
    let tries = (0..240).map(|i| (12.0 * i as f64, i as f64 * 2.399_963)).map(|(far, a)| (walk_over(goal, east * a.cos() + north * a.sin(), far), far));
    tries.map(|(d, far)| (score(d, far), d)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = std::path::PathBuf::from(args.first().expect("give an output folder"));
    let number = |i: usize| args.get(i).and_then(|a| a.parse::<usize>().ok());
    let (first, last) = (number(1).unwrap_or(0), number(2).unwrap_or(SPOTS));
    std::fs::create_dir_all(&out).unwrap();
    let size = (960, 540);
    let gpu = Gpu::new(&verdance::gpu::instance(), None);
    let planet = Arc::new(Planet::new(1));
    let mut renderer = Renderer::new(&gpu, planet.clone(), size, FORMAT);
    let camera = Readback::new(&gpu, size);
    let clock = Sun::new(&planet);
    for (i, spot) in spots(&planet).into_iter().enumerate().take(last).skip(first) {
        let up = |s: &DVec3| (s.dot(spot).asin() - 0.52).abs();
        let sun = (0..96).map(|k| clock.at(k as f64 * 900.0)).min_by(|a, b| up(a).total_cmp(&up(b))).unwrap();
        // Towards the highest ground in sight that the sun is not behind.
        let here = planet.height(spot, 0.0);
        let rise = |way: DVec3| (2..60).map(|k| k as f64 * 200.0).map(|r| (planet.height(walk_over(spot, way, r), 100.0) - here) / r).fold(0.0, f64::max);
        let ways = (0..24).map(|k| DQuat::from_axis_angle(spot, k as f64 * std::f64::consts::TAU / 24.0) * tangent(DVec3::Y, spot));
        let ahead = ways.map(|w| (rise(w) - 0.10 * w.dot(tangent(sun, spot)), w)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
        let point = |metres: f64, high: f64| walk_over(spot, ahead, metres) * (PLANET_RADIUS + here + high);
        let mut views = vec![("ground", point(0.0, 1.7), point(300.0, 14.0)), ("air", point(-5_500.0, 2_000.0), point(1_500.0, 0.0))];
        if args.iter().any(|a| a == "--orbit") {
            views.push(("orbit", point(-90_000.0, 120_000.0), point(0.0, 0.0)));
        }
        for (name, eye, target) in views {
            let view = View { eye, rotation: View::look_at(eye, target, eye.normalize()), fov_y: 0.95, sun_dir: sun.as_vec3(), time: 105.0 };
            let loaded = settle(&gpu, &mut renderer, &view);
            camera.draw(&gpu, &mut renderer, &view, 2).save(out.join(format!("spot-{i:02}-{name}.png"))).unwrap();
            if !loaded {
                println!("spot {i} {name}: NOT LOADED");
            }
        }
        // How much the land rises and falls around here, at three sizes.
        let range = |reach: f64| {
            let (east, north, _) = east_north_up(spot);
            let all: Vec<f64> = (0..200).map(|k| (reach * (k as f64 / 200.0).sqrt(), k as f64 * 2.399_963)).map(|(r, a)| planet.height(walk_over(spot, east * a.cos() + north * a.sin(), r), 30.0)).collect();
            all.iter().fold(f64::MIN, |a, b| a.max(*b)) - all.iter().fold(f64::MAX, |a, b| a.min(*b))
        };
        let s = planet.surface(spot, 0.0);
        println!(
            "spot {i}: lat {:.0}, {:.0} km from the horn, height {here:.0}, relief {:.0} m in 1 km, {:.0} in 5, {:.0} in 20, forest {:.2}, damp {:.2}, rock {:.2}, sand {:.2}, snow {:.2}, sun {:.0} degrees up",
            spot.y.asin().to_degrees(), arc(spot, planet.site().landmark) / 1000.0, range(1_000.0), range(5_000.0), range(20_000.0), s.forest, s.moisture, s.rock, s.sand, s.snow, sun.dot(spot).asin().to_degrees()
        );
    }
}
