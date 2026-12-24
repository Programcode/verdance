//! Draws the air from set places and sun heights, to compare changes to the sky.
//! cargo run --profile fast --example sky_views -- OUT [NAME...] [--sun HEIGHT] [--turn DEGREES] [--haze DENSITY,DEPTH] [--samples N]
//!
//! Names are the views below or shots of the trip. `--sun` and `--turn` move the sun of the trip shots.

use std::sync::Arc;

use glam::{DQuat, DVec3};
use verdance::capture::{Readback, settle};
use verdance::clouds::Quality;
use verdance::gpu::Gpu;
use verdance::planet::{PLANET_RADIUS, Planet, east_north_up};
use verdance::renderer::Renderer;
use verdance::trip;
use verdance::view::View;

/// Name, metres above ground, sun height, view azimuth from the sun, view pitch, field of view. Degrees.
const VIEWS: [(&str, f64, f64, f64, f64, f64); 16] = [
    ("noon", 30.0, 60.0, 70.0, 6.0, 60.0),
    ("morning", 30.0, 14.0, 50.0, 6.0, 60.0),
    ("low-sun", 30.0, 5.0, 12.0, 6.0, 60.0),
    ("sunset", 30.0, 0.5, 10.0, 8.0, 60.0),
    ("opposite", 30.0, 3.0, 180.0, 8.0, 60.0),
    ("dusk", 30.0, -5.0, 0.0, 12.0, 60.0),
    ("night", 30.0, -25.0, 0.0, 30.0, 60.0),
    ("ridge", 1_500.0, 12.0, 25.0, -6.0, 50.0),
    ("plane", 11_000.0, 20.0, 40.0, -6.0, 60.0),
    ("edge", 40_000.0, 20.0, 60.0, -8.0, 60.0),
    ("top", 99_000.0, 20.0, 60.0, -12.0, 60.0),
    ("above-top", 101_000.0, 20.0, 60.0, -12.0, 60.0),
    ("limb", 400_000.0, 30.0, 60.0, -19.0, 40.0),
    ("limb-sun", 400_000.0, -17.5, 0.0, -19.0, 30.0),
    ("terminator", 400_000.0, 2.0, 90.0, -30.0, 60.0),
    ("far", 9_000_000.0, 10.0, 90.0, -90.0, 60.0),
];

fn main() {
    let mut out = None;
    let mut names: Vec<String> = Vec::new();
    let (mut sun_height, mut turn, mut haze) = (None, 0.0, None);
    let mut samples = 4;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--sun" => sun_height = Some(args.next().unwrap().parse::<f64>().unwrap()),
            "--samples" => samples = args.next().unwrap().parse().unwrap(),
            "--turn" => turn = args.next().unwrap().parse::<f64>().unwrap(),
            "--haze" => {
                let v: Vec<f32> = args.next().unwrap().split(',').map(|v| v.parse().unwrap()).collect();
                haze = Some((v[0], v[1]));
            }
            _ if out.is_none() => out = Some(std::path::PathBuf::from(a)),
            _ => names.push(a),
        }
    }
    let out = out.expect("give an output folder");
    std::fs::create_dir_all(&out).unwrap();
    if names.is_empty() {
        names = VIEWS.map(|v| v.0.to_string()).to_vec();
    }
    let instance = verdance::gpu::instance();
    let gpu = Gpu::new(&instance, None);
    let planet = Arc::new(Planet::new(1));
    let size = (960, 540);
    let mut renderer = Renderer::new(&gpu, planet.clone(), size, wgpu::TextureFormat::Rgba8UnormSrgb);
    renderer.clouds.set_quality(&gpu, &renderer.targets, Quality::Still);
    let target = Readback::new(&gpu, size);
    if let Some((density, depth)) = haze {
        renderer.globals.haze.density = density;
        renderer.globals.haze.depth = depth;
    }
    for name in names {
        // `moon` looks up at it from the ground, `moon-orbit` from space, `moon-near` from close by.
        let moon = renderer.globals.moon;
        let up = planet.site().landing;
        let from_moon = |eye: DVec3, fov: f64, sun: DVec3| View {
            eye,
            rotation: View::look_at(eye, moon.center, up),
            fov_y: fov.to_radians() as f32,
            sun_dir: sun.normalize().as_vec3(),
            time: 0.0,
        };
        let onward = planet.site().landmark.reject_from(up).normalize();
        let morning = up * 0.26 + onward.cross(up) * 0.955 - onward * 0.13;
        let ground = up * (PLANET_RADIUS + planet.height(up, 0.0) + 2.0);
        let special = match name.as_str() {
            "moon" => Some(from_moon(ground, 12.0, morning)),
            "moon-wide" => Some(from_moon(ground, 50.0, morning)),
            "moon-orbit" => Some(from_moon(up * (PLANET_RADIUS + 400_000.0), 30.0, morning)),
            // Where the painted moon and the real ground trade places.
            "moon-swap" => {
                let home = -moon.center.normalize();
                let side = home.cross(morning).normalize();
                Some(from_moon(moon.center + (home + side * 0.6).normalize() * 8.0 * moon.radius, 50.0, morning))
            }
            "moon-near" => Some(from_moon(moon.center * (1.0 - 3.6 * moon.radius / moon.center.length()), 40.0, morning)),
            _ => None,
        };
        let view = match special {
            Some(view) => view,
            None => match VIEWS.iter().find(|v| v.0 == name) {
            Some(v) => place(&planet, v),
            None => {
                let mut view = trip::shot(&planet, &name).unwrap_or_else(|| panic!("no view called {name}"));
                if let Some(height) = sun_height {
                    let up = planet.site().landing;
                    let sun = view.sun_dir.as_dvec3();
                    let (sin, cos) = f64::to_radians(height).sin_cos();
                    let flat = DQuat::from_axis_angle(up, f64::to_radians(turn)) * sun.reject_from(up).normalize();
                    view.sun_dir = (flat * cos + up * sin).as_vec3();
                }
                view
            }
            },
        };
        settle(&gpu, &mut renderer, &view);
        target.draw(&gpu, &mut renderer, &view, samples).save(out.join(format!("{name}.png"))).unwrap();
        println!("{name}");
    }
}

fn place(planet: &Planet, &(_, height, sun, azimuth, pitch, fov): &(&str, f64, f64, f64, f64, f64)) -> View {
    let dir = planet.site().landing;
    let (east, _, up) = east_north_up(dir);
    let eye = dir * (PLANET_RADIUS + planet.height(dir, 0.0).max(0.0) + height);
    let (sin, cos) = f64::to_radians(sun).sin_cos();
    let sun_dir = (east * cos + up * sin).as_vec3();
    let flat = DQuat::from_axis_angle(up, f64::to_radians(azimuth)) * east;
    let (sin, cos) = f64::to_radians(pitch).sin_cos();
    let ahead = flat * cos + up * sin;
    let above = up * cos - flat * sin;
    let rotation = View::look_at(eye, eye + ahead * 1e6, above);
    View { eye, rotation, fov_y: f64::to_radians(fov) as f32, sun_dir, time: 0.0 }
}
