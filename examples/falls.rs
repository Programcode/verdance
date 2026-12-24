//! Temporary: fly down from orbit to each place made for landing, with the real controls' flight and streaming on the clock.
use std::fmt::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};
use glam::DVec3;
use verdance::capture::{FORMAT, Readback, settle};
use verdance::flight::{Aim, Player, World, surface_point, tangent, walk_over};
use verdance::gpu::Gpu;
use verdance::input::Controls;
use verdance::planet::Planet;
use verdance::renderer::{Probe, Renderer};
use verdance::trip::Sun;
use verdance::view::View;
const DT: f64 = 1.0 / 60.0;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (out, runs, dry) = (&args[0], args[1].parse::<usize>().unwrap(), args.len() > 2);
    let planet = Arc::new(Planet::new(1));
    let bodies = Sun::bodies(planet.clone());
    let site = *planet.site();
    let sun = Sun::new(&planet).at(105.0).as_vec3();
    let mut falls = Vec::new();
    for (name, land, look) in [("home", site.landing, site.landmark), ("lake", planet.haven().0, planet.haven().1), ("beach", planet.beach().0, planet.beach().1)] {
        let height = Player::in_orbit(&planet).eye().position.length();
        let start = walk_over(land, -tangent(look, land), 620_000.0) * height;
        let goal = surface_point(&planet, look);
        let mut p = Player::flying(&bodies, start, (goal - start).normalize());
        p.set_course(&bodies, Aim::Place(goal));
        let mut track: Vec<(View, (DVec3, glam::DQuat), f64)> = Vec::new();
        let mut rest = 0;
        while rest < 240 && track.len() < 60 * 300 {
            p.step(&World::of(&bodies), &Controls::default(), DT);
            let eye = p.eye();
            let up = eye.position.normalize();
            track.push((View { eye: eye.position, rotation: eye.rotation, fov_y: eye.fov_y as f32, sun_dir: sun, time: 105.0 + track.len() as f64 * DT }, p.lander(), eye.position.length() - verdance::planet::PLANET_RADIUS - planet.height(up, 0.0).max(0.0)));
            rest += p.parked() as usize;
        }
        println!("{name}: {:.0} s, parked {}, {:.1} km from the place", track.len() as f64 * DT, p.parked(), verdance::flight::arc(p.eye().position.normalize(), land) / 1e3);
        falls.push((name, track));
    }
    if dry { return; }
    let gpu = Gpu::new(&verdance::gpu::instance(), None);
    let mut renderer = Renderer::new(&gpu, planet, (1280, 800), FORMAT);
    let target = Readback::new(&gpu, (1280, 800));
    let output = target.view();
    let wait = |s| gpu.device.poll(wgpu::PollType::Wait { submission_index: s, timeout: None }).unwrap();
    let mut lines = String::from("fall,run,at,above,ms,busy,ground_bytes,tiles,switches,late,plants,parts\n");
    for run in 0..runs {
        for (name, track) in &falls {
            settle(&gpu, &mut renderer, &track[0].0);
            renderer.post.cut = true;
            let (mut before, mut all) = (None, Vec::new());
            for (i, (view, lander, above)) in track.iter().enumerate() {
                let mut probe = Probe::default();
                probe.whole = true;
                renderer.probe = Some(probe);
                renderer.lander.pose = Some(*lander);
                let start = Instant::now();
                let sent = renderer.render(&gpu, view, &output);
                let busy = start.elapsed().as_secs_f64() * 1e3;
                if let Some(b) = before.replace(sent) { wait(Some(b)); }
                let ms = start.elapsed().as_secs_f64() * 1e3;
                let mut parts: Vec<_> = renderer.probe.take().unwrap().cpu;
                parts.sort_by(|a, b| b.1.total_cmp(&a.1));
                let parts: Vec<_> = parts.iter().take(4).map(|p| format!("{} {:.1}", p.0, p.1)).collect();
                let g = &renderer.terrain.stats;
                let at = i as f64 * DT;
                let line = format!("{name},{run},{at:.3},{above:.0},{ms:.2},{busy:.2},{},{},{},{},{},{}", g.upload_bytes, g.tiles_drawn, g.switches, g.tiles_late, renderer.forest.loaded().0, parts.join(" | "));
                writeln!(lines, "{line}").unwrap();
                all.push((ms, line));
                std::thread::sleep(Duration::from_secs_f64(DT).saturating_sub(start.elapsed()));
            }
            all.sort_by(|a, b| b.0.total_cmp(&a.0));
            println!("{name} {run}: typical {:.1}, slowest 1% {:.1}, over 33 ms {}, over 50 {}", all[all.len() / 2].0, all[all.len() / 100].0, all.iter().filter(|a| a.0 > 33.0).count(), all.iter().filter(|a| a.0 > 50.0).count());
            for a in all.iter().take(8) { println!("   {}", a.1); }
        }
    }
    std::fs::write(out, lines).unwrap();
}
