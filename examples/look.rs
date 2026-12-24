//! Pictures from anywhere near the landing spot:
//! cargo run --profile fast --example look -- DIR 1280x720 NAME=AHEAD,RIGHT,HEIGHT,YAW,PITCH ...
//!
//! Metres ahead (towards the summit) and right of the landing, and above the ground there. Degrees
//! right of the summit, and up. BARE=1 leaves the plants out, which is much quicker. MOON=1 stands on the
//! moon instead, where ahead is towards the planet, and EMBER=1 by the lake of fire. ROCK=1 then walks up to the nearest large boulder.

use std::sync::Arc;

use glam::DVec3;
use verdance::body::Ground;
use verdance::capture::{Readback, settle};
use verdance::flight::{tangent, walk_over};
use verdance::gpu::Gpu;
use verdance::planet::Planet;
use verdance::renderer::Renderer;
use verdance::trip::{self, Sun, Trip};
use verdance::view::View;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (folder, size, spots) = (&args[0], args[1].split_once('x').expect("WIDTHxHEIGHT"), &args[2..]);
    let size = (size.0.parse().unwrap(), size.1.parse().unwrap());
    let gpu = Gpu::new(&verdance::gpu::instance(), None);
    let planet = Arc::new(Planet::new(1));
    let mut renderer = Renderer::new(&gpu, planet.clone(), size, wgpu::TextureFormat::Rgba8UnormSrgb);
    renderer.bare = std::env::var_os("BARE").is_some();
    let readback = Readback::new(&gpu, size);
    let time = trip::shot_time("landing").unwrap();
    let sun_dir = Trip::new(&planet).view(time).sun_dir;
    let bodies = Sun::bodies(planet.clone());
    let on = |name| std::env::var_os(name).is_some();
    let body: &dyn Ground = if on("MOON") { &*bodies.moon } else if on("EMBER") { &*bodies.ember } else { &*bodies.planet };
    let toward = body.facing().normalize();
    for spot in spots {
        let (name, numbers) = spot.split_once('=').expect("NAME=AHEAD,RIGHT,HEIGHT,YAW,PITCH");
        let n: Vec<f64> = numbers.split(',').map(|v| v.parse().expect("a number")).collect();
        let ahead = tangent(toward, body.landing());
        // `walk_over` turns by metres on the planet.
        let turn = verdance::planet::PLANET_RADIUS / body.radius();
        let dir = walk_over(body.landing(), ahead, n[0] * turn);
        let dir = walk_over(dir, tangent(toward, dir).cross(dir), n[1] * turn);
        let s = body.surface(dir, 0.0);
        let eye = body.center() + dir * (body.radius() + s.height.max(s.water) + n[2]);
        let forward = tangent(toward, dir);
        let (yaw, pitch) = (n[3].to_radians(), n[4].to_radians());
        let level = forward * yaw.cos() + forward.cross(dir) * yaw.sin();
        let look = level * pitch.cos() + dir * pitch.sin();
        let view = View { eye, rotation: View::look_at(eye, eye + look * 100.0, dir), fov_y: 0.95, sun_dir, time };
        let mut view = view;
        if std::env::var_os("ROCK").is_some() {
            settle(&gpu, &mut renderer, &view);
            let far = |at: &DVec3| at.distance(view.eye);
            let rocks = renderer.terrain.rocks.near(view.eye, 200.0, 1.4).map(|(at, _)| at);
            let rock = rocks.min_by(|a, b| far(a).total_cmp(&far(b))).expect("a boulder nearby");
            // Four steps away, with the sun from the side.
            let side = tangent(body.up(rock) + sun_dir.as_dvec3(), body.up(rock)).cross(body.up(rock));
            let dir = body.up(rock + side * 5.0);
            view.eye = body.center() + dir * (body.radius() + body.height(dir, 0.0) + n[2]);
            view.rotation = View::look_at(view.eye, rock, dir);
        }
        let start = std::time::Instant::now();
        settle(&gpu, &mut renderer, &view);
        let t = &renderer.terrain.stats;
        println!("{name}: {} tiles wanted, {} missing, {} built at {:.1} ms", t.tiles_wanted, t.tiles_missing, t.tiles_built, t.build_ms_mean);
        let loaded = start.elapsed();
        readback.draw(&gpu, &mut renderer, &view, 4).save(format!("{folder}/{name}.png")).unwrap();
        println!(
            "{name}: loaded in {loaded:.1?}, drawn in {:.1?}, ground {:.1} m, water {:.1}, bank {:.1}, rock {:.2}, forest {:.2}, moisture {:.2}, sand {:.2}",
            start.elapsed() - loaded, s.height, s.water.max(-999.0), s.bank, s.rock, s.forest, s.moisture, s.sand
        );
    }
}
