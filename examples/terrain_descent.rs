//! Falls from orbit to the landing spot at 30 frames a second without drawing, and reports what the
//! ground costs: tiles, triangles, build time, uploads, and how far vertices jump when levels change.
//!
//! cargo run --profile fast --example terrain_descent [SECONDS]

use std::sync::Arc;
use std::time::{Duration, Instant};

use verdance::gpu::Gpu;
use verdance::planet::{PLANET_RADIUS, Planet, east_north_up};
use verdance::terrain::Terrain;
use verdance::view::View;

fn main() {
    let seconds: f64 = std::env::args().nth(1).map_or(45.0, |s| s.parse().expect("seconds"));
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let gpu = Gpu::new(&instance, None);
    let planet = Arc::new(Planet::new(1));
    let globals = verdance::renderer::Globals::new(&gpu, &planet);
    let targets = verdance::renderer::Targets::new(&gpu, (64, 64));
    let clouds = verdance::clouds::Clouds::new(&gpu, &globals, &targets, planet.site());
    let shadow = verdance::shadow::Shadow::new(&gpu, &verdance::quality::Quality::chosen(&gpu), &clouds.shade);
    let mut terrain = Terrain::new(&gpu, &globals, &shadow, planet.clone());

    let site = *planet.site();
    let (east, north, up) = east_north_up(site.landing);
    let ground = planet.height(site.landing, 0.0).max(0.0);
    let view_at = |t: f64| {
        // Height falls by the same share every second, sliding in from the south.
        let s = (t / seconds).min(1.0);
        let height = 400_000.0 * (1.7f64 / 400_000.0).powf(s);
        let dir = (up * PLANET_RADIUS - north * height * 1.5 + east * height * 0.3).normalize();
        let floor = planet.height(dir, height * 0.02).max(ground * (1.0 - s).min(1.0)).max(0.0);
        let eye = dir * (PLANET_RADIUS + floor + height);
        let target = site.landmark * (PLANET_RADIUS + 1_500.0);
        View { eye, rotation: View::look_at(eye, target, dir), fov_y: 0.9, sun_dir: up.as_vec3(), time: t }
    };
    let size = (1920, 1080);
    let first = view_at(0.0);
    let start = Instant::now();
    while !terrain.update(&gpu, &first, size) {
        std::thread::sleep(Duration::from_millis(1));
    }
    println!("orbit ready in {:.2?}, {} tiles", start.elapsed(), terrain.stats.tiles_loaded);

    let frame = Duration::from_secs_f64(1.0 / 30.0);
    let (mut slow, mut worst_update, mut behind, mut widest_gap) = (0, 0.0f32, 0, 0.0f64);
    let mut before = terrain.ranges().to_vec();
    let start = Instant::now();
    for n in 1..=(seconds * 30.0) as u32 {
        let view = view_at(n as f64 / 30.0);
        terrain.update(&gpu, &view, size);
        gpu.queue.submit([]);
        gpu.device.poll(wgpu::PollType::Poll).unwrap();
        let s = &terrain.stats;
        worst_update = worst_update.max(s.update_ms);
        if s.switch_pixels > 0.3 {
            let l = s.switch_level as usize;
            let r = terrain.ranges();
            println!(
                "  jump of {:.2} px at {:.2}s, level {l}: range {:.1} -> {:.1} m, parent's {:.1} -> {:.1} m, {} missing",
                s.switch_pixels, view.time, before[l], r[l], before[l - 1], r[l - 1], s.tiles_missing
            );
        }
        before = terrain.ranges().to_vec();
        let s = &terrain.stats;
        slow += (s.update_ms > 4.0) as u32;
        behind += (s.tiles_missing > 0) as u32;
        if n % 90 == 0 {
            let gap = terrain.widest_gap(&view, size.1);
            widest_gap = widest_gap.max(gap);
            println!(
                "{:5.1}s height {:9.1} m: {} loaded, {} missing, {} wanted, {} chosen, level {}, update {:.2} ms, {} switches, {:.3} px, gap {gap:.4} px",
                view.time,
                view.eye.length() - PLANET_RADIUS,
                s.tiles_loaded, s.tiles_missing, s.tiles_wanted, s.tiles_drawn, s.finest_level, s.update_ms, s.switches, s.switch_pixels
            );
        }
        if let Some(rest) = (frame * n).checked_sub(start.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    let settle = Instant::now();
    let last = view_at(seconds);
    while !terrain.update(&gpu, &last, size) && settle.elapsed().as_secs() < 15 {
        std::thread::sleep(Duration::from_millis(1));
    }
    println!("sharp {:.2?} after arriving", settle.elapsed());
    println!("widest gap at any tile border {widest_gap:.4} px");
    println!("updates over 4 ms: {slow}, worst {worst_update:.2} ms, frames with tiles on order: {behind}");
    let drawn = terrain.drawn_height(site.landing).unwrap();
    println!("drawn ground is {:+.3} m from the planet's at the landing spot", drawn - planet.height(site.landing, 0.0));
    println!("{}", serde_json::to_string_pretty(&terrain.stats).unwrap());
}
