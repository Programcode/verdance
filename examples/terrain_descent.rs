//! Flies part of the scripted trip in real time without drawing, and reports what the ground costs:
//! tiles, triangles, build time, uploads, and how far vertices jump when levels change.
//!
//! cargo run --profile fast --example terrain_descent [FROM] [TO]

use std::sync::Arc;
use std::time::{Duration, Instant};

use verdance::gpu::Gpu;
use verdance::planet::{PLANET_RADIUS, Planet};
use verdance::terrain::Terrain;
use verdance::trip::Trip;

fn main() {
    let number = |n: usize, or: f64| std::env::args().nth(n).map_or(or, |s| s.parse().expect("seconds"));
    let (from, to) = (number(1, 60.0), number(2, 104.0));
    let seconds = to - from;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let gpu = Gpu::new(&instance, None);
    let planet = Arc::new(Planet::new(1));
    let globals = verdance::renderer::Globals::new(&gpu, &planet);
    let targets = verdance::renderer::Targets::new(&gpu, (64, 64));
    let clouds = verdance::clouds::Clouds::new(&gpu, &globals, &targets, planet.site());
    let shadow = verdance::shadow::Shadow::new(&gpu, &verdance::quality::Quality::chosen(&gpu), &clouds.shade);
    let mut terrain = Terrain::new(&gpu, &globals, &shadow, planet.clone());

    let site = *planet.site();
    let trip = Trip::new(&planet);
    let view_at = |t: f64| trip.view(from + t);
    let size = (1920, 1080);
    let first = view_at(0.0);
    let start = Instant::now();
    while !terrain.update(&gpu, &first, size) {
        std::thread::sleep(Duration::from_millis(1));
    }
    println!("start ready in {:.2?}, {} tiles", start.elapsed(), terrain.stats.tiles_loaded);
    // The rest is about the flight, not about loading the first view.
    terrain.stats = Default::default();

    let frame = Duration::from_secs_f64(1.0 / 30.0);
    let (mut slow, mut worst_update, mut behind, mut most_late, mut widest_gap) = (0, 0.0f32, 0, 0, 0.0f64);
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
        behind += (s.tiles_late > 0) as u32;
        most_late = most_late.max(s.tiles_late);
        if n % 90 == 0 {
            let gap = terrain.widest_gap(&view, size.1);
            widest_gap = widest_gap.max(gap);
            println!(
                "{:5.1}s height {:9.1} m: {} loaded, {} missing ({} late), {} wanted, {} chosen, level {}, update {:.2} ms, {} switches, {:.3} px, gap {gap:.4} px",
                view.time,
                view.eye.length() - PLANET_RADIUS,
                s.tiles_loaded, s.tiles_missing, s.tiles_late, s.tiles_wanted, s.tiles_drawn, s.finest_level, s.update_ms, s.switches, s.switch_pixels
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
    println!("updates over 4 ms: {slow}, worst {worst_update:.2} ms, frames short of a tile: {behind} of {:.0}, at most {most_late} at once", seconds * 30.0);
    let drawn = terrain.drawn_height(site.landing).unwrap();
    println!("drawn ground is {:+.3} m from the planet's at the landing spot", drawn - planet.height(site.landing, 0.0));
    println!("{}", serde_json::to_string_pretty(&terrain.stats).unwrap());
}
