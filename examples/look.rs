//! Pictures from anywhere near the landing spot:
//! cargo run --profile fast --example look -- DIR 1280x720 NAME=AHEAD,RIGHT,HEIGHT,YAW,PITCH ...
//!
//! Metres ahead (towards the summit) and right of the landing, and above the ground there. Degrees
//! right of the summit, and up. BARE=1 leaves the plants out, which is much quicker.

use std::sync::Arc;

use verdance::capture::{Readback, settle};
use verdance::flight::{tangent, walk_over};
use verdance::gpu::Gpu;
use verdance::planet::{PLANET_RADIUS, Planet};
use verdance::renderer::Renderer;
use verdance::trip::{self, Trip};
use verdance::view::View;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (folder, size, spots) = (&args[0], args[1].split_once('x').expect("WIDTHxHEIGHT"), &args[2..]);
    let size = (size.0.parse().unwrap(), size.1.parse().unwrap());
    let gpu = Gpu::new(&wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle()), None);
    let planet = Arc::new(Planet::new(1));
    let mut renderer = Renderer::new(&gpu, planet.clone(), size, wgpu::TextureFormat::Rgba8UnormSrgb);
    renderer.bare = std::env::var_os("BARE").is_some();
    let readback = Readback::new(&gpu, size);
    let site = *planet.site();
    let time = trip::shot_time("landing").unwrap();
    let sun_dir = Trip::new(&planet).view(time).sun_dir;
    for spot in spots {
        let (name, numbers) = spot.split_once('=').expect("NAME=AHEAD,RIGHT,HEIGHT,YAW,PITCH");
        let n: Vec<f64> = numbers.split(',').map(|v| v.parse().expect("a number")).collect();
        let ahead = tangent(site.landmark, site.landing);
        let dir = walk_over(site.landing, ahead, n[0]);
        let dir = walk_over(dir, tangent(site.landmark, dir).cross(dir), n[1]);
        let s = planet.surface(dir, 0.0);
        let eye = dir * (PLANET_RADIUS + s.height.max(s.water) + n[2]);
        let forward = tangent(site.landmark, dir);
        let (yaw, pitch) = (n[3].to_radians(), n[4].to_radians());
        let level = forward * yaw.cos() + forward.cross(dir) * yaw.sin();
        let look = level * pitch.cos() + dir * pitch.sin();
        let view = View { eye, rotation: View::look_at(eye, eye + look * 100.0, dir), fov_y: 0.95, sun_dir, time };
        let start = std::time::Instant::now();
        settle(&gpu, &mut renderer, &view);
        let loaded = start.elapsed();
        readback.draw(&gpu, &mut renderer, &view, 4).save(format!("{folder}/{name}.png")).unwrap();
        println!(
            "{name}: loaded in {loaded:.1?}, drawn in {:.1?}, ground {:.1} m, water {:.1}, bank {:.1}, rock {:.2}, forest {:.2}, moisture {:.2}, sand {:.2}",
            start.elapsed() - loaded, s.height, s.water.max(-999.0), s.bank, s.rock, s.forest, s.moisture, s.sand
        );
    }
}
