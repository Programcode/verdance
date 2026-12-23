//! Look at the forest from fixed places around the landing spot.
//!
//! cargo run --profile fast --example forest -- OUT [NAME ...] [--size 1280x720] [--census]

use std::sync::Arc;

use verdance::capture::{Readback, FORMAT};
use verdance::gpu::Gpu;
use verdance::planet::{PLANET_RADIUS, Planet, east_north_up};
use verdance::renderer::Renderer;
use verdance::view::View;

/// Name, metres towards the ridge, metres to its right, metres above ground, degrees turned from
/// the ridge, degrees up.
const PLACES: &[(&str, f64, f64, f64, f64, f64)] = &[
    ("clearing", 0.0, 0.0, 1.7, 0.0, 4.0),
    ("edge", -4.0, 8.0, 1.7, 75.0, 8.0),
    ("floor", -70.0, 62.0, 1.7, 40.0, 3.0),
    ("up", -70.0, 62.0, 1.7, -30.0, 52.0),
    ("shrubs", -72.0, 60.0, 0.9, 110.0, -12.0),
    ("canopy", -250.0, 60.0, 62.0, 0.0, -6.0),
    ("low", -600.0, 0.0, 220.0, 0.0, -16.0),
    ("mid", -2200.0, 0.0, 1100.0, 0.0, -22.0),
    ("handover", -4000.0, 0.0, 3200.0, 0.0, -24.0),
    ("high", -6000.0, 0.0, 9500.0, 0.0, -48.0),
];

fn main() {
    let mut args = std::env::args().skip(1);
    let out = std::path::PathBuf::from(args.next().expect("give an output folder"));
    let mut size = (1280, 720);
    let mut names = Vec::new();
    let mut census = false;
    while let Some(a) = args.next() {
        if a == "--size" {
            let v = args.next().unwrap();
            let (w, h) = v.split_once('x').unwrap();
            size = (w.parse().unwrap(), h.parse().unwrap());
        } else if a == "--census" {
            census = true;
        } else {
            names.push(a);
        }
    }
    std::fs::create_dir_all(&out).unwrap();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let gpu = Gpu::new(&instance, None);
    let planet = Arc::new(Planet::new(1));
    let start = std::time::Instant::now();
    let mut renderer = Renderer::new(&gpu, planet.clone(), size, FORMAT);
    println!("ready in {:.1?}", start.elapsed());
    if census {
        renderer.forest.census(planet.site().landing);
    }
    let camera = Readback::new(&gpu, size);
    let mut all = Vec::new();
    for (name, ahead, aside, above, turn, tilt) in PLACES {
        if !names.is_empty() && !names.iter().any(|n| n == name) {
            continue;
        }
        let site = planet.site();
        let (_, _, up) = east_north_up(site.landing);
        let to = site.landmark - site.landing;
        let ahead_dir = (to - up * to.dot(up)).normalize();
        let right = ahead_dir.cross(up);
        let dir = (up * PLANET_RADIUS + ahead_dir * *ahead + right * *aside).normalize();
        let eye = dir * (PLANET_RADIUS + planet.height(dir, 0.0).max(0.0) + above);
        let (s, c) = turn.to_radians().sin_cos();
        let (ts, tc) = tilt.to_radians().sin_cos();
        let look = (ahead_dir * c + right * s) * tc + up * ts;
        let sun_dir = (up * 0.62 + right * 0.7 + ahead_dir * 0.35).normalize().as_vec3();
        let view = View { eye, rotation: View::look_at(eye, eye + look, dir), fov_y: 0.9, sun_dir, time: 20.0 };
        let start = std::time::Instant::now();
        while !renderer.stream(&gpu, &view) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let loaded = start.elapsed();
        let image = camera.draw(&gpu, &mut renderer, &view, 8);
        image.save(out.join(format!("{name}.png"))).unwrap();
        let stats = renderer.forest.stats(&gpu);
        println!(
            "{name}: loaded in {loaded:.1?}, drawn in {:.1?}. {} plants loaded, {} drawn, {} impostors, {:.2} M triangles, {:.0} MB",
            start.elapsed() - loaded,
            stats.plants_loaded,
            stats.plants_drawn,
            stats.impostors_drawn,
            stats.triangles as f64 / 1e6,
            stats.megabytes,
        );
        all.push((name, stats));
    }
    std::fs::write(out.join("forest.json"), serde_json::to_string_pretty(&all).unwrap()).unwrap();
}
