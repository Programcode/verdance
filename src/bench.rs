//! Times the live picture without a window: every named shot standing still, then flying in and
//! walking. Prints a table and writes the same numbers as JSON.

use std::fmt::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use serde::Serialize;

use crate::capture::{FORMAT, Readback, save, settle};
use crate::flight::{EMBER, MOON, SHIP};
use crate::gpu::Gpu;
use crate::planet::Planet;
use crate::quality::{Governor, Quality};
use crate::jungle_views::{self, JungleViews};
use crate::anywhere::{self, Anywhere};
use crate::range_views::{self, RangeViews};
use crate::renderer::{Probe, Renderer};
use crate::storm::{self, StormTrip};
use crate::away_trip;
use crate::trip::{self, Script, Sun, Trip};
use crate::view::View;

const USAGE: &str = "\
bench
  --size 1280x800        picture size, may be repeated. Default 1280x800 and 1440x900
  --shot NAME            a named camera position of any trip, `descending`, `flying` or `walking`, may be repeated
  --frames 150           timed frames per shot
  --cold SHOT            only this shot, every frame part by part, then the parts of its longest frames
  --through 0-214        fly this stretch twice as in play, list the long frames and write a line for each
                         frame to --out. With --cold any, wait for every pass and name the slow ones
  --steady MINUTES       keep walking to and fro as in play, lowering the resolution when late
  --out FILE             where the numbers go, bench.json by default
  --pictures DIR         also save the last live frame of each shot";

/// What a frame takes on the trip clock.
const STEP: f64 = 1.0 / 30.0;
/// Frames drawn before timing starts, so the temporal filter and clouds have their history.
const WARM_UP: usize = 24;
/// Frames timed pass by pass.
const PROBED: usize = 16;
/// Moving stretches: name and where on the trip clock they start.
const STRETCHES: [(&str, f64); 3] = [("descending", 61.2), ("flying", 78.0), ("walking", 139.5)];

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
    /// The single longest frame, and when on the trip clock it came.
    longest_ms: f64,
    longest_at_s: f64,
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
    /// Trillions of multiply-adds times two per second. Apple's M1 reaches 2.6, an M4 with 10 cores
    /// about 4.3, and a warm fanless laptop loses roughly a quarter of its own.
    teraflops: f64,
    start: Start,
    shots: Vec<Shot>,
    /// Every half minute of `--steady`.
    endurance: Vec<Stretch>,
}

#[derive(Serialize)]
struct Stretch {
    minute: f64,
    frame_ms: Spread,
    longest_ms: f64,
    drawn: (u32, u32),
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
    let mut frames = 150usize;
    let mut out = PathBuf::from("bench.json");
    let mut pictures: Option<PathBuf> = None;
    let mut steady = 0.0f64;
    let mut through: Option<(f64, f64)> = None;
    let mut cold: Option<String> = None;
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
            "--cold" => cold = Some(value.clone()),
            "--through" => through = value.split_once('-').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))),
            "--steady" => steady = value.parse().unwrap_or_else(|_| fail("--steady takes minutes")),
            "--out" => out = value.into(),
            "--pictures" => pictures = Some(value.into()),
            other => fail(&format!("unknown option {other}")),
        }
    }
    if sizes.is_empty() {
        sizes = vec![(1280, 800), (1440, 900)];
    }
    if let Some(name) = cold.as_ref().filter(|_| through.is_none()) {
        names = vec![name.clone()];
        sizes.truncate(1);
    }
    if names.is_empty() {
        names = trip::SHOTS.iter().map(|s| s.to_string()).chain(STRETCHES.map(|s| s.0.to_string())).collect();
    }
    // Where each shot starts, and whether the camera moves.
    let stretch = |n: &str| STRETCHES.iter().find(|s| s.0 == n).map(|s| s.1);
    // An older version timed for comparison lacks the newest shots, and does the rest.
    names.retain(|n| {
        let known = stretch(n).or(trip::shot_time(n)).is_some() || away_trip::body_of(n).is_some() || range_views::SHOTS.contains(&n.as_str()) || jungle_views::SHOTS.contains(&n.as_str()) || storm::SHOTS.contains(&n.as_str()) || anywhere::SHOTS.contains(&n.as_str());
        if !known {
            eprintln!("skipping {n}, there is no such shot");
        }
        known
    });
    if names.is_empty() {
        fail("nothing left to time");
    }

    let mut clock = Instant::now();
    let mut lap = || std::mem::replace(&mut clock, Instant::now()).elapsed().as_secs_f64();
    let instance = crate::gpu::instance();
    let gpu = Gpu::new(&instance, None);
    let graphics_s = lap();
    let planet = Arc::new(Planet::new(1));
    let planet_s = lap();
    let mut renderer = Renderer::new(&gpu, planet.clone(), sizes[0], FORMAT);
    let renderer_s = lap();
    let home = Trip::through(&planet, &renderer.forest.placement);
    let away: Vec<(usize, Box<dyn Script>)> = [MOON, EMBER, SHIP, away_trip::HELM]
        .into_iter()
        .filter(|body| names.iter().any(|n| away_trip::body_of(n) == Some(*body)))
        .map(|body| (body, away_trip::script(Sun::bodies(planet.clone()), body)))
        .collect();
    let range = names.iter().any(|n| range_views::SHOTS.contains(&n.as_str())).then(|| RangeViews::new(planet.clone()));
    let jungle = names.iter().any(|n| jungle_views::SHOTS.contains(&n.as_str())).then(|| JungleViews::new(planet.clone(), &renderer.forest.placement));
    let storm = names.iter().any(|n| storm::SHOTS.contains(&n.as_str())).then(|| StormTrip::new(planet.clone()));
    let anywhere = names.iter().any(|n| anywhere::SHOTS.contains(&n.as_str())).then(|| Anywhere::new(planet.clone()));
    let trip_of = |n: &str| -> &dyn Script {
        if let Some(storm) = storm.as_ref().filter(|s| s.shot_time(n).is_some()) {
            return storm;
        }
        if let Some(anywhere) = anywhere.as_ref().filter(|a| a.shot_time(n).is_some()) {
            return anywhere;
        }
        if let Some(range) = range.as_ref().filter(|r| r.shot_time(n).is_some()) {
            return range;
        }
        if let Some(jungle) = jungle.as_ref().filter(|j| j.shot_time(n).is_some()) {
            return jungle;
        }
        away.iter().find(|(body, _)| away_trip::body_of(n) == Some(*body)).map_or(&home, |(_, trip)| &**trip)
    };
    let wanted: Vec<(String, f64, bool)> = (names.into_iter())
        .map(|n| {
            let at = stretch(&n).or_else(|| trip_of(&n).shot_time(&n)).expect("checked above");
            let moving = stretch(&n).is_some();
            (n, at, moving)
        })
        .collect();
    let trip = trip_of(&wanted[0].0);
    lap();
    let first = trip.view(wanted[0].1);
    settle(&gpu, &mut renderer, &first);
    let loading_s = lap();
    let target = Readback::new(&gpu, sizes[0]);
    renderer.render(&gpu, &first, &target.view());
    wait(&gpu, None);
    if let Some((from, to)) = through {
        return fly_twice(&gpu, &mut renderer, trip, &target, (from, to), cold.is_some(), &out);
    }
    let start = Start { graphics_s, planet_s, renderer_s, loading_s, first_frame_s: lap() };
    println!(
        "Ready in {:.1} s: graphics {graphics_s:.1}, planet {planet_s:.1}, renderer {renderer_s:.1}, loading {loading_s:.1}, first frame {:.2}",
        graphics_s + planet_s + renderer_s + loading_s + start.first_frame_s,
        start.first_frame_s,
    );
    let teraflops = strength(&gpu);
    println!("Raw speed of this graphics card: {teraflops:.2} teraflops");
    if cold.is_some() {
        return dissect(&gpu, &mut renderer, trip, &target, wanted[0].1, frames);
    }
    println!("{:>9} {:>9}  {:>8} {:>8} {:>16} {:>8} {:>8}  passes alone, ms", "size", "shot", "frame", "slow 1%", "longest", "cpu", "gpu sum");

    let mut shots = Vec::new();
    for size in sizes {
        renderer.resize(&gpu, size);
        let target = Readback::new(&gpu, size);
        for (name, from, moving) in &wanted {
            let shot = measure(&gpu, &mut renderer, trip_of(name), &target, (name, *from, *moving), size, frames);
            let mut passes: Vec<_> = shot.gpu_passes.iter().collect();
            passes.sort_by(|a, b| (b.ms.median * b.share).total_cmp(&(a.ms.median * a.share)));
            let list: Vec<_> = passes.iter().take(9).map(|p| format!("{} {:.1}", p.name, p.ms.median * p.share)).collect();
            println!(
                "{:>9} {name:>9}  {:>8.1} {:>8.1} {:>16} {:>8.1} {:>8.1}  {}",
                format!("{}x{}", size.0, size.1),
                shot.frame_ms.median,
                shot.frame_ms.worst_1_percent,
                format!("{:.0} at {:.1} s", shot.longest_ms, shot.longest_at_s),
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
    if std::env::var("SCALES").is_ok() {
        let size = renderer.output_size();
        let target = Readback::new(&gpu, size);
        for (name, from, _) in &wanted {
            for scale in [0.75f32, 0.675, 0.6075, 0.5] {
                renderer.set_scale(&gpu, scale);
                let shot = measure(&gpu, &mut renderer, trip_of(name), &target, (name, *from, false), size, 60);
                println!("SCALE {name} {scale} drawn {:?} frame {:.1} slow {:.1} cpu {:.1} gpu sum {:.1}", shot.drawn, shot.frame_ms.median, shot.frame_ms.worst_1_percent, shot.cpu_ms.median, shot.gpu_total_ms);
            }
            // The step itself, in the middle of play.
            let trip = trip_of(name);
            let output = target.view();
            let mut line = String::new();
            for i in 0..90 {
                let start = Instant::now();
                if i % 30 == 10 { renderer.set_scale(&gpu, [0.75, 0.675, 0.6075][i / 30]); }
                renderer.render(&gpu, &trip.view(*from), &output);
                wait(&gpu, None);
                if (8..14).contains(&(i % 30)) { write!(line, " {:.0}{}", start.elapsed().as_secs_f64() * 1e3, if i % 30 == 10 { "*" } else { "" }).unwrap(); }
            }
            println!("STEP {name}{line}");
        }
        renderer.set_scale(&gpu, 0.75);
    }
    let mut endurance = Vec::new();
    if steady > 0.0 {
        endurance = endure(&gpu, &mut renderer, trip, steady);
    }
    let info = gpu.adapter.get_info();
    let report = Report {
        adapter: info.name,
        backend: format!("{:?}", info.backend),
        software: gpu.software,
        quality: crate::quality::Quality::chosen(&gpu),
        teraflops,
        start,
        shots,
        endurance,
    };
    std::fs::write(&out, serde_json::to_string_pretty(&report).unwrap()).expect("could not write the numbers");
}

fn wait(gpu: &Gpu, submission: Option<wgpu::SubmissionIndex>) {
    gpu.device.poll(wgpu::PollType::Wait { submission_index: submission, timeout: None }).unwrap();
}

fn measure(
    gpu: &Gpu,
    renderer: &mut Renderer,
    trip: &dyn Script,
    target: &Readback,
    (name, from, moving): (&str, f64, bool),
    size: (u32, u32),
    frames: usize,
) -> Shot {
    let mut still = trip.view(from);
    if std::env::var("TILT").is_ok() {
        still.rotation = (still.rotation * glam::DQuat::from_rotation_x(0.9)).normalize();
    }
    let view_at = |i: usize| {
        let view = trip.view(from + i as f64 * STEP);
        if moving { view } else { View { eye: still.eye, rotation: still.rotation, fov_y: still.fov_y, ..view } }
    };
    settle(gpu, renderer, &still);
    renderer.post.cut = true;
    let output = target.view();
    let draw = |renderer: &mut Renderer, i: usize| {
        renderer.lander.pose = trip.lander(from + i as f64 * STEP);
        renderer.ship.set(trip.ship(from + i as f64 * STEP));
        trip.live(gpu, renderer, if moving { from + i as f64 * STEP } else { from }, STEP);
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
    let longest = (0..whole.len()).max_by(|a, b| whole[*a].total_cmp(&whole[*b])).unwrap_or(0);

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
        longest_ms: whole[longest],
        longest_at_s: from + (WARM_UP + longest) as f64 * STEP,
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

/// Fly a stretch nothing has been drawn of before, timing every part of every frame, and name what
/// the longest ones were made of.
fn dissect(gpu: &Gpu, renderer: &mut Renderer, trip: &dyn Script, target: &Readback, from: f64, frames: usize) {
    let output = target.view();
    let mut all = Vec::new();
    for i in 0..frames {
        let at = from + i as f64 * STEP;
        renderer.probe = Some(Probe::default());
        renderer.lander.pose = trip.lander(at);
        renderer.ship.set(trip.ship(at));
        let start = Instant::now();
        renderer.render(gpu, &trip.view(at), &output);
        wait(gpu, None);
        let whole = start.elapsed().as_secs_f64() * 1e3;
        let probe = renderer.probe.take().unwrap();
        let (tiles, uploaded) = (renderer.terrain.stats.tiles_drawn, renderer.terrain.stats.upload_bytes);
        all.push((whole, at, probe, tiles, uploaded, renderer.forest.loaded()));
    }
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by(|a, b| all[*b].0.total_cmp(&all[*a].0));
    println!("typical frame, part by part: {:.0} ms", all[order[all.len() / 2]].0);
    for i in order.into_iter().take(6) {
        let (whole, at, probe, tiles, uploaded, (plants, cells)) = &all[i];
        let list = |parts: Vec<Part>| {
            let mut parts: Vec<_> = parts.into_iter().map(|p| (p.name, p.ms.median)).collect();
            parts.sort_by(|a, b| b.1.total_cmp(&a.1));
            parts.iter().take(6).map(|(n, ms)| format!("{n} {ms:.1}")).collect::<Vec<_>>().join(", ")
        };
        println!("{whole:.0} ms at {at:.2} s, {tiles} tiles drawn, {uploaded} bytes of ground, {plants} plants in {cells} cells");
        println!("    graphics: {}", list(gather(&probe.gpu)));
        println!("    processor: {}", list(gather(&probe.cpu)));
    }
}

/// Fly from one moment to another as the game does, twice, and list the frames that took longest.
/// `log` gets a line for every frame, so that several machines can be laid over each other.
fn fly_twice(gpu: &Gpu, renderer: &mut Renderer, trip: &dyn Script, target: &Readback, (from, to): (f64, f64), named: bool, log: &std::path::Path) {
    const TICK: f64 = 1.0 / 60.0;
    let output = target.view();
    let mut lines = String::from("flight,at,ms,processor,ground_bytes,tiles,switches,plants,maps,parts\n");
    for flight in 1..=2 {
        settle(gpu, renderer, &trip.view(from));
        renderer.post.cut = true;
        let mut all = Vec::new();
        let mut before = None;
        for i in 0..((to - from) / TICK) as usize {
            let at = from + i as f64 * TICK;
            let mut probe = Probe::default();
            probe.whole = !named;
            renderer.probe = Some(probe);
            renderer.lander.pose = trip.lander(at);
            renderer.ship.set(trip.ship(at));
            let start = Instant::now();
            trip.live(gpu, renderer, at, TICK);
            let sent = renderer.render(gpu, &trip.view(at), &output);
            let busy = start.elapsed().as_secs_f64() * 1e3;
            // One frame may wait its turn while the card draws the one before.
            if let Some(b) = before.replace(sent) {
                wait(gpu, Some(b));
            }
            let whole = start.elapsed().as_secs_f64() * 1e3;
            let probe = renderer.probe.take().unwrap();
            let mut parts = gather(if named { &probe.gpu } else { &probe.cpu });
            parts.sort_by(|a, b| b.ms.median.total_cmp(&a.ms.median));
            let parts: Vec<_> = parts.iter().take(5).map(|p| format!("{} {:.1}", p.name, p.ms.median)).collect();
            let maps: Vec<_> = probe.maps.iter().map(|m| format!("{m:.0}")).collect();
            let ground = &renderer.terrain.stats;
            let line = format!(
                "{},{},{},{},{},{}",
                ground.upload_bytes, ground.tiles_drawn, ground.switches, renderer.forest.loaded().0, maps.join(" "), parts.join(" | ")
            );
            writeln!(lines, "{flight},{at:.4},{whole:.2},{busy:.2},{line}").unwrap();
            all.push((whole, at, busy, line));
            std::thread::sleep(std::time::Duration::from_secs_f64(TICK).saturating_sub(start.elapsed()));
        }
        let ms = Spread::of(all.iter().map(|f| f.0).collect());
        let over = |most: f64| all.iter().filter(|f| f.0 > most).count();
        println!("flight {flight}: {:.1} ms, slow 1% {:.1}, {} frames over 33 ms, {} over 66, {} over 100", ms.median, ms.worst_1_percent, over(33.0), over(66.0), over(100.0));
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (whole, at, busy, line) in all.iter().take(12) {
            println!("  {whole:>4.0} ms at {at:>6.2} s, processor {busy:.0}, {line}");
        }
    }
    std::fs::write(log, lines).expect("could not write the frames");
}

/// Walk to and fro without pause. Heat takes minutes to build up in a laptop without a fan.
fn endure(gpu: &Gpu, renderer: &mut Renderer, trip: &dyn Script, minutes: f64) -> Vec<Stretch> {
    const FROM: f64 = 139.5;
    const SPAN: f64 = 24.0;
    let mut governor = Governor::new(&Quality::chosen(gpu));
    let output = Readback::new(gpu, renderer.output_size()).view();
    settle(gpu, renderer, &trip.view(FROM));
    println!("{:>7} {:>8} {:>8} {:>8}  drawn at", "minute", "frame", "slow 1%", "longest");
    let (start, mut last, mut noted) = (Instant::now(), Instant::now(), Instant::now());
    let (mut out, mut ms, mut before, mut clock) = (Vec::new(), Vec::new(), None, 0.0f64);
    while start.elapsed().as_secs_f64() < minutes * 60.0 {
        let along = clock % (SPAN * 2.0);
        let at = FROM + if along < SPAN { along } else { SPAN * 2.0 - along };
        // The camera goes back and forth, the wind and the sun only forward.
        let view = View { time: FROM + clock, ..trip.view(at) };
        renderer.lander.pose = trip.lander(at);
        renderer.ship.set(trip.ship(at));
        let sent = renderer.render(gpu, &view, &output);
        if let Some(b) = before.replace(sent) {
            wait(gpu, Some(b));
        }
        let took = last.elapsed().as_secs_f64();
        last = Instant::now();
        clock += took.min(0.1);
        ms.push(took * 1e3);
        if governor.frame(took as f32) {
            renderer.set_scale(gpu, governor.scale);
        }
        if noted.elapsed().as_secs_f64() > 30.0 {
            noted = Instant::now();
            let ms = std::mem::take(&mut ms);
            let s = Stretch {
                minute: start.elapsed().as_secs_f64() / 60.0,
                longest_ms: ms.iter().copied().fold(0.0, f64::max),
                frame_ms: Spread::of(ms),
                drawn: renderer.targets.size,
            };
            println!(
                "{:>7.1} {:>8.1} {:>8.1} {:>8.0}  {}x{}",
                s.minute, s.frame_ms.median, s.frame_ms.worst_1_percent, s.longest_ms, s.drawn.0, s.drawn.1
            );
            out.push(s);
        }
    }
    out
}

/// How fast the card multiplies and adds, so numbers from one machine can be scaled to another.
fn strength(gpu: &Gpu) -> f64 {
    const GROUPS: u32 = 4096;
    const ROUNDS: u32 = 2048;
    // Four independent chains of four numbers, so nothing waits for a result.
    let source = format!(
        "@group(0) @binding(0) var<storage, read_write> out: array<vec4f>;
        @compute @workgroup_size(64) fn cs(@builtin(global_invocation_id) id: vec3u) {{
            let x = vec4f(id.xyzx) * 1e-6;
            var a = x; var b = x + 0.1; var c = x + 0.2; var d = x + 0.3;
            for (var i = 0; i < {ROUNDS}; i++) {{
                a = fma(a, b, x); b = fma(b, c, x); c = fma(c, d, x); d = fma(d, a, x);
                a = fma(a, b, x); b = fma(b, c, x); c = fma(c, d, x); d = fma(d, a, x);
            }}
            out[id.x % 64u] = a + b + c + d;
        }}"
    );
    let device = &gpu.device;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(source.into()) });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("cs"),
        compilation_options: Default::default(),
        cache: None,
    });
    let out = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 1024, usage: wgpu::BufferUsages::STORAGE, mapped_at_creation: false });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: out.as_entire_binding() }],
    });
    let once = || {
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(GROUPS, 1, 1);
        }
        let start = Instant::now();
        gpu.queue.submit([encoder.finish()]);
        wait(gpu, None);
        start.elapsed().as_secs_f64()
    };
    once();
    let best = (0..if gpu.software { 1 } else { 8 }).map(|_| once()).fold(f64::MAX, f64::min);
    // Eight times four numbers a round, each a multiply and an add.
    GROUPS as f64 * 64.0 * ROUNDS as f64 * 64.0 / best / 1e12
}
