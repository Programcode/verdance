//! Flies part of the scripted trip in real time without drawing, plants loading alongside, and reports what the ground costs:
//! tiles, triangles, build time, uploads, and how far vertices jump when levels change.
//!
//! cargo run --profile fast --example terrain_descent [FROM] [TO] [TIMES FASTER]
//!
//! MOON=1 flies the moon trip instead. RANGE=1 comes down the same way on the saddle in the snowy range.

use std::sync::Arc;
use std::time::{Duration, Instant};

use verdance::gpu::Gpu;
use verdance::away_trip::AwayTrip;
use verdance::planet::Planet;
use verdance::renderer::Renderer;
use verdance::trip::{Script, Sun, Trip};

/// Frames flown before anything is counted.
const RUN_UP: u32 = 60;

fn main() {
    let number = |n: usize, or: f64| std::env::args().nth(n).map_or(or, |s| s.parse().expect("seconds"));
    let (from, to) = (number(1, 60.0), number(2, 104.0));
    let faster = number(3, 1.0);
    let seconds = to - from;
    let instance = verdance::gpu::instance();
    let gpu = Gpu::new(&instance, None);
    let planet = Arc::new(Planet::new(1));
    let size = (1920, 1080);
    let mut scene = Renderer::new(&gpu, planet.clone(), size, wgpu::TextureFormat::Rgba8UnormSrgb);

    let bodies = Sun::bodies(planet.clone());
    let on_moon = std::env::var_os("MOON").is_some();
    let trip: Box<dyn Script> =
        if on_moon { Box::new(AwayTrip::new(bodies.clone(), verdance::flight::MOON)) } else { Box::new(Trip::through(&planet, &scene.forest.placement)) };
    // The same flight, carried over to the other place to land.
    let range = std::env::var_os("RANGE").is_some().then(|| {
        let (home, pass) = (planet.site().landing, planet.pass().0);
        (glam::DQuat::from_rotation_arc(home, pass), planet.height(pass, 0.0) - planet.height(home, 0.0))
    });
    let view_at = |t: f64| {
        let mut view = trip.view(from + t);
        if let Some((turn, rise)) = range {
            let up = turn * view.eye.normalize();
            let above_sea = view.eye.length() - verdance::planet::PLANET_RADIUS + rise;
            view.eye = up * (verdance::planet::PLANET_RADIUS + above_sea.max(planet.height(up, 0.0) + 1.7));
            view.rotation = turn * view.rotation;
        }
        view
    };
    let first = view_at(0.0);
    let start = Instant::now();
    while !scene.stream(&gpu, &first) {
        std::thread::sleep(Duration::from_millis(1));
    }
    println!("start ready in {:.2?}, {} tiles", start.elapsed(), scene.terrain.stats.tiles_loaded);

    let frame = Duration::from_secs_f64(1.0 / 30.0 / faster);
    let (mut slow, mut worst_update, mut behind, mut most_late, mut coarse, mut widest_gap) = (0, 0.0f32, 0, 0, 0.0f64, 0.0f64);
    let mut before = scene.terrain.ranges().to_vec();
    let start = Instant::now();
    for n in 1..=(seconds * 30.0) as u32 {
        let view = view_at(n as f64 / 30.0);
        scene.stream(&gpu, &view);
        if n <= RUN_UP {
            // From a standstill, everything ahead is ordered at once. The trip never starts like that.
            scene.terrain.stats = Default::default();
        }
        let terrain = &scene.terrain;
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
        coarse = coarse.max(s.coarse_share());
        if s.tiles_late > 0 {
            println!("  short of {} tiles at {:.2}s: {} missing, {} wanted, finest level drawn {}", s.tiles_late, view.time, s.tiles_missing, s.tiles_wanted, s.finest_level);
        }
        if n % 90 == 0 {
            let gap = terrain.widest_gap(&view, size.1);
            widest_gap = widest_gap.max(gap);
            println!(
                "{:5.1}s height {:9.1} m: {} loaded, {} missing ({} late), {} wanted, {} chosen, {} coarse, level {}, update {:.2} ms, {} switches, {:.3} px, gap {gap:.4} px",
                view.time,
                scene.terrain.clearance(view.eye).0,
                s.tiles_loaded, s.tiles_missing, s.tiles_late, s.tiles_wanted, s.tiles_drawn, s.quarters_coarse, s.finest_level, s.update_ms, s.switches, s.switch_pixels
            );
        }
        if let Some(rest) = (frame * n).checked_sub(start.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    let settle = Instant::now();
    let last = view_at(seconds);
    while !scene.stream(&gpu, &last) && settle.elapsed().as_secs() < 15 {
        std::thread::sleep(Duration::from_millis(1));
    }
    println!("sharp {:.2?} after arriving", settle.elapsed());
    println!("widest gap at any tile border {widest_gap:.4} px");
    println!("updates over 4 ms: {slow}, worst {worst_update:.2} ms, frames short of a tile: {behind} of {:.0}, at most {most_late} at once, worst share of ground drawn too coarse: {coarse:.2}", seconds * 30.0 - RUN_UP as f64);
    let terrain = &scene.terrain;
    let body = &bodies.list()[on_moon as usize];
    let spot = if range.is_some() { planet.pass().0 } else { body.landing() };
    if let Some(drawn) = terrain.drawn_height_on(on_moon as usize, spot) {
        println!("drawn ground is {:+.3} m from the real one at the landing spot", drawn - body.height(spot, 0.0));
    }
    println!("{}", serde_json::to_string_pretty(&terrain.stats).unwrap());
}
