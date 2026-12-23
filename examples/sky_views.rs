//! Draws the air from set places and sun heights, to compare changes to the sky.
//! cargo run --profile fast --example sky_views -- OUT [NAME...]

use std::sync::Arc;

use glam::DQuat;
use verdance::gpu::Gpu;
use verdance::planet::{PLANET_RADIUS, Planet, east_north_up};
use verdance::renderer::Renderer;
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
    let mut args = std::env::args().skip(1);
    let out = std::path::PathBuf::from(args.next().expect("give an output folder"));
    let names: Vec<String> = args.collect();
    std::fs::create_dir_all(&out).unwrap();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let gpu = Gpu::new(&instance, None);
    let planet = Arc::new(Planet::new(1));
    let size = (960, 540);
    let mut renderer = Renderer::new(&gpu, planet.clone(), size, wgpu::TextureFormat::Rgba8UnormSrgb);
    for (name, height, sun, azimuth, pitch, fov) in VIEWS {
        if !names.is_empty() && !names.iter().any(|n| n == name) {
            continue;
        }
        let dir = planet.site().landing;
        let (east, north, up) = east_north_up(dir);
        let eye = dir * (PLANET_RADIUS + planet.height(dir, 0.0).max(0.0) + height);
        let (sin, cos) = f64::to_radians(sun).sin_cos();
        let sun_dir = east * cos + up * sin;
        let flat = DQuat::from_axis_angle(up, f64::to_radians(azimuth)) * east;
        let (sin, cos) = f64::to_radians(pitch).sin_cos();
        let ahead = flat * cos + up * sin;
        let above = up * cos - flat * sin;
        let _ = north;
        let view = View {
            eye,
            rotation: View::look_at(eye, eye + ahead * 1e6, above),
            fov_y: f64::to_radians(fov) as f32,
            sun_dir: sun_dir.as_vec3(),
            time: 0.0,
        };
        while !renderer.stream(&gpu, &view) {}
        verdance::capture::render_image(&gpu, &mut renderer, &view, size).save(out.join(format!("{name}.png"))).unwrap();
        println!("{name}");
    }
}
