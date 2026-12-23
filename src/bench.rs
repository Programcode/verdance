//! Times the live picture without a window: every named shot standing still, then flying in and
//! walking. Prints a table and writes the same numbers as JSON.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use serde::Serialize;

use crate::capture::{FORMAT, Readback, save, settle};
use crate::gpu::Gpu;
use crate::planet::Planet;
use crate::renderer::{Probe, Renderer};
use crate::trip::{self, Trip};
use crate::view::View;

const USAGE: &str = "\
bench
  --size 1280x800        picture size, may be repeated. Default 1280x800 and 1440x900
  --shot NAME            a named camera position, `flying` or `walking`, may be repeated
  --frames 90            timed frames per shot
  --out FILE             where the numbers go, bench.json by default
  --pictures DIR         also save the last live frame of each shot";

/// What a frame takes on the trip clock.
const STEP: f64 = 1.0 / 30.0;
/// Frames drawn before timing starts, so the temporal filter and clouds have their history.
const WARM_UP: usize = 24;
/// Frames timed pass by pass.
const PROBED: usize = 16;
/// Moving stretches: name and where on the trip clock they start.
const STRETCHES: [(&str, f64); 2] = [("flying", 78.0), ("walking", 139.5)];

#[derive(Serialize, Clone, Copy)]
struct Spread {
    median: f64,
    worst_1_percent: f64,
}

impl Spread {
    fn of(mut ms: Vec<f64>) -> Self {
        ms.sort_by(f64::total_cmp);
        let at = |share: f64| ms.get(((ms.len() as f64 * share) as usize).min(ms.len().saturating_sub(1))).copied().unwrap_or(0.0);
        Self { median: at(0.5), worst_1_percent: at(0.99) }
    }
}

#[derive(Serialize)]
struct Part {
    name: String,
    /// Milliseconds per frame, over the frames that ran this part.
    ms: Spread,
    /// Share of frames that ran it.
    share: f64,
}

#[derive(Serialize)]
struct Shot {
    name: String,
    size: (u32, u32),
    drawn: (u32, u32),
    /// From one finished frame to the next with frames in flight, as in play.
    frame_ms: Spread,
    /// Time the main thread needs for a frame.
    cpu_ms: Spread,
    /// Each pass alone, less the cost of waiting for it.
    gpu_passes: Vec<Part>,
    gpu_total_ms: f64,
    cpu_stages: Vec<Part>,
    plants: crate::forest::Stats,
}

#[derive(Serialize)]
struct Report {
    adapter: String,
    backend: String,
    software: bool,
    quality: crate::quality::Quality,
    start: Start,
    shots: Vec<Shot>,
}

/// Seconds from nothing to the first picture.
#[derive(Serialize)]
struct Start {
    graphics_s: f64,
    planet_s: f64,
    renderer_s: f64,
    loading_s: f64,
    first_frame_s: f64,
}

fn fail(message: &str) -> ! {
    eprintln!("{message}\n\n{USAGE}");
    std::process::exit(2)
}

pub fn run(args: &[String]) {
    let mut sizes = Vec::new();
    let mut names = Vec::new();
    let mut frames = 90usize;
    let mut out = PathBuf::from("bench.json");
    let mut pictures: Option<PathBuf> = None;
    let mut args = args.iter();
    while let Some(a) = args.next() {
        let value = args.next().unwrap_or_else(|| fail(&format!("{a} needs a value")));
        match a.as_str() {
            "--size" => sizes.push(
                value
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                    .unwrap_or_else(|| fail("--size looks like 1280x800")),
            ),
            "--shot" => names.push(value.clone()),
            "--frames" => frames = value.parse().unwrap_or_else(|_| fail("--frames takes a number")),
            "--out" => out = value.into(),
            "--pictures" => pictures = Some(value.into()),
            other => fail(&format!("unknown option {other}")),
        }
    }
    if sizes.is_empty() {
        sizes = vec![(1280, 800), (1440, 900)];
    }
    if names.is_empty() {
        names = trip::SHOTS.iter().map(|s| s.to_string()).chain(STRETCHES.map(|s| s.0.to_string())).collect();
    }
    // Where each shot starts, and whether the camera moves.
    let wanted: Vec<(String, f64, bool)> = (names.into_iter())
        .map(|n| match STRETCHES.iter().find(|s| s.0 == n) {
            Some(s) => (n, s.1, true),
            None => {
                let at = trip::shot_time(&n).unwrap_or_else(|| fail(&format!("no shot called {n}")));
                (n, at, false)
            }
        })
        .collect();

    let mut clock = Instant::now();
    let mut lap = || std::mem::replace(&mut clock, Instant::now()).elapsed().as_secs_f64();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let gpu = Gpu::new(&instance, None);
    let graphics_s = lap();
    let planet = Arc::new(Planet::new(1));
    let planet_s = lap();
    let mut renderer = Renderer::new(&gpu, planet.clone(), sizes[0], FORMAT);
    let renderer_s = lap();
    let trip = Trip::through(&planet, &renderer.forest.placement);
    lap();
    let first = trip.view(wanted[0].1);
    settle(&gpu, &mut renderer, &first);
    let loading_s = lap();
    let target = Readback::new(&gpu, sizes[0]);
    renderer.render(&gpu, &first, &target.view());
    wait(&gpu, None);
    let start = Start { graphics_s, planet_s, renderer_s, loading_s, first_frame_s: lap() };
    println!(
        "Ready in {:.1} s: graphics {graphics_s:.1}, planet {planet_s:.1}, renderer {renderer_s:.1}, loading {loading_s:.1}, first frame {:.2}",
        graphics_s + planet_s + renderer_s + loading_s + start.first_frame_s,
        start.first_frame_s,
    );
    println!("{:>9} {:>9}  {:>8} {:>8} {:>8} {:>8}  passes alone, ms", "size", "shot", "frame", "slow 1%", "cpu", "gpu sum");

    let mut shots = Vec::new();
    for size in sizes {
        renderer.resize(&gpu, size);
        let target = Readback::new(&gpu, size);
        for (name, from, moving) in &wanted {
            let shot = measure(&gpu, &mut renderer, &trip, &target, (name, *from, *moving), size, frames);
            let mut passes: Vec<_> = shot.gpu_passes.iter().collect();
            passes.sort_by(|a, b| (b.ms.median * b.share).total_cmp(&(a.ms.median * a.share)));
            let list: Vec<_> = passes.iter().take(9).map(|p| format!("{} {:.1}", p.name, p.ms.median * p.share)).collect();
            println!(
                "{:>9} {name:>9}  {:>8.1} {:>8.1} {:>8.1} {:>8.1}  {}",
                format!("{}x{}", size.0, size.1),
                shot.frame_ms.median,
                shot.frame_ms.worst_1_percent,
                shot.cpu_ms.median,
                shot.gpu_total_ms,
                list.join(", ")
            );
            if let Some(dir) = &pictures {
                std::fs::create_dir_all(dir).expect("could not create the picture folder");
                let file = dir.join(format!("{name}-{}x{}.jpg", size.0, size.1));
                save(&target.read(&gpu), &file);
            }
            shots.push(shot);
        }
    }
    let info = gpu.adapter.get_info();
    let report = Report {
        adapter: info.name,
        backend: format!("{:?}", info.backend),
        software: gpu.software,
        quality: crate::quality::Quality::chosen(&gpu),
        start,
        shots,
    };
    std::fs::write(&out, serde_json::to_string_pretty(&report).unwrap()).expect("could not write the numbers");
}

fn wait(gpu: &Gpu, submission: Option<wgpu::SubmissionIndex>) {
    gpu.device.poll(wgpu::PollType::Wait { submission_index: submission, timeout: None }).unwrap();
}

fn measure(
    gpu: &Gpu,
    renderer: &mut Renderer,
    trip: &Trip,
    target: &Readback,
    (name, from, moving): (&str, f64, bool),
    size: (u32, u32),
    frames: usize,
) -> Shot {
    let still = trip.view(from);
    let view_at = |i: usize| {
        let view = trip.view(from + i as f64 * STEP);
        if moving { view } else { View { eye: still.eye, rotation: still.rotation, fov_y: still.fov_y, ..view } }
    };
    settle(gpu, renderer, &still);
    renderer.post.cut = true;
    let output = target.view();
    let draw = |renderer: &mut Renderer, i: usize| {
        renderer.lander.pose = trip.lander(from + i as f64 * STEP);
        renderer.render(gpu, &view_at(i), &output)
    };

    let mut before = None;
    let mut cpu = Vec::new();
    let mut whole = Vec::new();
    let mut last = Instant::now();
    for i in 0..WARM_UP + frames {
        let start = Instant::now();
        let sent = draw(renderer, i);
        let busy = start.elapsed();
        // One frame may wait its turn while the card draws the one before.
        if let Some(b) = before.replace(sent) {
            wait(gpu, Some(b));
        }
        if i >= WARM_UP {
            cpu.push(busy.as_secs_f64() * 1e3);
            whole.push(last.elapsed().as_secs_f64() * 1e3);
        }
        last = Instant::now();
    }
    wait(gpu, None);

    renderer.probe = Some(Probe::default());
    for i in 0..PROBED {
        draw(renderer, WARM_UP + frames + i);
    }
    let probe = renderer.probe.take().unwrap();
    let mut gpu_passes = gather(&probe.gpu);
    let idle = gpu_passes.iter().find(|p| p.name == "nothing").map_or(0.0, |p| p.ms.median);
    for p in &mut gpu_passes {
        if p.name != "nothing" {
            p.ms.median = (p.ms.median - idle).max(0.0);
            p.ms.worst_1_percent = (p.ms.worst_1_percent - idle).max(0.0);
        }
    }
    gpu_passes.retain(|p| p.name != "nothing");
    let gpu_total_ms = gpu_passes.iter().map(|p| p.ms.median * p.share).sum();
    Shot {
        name: name.into(),
        size,
        drawn: renderer.targets.size,
        frame_ms: Spread::of(whole),
        cpu_ms: Spread::of(cpu),
        gpu_passes,
        gpu_total_ms,
        cpu_stages: gather(&probe.cpu),
        plants: renderer.forest.stats(gpu),
    }
}

/// Group timings by name, in the order they first appear. A stage noted several times in a frame counts once, summed.
fn gather(times: &[(String, f64)]) -> Vec<Part> {
    let mut names: Vec<&str> = Vec::new();
    for (n, _) in times {
        if !names.contains(&n.as_str()) {
            names.push(n);
        }
    }
    let first = names.first().copied().unwrap_or_default().to_string();
    let mut frame = 0;
    let numbered: Vec<_> = (times.iter())
        .map(|(n, ms)| {
            frame += (*n == first) as usize;
            (frame, n, *ms)
        })
        .collect();
    names
        .iter()
        .map(|name| {
            let mut sums = std::collections::BTreeMap::new();
            for (frame, _, ms) in numbered.iter().filter(|t| t.1 == name) {
                *sums.entry(*frame).or_insert(0.0) += ms;
            }
            let share = sums.len() as f64 / frame.max(1) as f64;
            Part { name: name.to_string(), ms: Spread::of(sums.into_values().collect()), share }
        })
        .collect()
}
