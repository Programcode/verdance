//! Temporary: what the first real frames spend their time on.
use std::sync::Arc;
use std::time::Instant;
use verdance::capture::{FORMAT, Readback, settle};
use verdance::flight::Player;
use verdance::gpu::Gpu;
use verdance::planet::Planet;
use verdance::renderer::{Probe, Renderer};
use verdance::trip::Sun;
use verdance::view::View;

fn main() {
    let split = std::env::args().nth(1).is_some_and(|a| a == "split");
    let gpu = Gpu::new(&verdance::gpu::instance(), None);
    let size = (1024, 656);
    let wait = || { let t = Instant::now(); gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap(); t.elapsed().as_secs_f64() * 1e3 };
    let mut t = Instant::now();
    let mut say = |what: &str, card: f64| { println!("{what}: {:.0} ms, of which waiting for the card at the end {card:.0}", t.elapsed().as_secs_f64() * 1e3); t = Instant::now(); };
    let planet = Arc::new(Planet::new(1));
    say("planet", 0.0);
    let mut renderer = Renderer::for_orbit(&gpu, planet.clone(), size, FORMAT);
    say("for orbit", wait());
    gpu.catch_up(false);
    say("the rest", wait());
    renderer.use_rest(&gpu);
    say("used once", wait());
    let eye = Player::in_orbit(&planet).eye();
    let view = |i: usize| View { eye: eye.position, rotation: eye.rotation, fov_y: eye.fov_y as f32, sun_dir: Sun::new(&planet).at(0.0).as_vec3(), time: i as f64 / 60.0 };
    settle(&gpu, &mut renderer, &view(0));
    say("loading", wait());
    let target = Readback::new(&gpu, size);
    let output = target.view();
    for i in 0..6 {
        if split { renderer.probe = Some(Probe::default()); }
        renderer.render(&gpu, &view(i), &output);
        let card = wait();
        say(&format!("frame {i}"), card);
        if let Some(p) = renderer.probe.take() {
            let mut all: Vec<_> = p.gpu.into_iter().map(|(n, ms)| (n, ms)).filter(|p| p.1 > 8.0).collect();
            all.sort_by(|a, b| b.1.total_cmp(&a.1));
            println!("     card: {}", all.iter().take(12).map(|(n, ms)| format!("{n} {ms:.0}")).collect::<Vec<_>>().join(", "));
            let mut all: Vec<_> = p.cpu.into_iter().filter(|p| p.1 > 8.0).collect();
            all.sort_by(|a, b| b.1.total_cmp(&a.1));
            println!("     processor: {}", all.iter().take(6).map(|(n, ms)| format!("{n} {ms:.0}")).collect::<Vec<_>>().join(", "));
        }
    }
}
