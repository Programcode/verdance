//! Draws the clouds from set places, to compare changes to them.
//! cargo run --profile fast --example cloud_views -- OUT [NAME | SECONDS]... [--moving low|medium|high] [--size WxH] [--samples N] [--zoom X]
//!
//! A name is a view below, a shot of the trip, `low-sun`, `ship` or `km-2000` for any height, a number is a moment of the trip.
//! `--moving` flies into the picture at 60 frames a second with a setting meant for play,
//! so it shows what blending across frames does, and prints what the clouds cost.

use std::sync::Arc;
use std::time::Instant;

use glam::DVec3;
use verdance::capture::{Readback, settle};
use verdance::clouds::Quality;
use verdance::gpu::Gpu;
use verdance::planet::{PLANET_RADIUS, Planet, east_north_up};
use verdance::renderer::{Probe, Renderer};
use verdance::trip::{self, Trip};
use verdance::view::View;

/// Name, kilometres up, and how far east and north of the landmark in planet radii. Looks straight down.
const VIEWS: [(&str, f64, f64, f64); 7] = [
    ("globe", 9_000.0, 0.0, 0.0),
    ("other-side", 9_000.0, 2.0, -0.6),
    ("country", 2_500.0, 0.1, 0.1),
    ("storm", 1_600.0, -0.17, 0.2),
    // As far as the moon, from three sides.
    ("moon", 40_000.0, 0.3, -0.55),
    ("moon-east", 40_000.0, 2.5, 0.9),
    ("moon-west", 40_000.0, -2.5, 0.2),
];

fn main() {
    let (mut out, mut moving, mut size, mut samples, mut zoom) = (None, None, (960, 540), 2, 1.0);
    let mut wanted: Vec<String> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--moving" => {
                moving = Some(match args.next().as_deref() {
                    Some("low") => Quality::Low,
                    Some("high") => Quality::High,
                    _ => Quality::Medium,
                })
            }
            "--size" => {
                let v = args.next().unwrap();
                let (w, h) = v.split_once('x').unwrap();
                size = (w.parse().unwrap(), h.parse().unwrap());
            }
            "--zoom" => zoom = args.next().unwrap().parse::<f32>().unwrap(),
            "--samples" => samples = args.next().unwrap().parse().unwrap(),
            _ if out.is_none() => out = Some(std::path::PathBuf::from(a)),
            _ => wanted.push(a),
        }
    }
    let out = out.expect("give an output folder");
    std::fs::create_dir_all(&out).unwrap();
    if wanted.is_empty() {
        wanted = VIEWS.map(|v| v.0.to_string()).to_vec();
    }
    let instance = verdance::gpu::instance();
    let gpu = Gpu::new(&instance, None);
    let planet = Arc::new(Planet::new(1));
    let trip = Trip::new(&planet);
    let mut renderer = Renderer::new(&gpu, planet.clone(), size, wgpu::TextureFormat::Rgba8UnormSrgb);
    renderer.clouds.set_quality(&gpu, &renderer.targets, moving.unwrap_or(Quality::Still));
    let target = Readback::new(&gpu, size);
    for name in wanted {
        let start = Instant::now();
        let seconds = name.parse().ok().or_else(|| trip::shot_time(&name));
        let mut view = match VIEWS.iter().find(|v| v.0 == name) {
            Some(v) => above(&planet, v),
            None if name == "low-sun" => low_sun(&planet),
            None if name == "ship" => ship(&planet),
            None if name.starts_with("km-") => above(&planet, &("", name[3..].parse().unwrap(), 0.3, -0.55)),
            None => trip.view(seconds.unwrap_or_else(|| panic!("no view called {name}"))),
        };
        view.fov_y /= zoom;
        settle(&gpu, &mut renderer, &view);
        if moving.is_some() {
            renderer.probe = Some(Probe::default());
            for i in (1..=24).rev() {
                let before = seconds.map_or(view, |s| trip.view(s - i as f64 / 60.0));
                target.draw(&gpu, &mut renderer, &before, 0);
            }
        }
        let picture = target.draw(&gpu, &mut renderer, &view, if moving.is_some() { 0 } else { samples });
        picture.save(out.join(format!("{name}.png"))).unwrap();
        println!("{name} {:.1?}", start.elapsed());
        // The fastest frame is the one other work on the machine disturbed least.
        if let Some(probe) = renderer.probe.take() {
            let times = |part: &str| probe.gpu.iter().filter(|p| p.0 == part).map(|p| p.1).collect::<Vec<_>>();
            let clouds = times("clouds").into_iter().fold(f64::MAX, f64::min);
            // Only some frames redraw a level of the shadow map, so this is the average over all.
            let shade = times("cloud shade");
            let shade = shade.iter().sum::<f64>() / shade.len() as f64;
            println!("{name}: clouds {clouds:.1} ms, cloud shade {shade:.2} ms");
        }
    }
}

/// The lit side of the single cloud on the way down, 9 km off, forty minutes before the landing.
fn low_sun(planet: &Planet) -> View {
    let site = planet.site();
    let (e, n, _) = east_north_up(site.landmark);
    let back = site.landing - site.landmark;
    let along = (e * back.dot(e) + n * back.dot(n)).normalize();
    let across = site.landmark.cross(along);
    // Metres beyond the landing spot and to the side of the way down.
    let at = |beyond: f64, side: f64, up: f64| {
        let off = along * (back.length() * PLANET_RADIUS + beyond) + across * side;
        (site.landmark + off / PLANET_RADIUS).normalize() * (PLANET_RADIUS + up)
    };
    let (eye, cloud) = (at(8_000.0, -7_500.0, 3_500.0), at(17_000.0, -7_500.0, 3_500.0));
    let time = trip::shot_time("landing").unwrap() - 2_400.0;
    let sun_dir = trip::Sun::new(planet).at(time).as_vec3();
    View { eye, rotation: View::look_at(eye, cloud, eye.normalize()), fov_y: 0.8, sun_dir, time }
}

/// From where the great ship hangs, 750 km up, across the landmark's coast to the horizon.
fn ship(planet: &Planet) -> View {
    let (e, n, landmark) = east_north_up(planet.site().landmark);
    let up = (landmark + e * 0.09 - n * 0.07).normalize();
    let eye = up * (PLANET_RADIUS + 750_000.0);
    let target = (landmark - e * 0.12 + n * 0.1).normalize() * PLANET_RADIUS;
    let sun_dir = (up * 0.6 + e * 0.8).normalize().as_vec3();
    View { eye, rotation: View::look_at(eye, target, up), fov_y: 0.87, sun_dir, time: 0.0 }
}

fn above(planet: &Planet, &(_, up, east, north): &(&str, f64, f64, f64)) -> View {
    let (e, n, landmark) = east_north_up(planet.site().landmark);
    let dir = (landmark + e * east + n * north).normalize();
    let eye = dir * (PLANET_RADIUS + up * 1000.0);
    let sun_dir = (dir + e * 0.8 + n * 0.2).normalize().as_vec3();
    View { eye, rotation: View::look_at(eye, DVec3::ZERO, n), fov_y: 0.8, sun_dir, time: 0.0 }
}
