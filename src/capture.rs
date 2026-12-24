//! Draws the scripted trip without a window. Writes pictures and `metrics.json`,
//! and compares two capture folders frame by frame.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use image::{Rgba, RgbaImage, imageops};
use rayon::prelude::*;
use serde::Serialize;

use crate::body::Bodies;
use crate::flight::{EMBER, Ground, MOON, Player, SHIP, World};
use crate::forest::{Placement, Trees};
use crate::forest::PlantsMissing;
use crate::gpu::Gpu;
use crate::curious::{self, Curious};
use crate::hud::Hud;
use crate::input::Device;
use crate::pilot::{Pilot, Stage};
use crate::planet::Planet;
use crate::renderer::Renderer;
use crate::storm;
use crate::terrain::TerrainStats;
use crate::anywhere;
use crate::away_trip;
use crate::jungle_views::{self, JungleViews};
use crate::range_views::{self, RangeViews};
use crate::trip::{self, Script, Sun, Trip};
use crate::view::View;

pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// Clock used to look for camera jumps and to pace live loading.
const TICK: f64 = 1.0 / 60.0;

const USAGE: &str = "\
capture --out DIR
  --shot NAME            one named camera position, may be repeated
  --at SECONDS           one moment of the trip, may be repeated
  --all-shots            every named camera position
  --moon                 the moon trip instead of the planet trip
  --ember                the trip to the burning world instead
  --range                still views of the snowy range instead
  --anywhere             twelve spots all over the planet, from 120 km, 2 km and the ground, instead
  --ship                 the trip to the ship
  --helm                 the trip with the ship to another world
  --storm                the flight through the great storm
  --from S --to S        part of the trip
  --size 1280x720        picture size
  --fps 2                pictures per second of trip
  --samples 8            frames averaged into each picture, 0 to draw as in play
  --curious SEED         let a stand-in who was told nothing look for places for ten minutes
  --at-lake              start that by the mountain lake
  --played               fly with the real controls and a stand-in player, and show the hints
  --sound FILE           write what the trip sounds like as a WAV file instead of pictures
  --jpeg                 small files instead of exact ones
  --live-streaming       load on the clock instead of waiting, to show stalls and popping
compare A B --out DIR    differences between two capture folders
  --limit 6             fail if any picture is this different overall, 0 to 255, fine grain aside";

struct Options {
    out: PathBuf,
    size: (u32, u32),
    fps: f64,
    /// Name, and when if that is not up to the trip.
    moments: Vec<(String, Option<f64>)>,
    /// The trip to another body, by its place in `Bodies::list`, instead of the planet trip.
    away: Option<usize>,
    range: bool,
    anywhere: bool,
    jungle: bool,
    storm: bool,
    from: f64,
    to: f64,
    live: bool,
    samples: u32,
    played: bool,
    curious: Option<u64>,
    at_lake: bool,
    jpeg: bool,
    sound: Option<PathBuf>,
}

#[derive(Serialize)]
struct Metrics {
    adapter: String,
    /// Software frame times say nothing about a real graphics card.
    software: bool,
    size: (u32, u32),
    fps: f64,
    live_streaming: bool,
    camera: CameraReport,
    summary: Summary,
    frames: Vec<FrameMetrics>,
}

#[derive(Serialize)]
struct Summary {
    frame_ms_median: f64,
    frame_ms_worst: f64,
    load_ms_worst: f64,
    foot_gap_worst_m: f64,
    unfinished_frames: usize,
    tiles_late_worst: usize,
    /// Share of the drawn ground that should have been finer. Up to 0.1 is normal, more means ground went missing.
    ground_too_coarse_worst: f64,
    plants_missing_worst: PlantsMissing,
    level_changes: u32,
}

#[derive(Serialize)]
struct FrameMetrics {
    file: String,
    frame: usize,
    seconds: f64,
    chapter: &'static str,
    /// Metres above the ground straight below.
    clearance_m: f64,
    to_landing_m: f64,
    /// Waiting for terrain and plants, then drawing.
    load_ms: f64,
    frame_ms: f64,
    /// False if something was still loading when the picture was taken.
    loaded: bool,
    terrain: TerrainStats,
    plants_missing: PlantsMissing,
    /// Drawn ground minus the ground the feet stand on, only on foot.
    foot_gap_m: Option<f64>,
    /// Metres from the eye to the nearest bark, only on foot.
    trunk_m: Option<f64>,
}

#[derive(Serialize)]
struct CameraReport {
    /// Moments where speed or view direction changes too fast to be motion.
    jumps: Vec<Jump>,
    sharpest_turn_change: f64,
    sharpest_speed_change: f64,
}

#[derive(Serialize)]
struct Jump {
    seconds: f64,
    turn_change: f64,
    speed_change: f64,
}

fn parse(args: &[String]) -> Options {
    let mut o = Options {
        out: "captures".into(),
        size: (960, 540),
        fps: 2.0,
        moments: Vec::new(),
        from: 0.0,
        away: None,
        range: false,
        anywhere: false,
        jungle: false,
        storm: false,
        to: f64::INFINITY,
        live: false,
        samples: 2,
        played: false,
        curious: None,
        at_lake: false,
        jpeg: false,
        sound: None,
    };
    let mut all = false;
    let mut args = args.iter();
    while let Some(a) = args.next() {
        let mut value = || args.next().cloned().unwrap_or_else(|| fail(&format!("{a} needs a value")));
        let number = |v: String| v.parse::<f64>().unwrap_or_else(|_| fail(&format!("{v} is not a number")));
        match a.as_str() {
            "--out" => o.out = value().into(),
            "--shot" => {
                let name = value();
                if let Some(body) = away_trip::body_of(&name) {
                    o.away = Some(body);
                } else if anywhere::SHOTS.contains(&name.as_str()) {
                    o.anywhere = true;
                } else if storm::SHOTS.contains(&name.as_str()) {
                    o.storm = true;
                } else if range_views::SHOTS.contains(&name.as_str()) {
                    o.range = true;
                } else if jungle_views::SHOTS.contains(&name.as_str()) {
                    o.jungle = true;
                } else if !trip::SHOTS.contains(&name.as_str()) {
                    let all = [trip::SHOTS.as_slice(), away_trip::shots(MOON), away_trip::shots(EMBER), away_trip::shots(SHIP), away_trip::shots(away_trip::HELM), &range_views::SHOTS, &jungle_views::SHOTS, &storm::SHOTS, &anywhere::SHOTS].concat().join(", ");
                    fail(&format!("no shot called {name}. Shots: {all}"));
                }
                o.moments.push((name, None));
            }
            "--all-shots" => {
                all = true;
            }
            "--at" => {
                let time = number(value());
                o.moments.push((format!("at_{time:06.2}"), Some(time)));
            }
            "--from" => o.from = number(value()),
            "--to" => o.to = number(value()),
            "--fps" => o.fps = number(value()),
            "--size" => {
                let v = value();
                o.size = v
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                    .unwrap_or_else(|| fail("--size looks like 1280x720"));
            }
            "--samples" => o.samples = number(value()) as u32,
            "--jpeg" => o.jpeg = true,
            "--sound" => o.sound = Some(value().into()),
            "--played" => o.played = true,
            "--curious" => o.curious = Some(number(value()) as u64),
            "--at-lake" => o.at_lake = true,
            "--moon" => o.away = Some(MOON),
            "--ember" => o.away = Some(EMBER),
            "--ship" => o.away = Some(SHIP),
            "--helm" => o.away = Some(away_trip::HELM),
            "--range" => o.range = true,
            "--storm" => o.storm = true,
            "--anywhere" => o.anywhere = true,
            "--live-streaming" => o.live = true,
            other => fail(&format!("unknown option {other}")),
        }
    }
    if all {
        let names = if o.anywhere { &anywhere::SHOTS[..] } else if o.storm { &storm::SHOTS[..] } else if o.range { &range_views::SHOTS } else { o.away.map_or(&trip::SHOTS[..], away_trip::shots) };
        o.moments.extend(names.iter().map(|s| (s.to_string(), None)));
    }
    o
}

fn fail(message: &str) -> ! {
    eprintln!("{message}\n\n{USAGE}");
    std::process::exit(2)
}

pub fn run(args: &[String]) {
    let o = parse(args);
    if let Some(file) = &o.sound {
        return listen(&o, file);
    }
    std::fs::create_dir_all(&o.out).expect("could not create the output folder");
    let instance = crate::gpu::instance();
    let gpu = Gpu::new(&instance, None);
    let start = Instant::now();
    let planet = Arc::new(Planet::new(1));
    let planet_took = start.elapsed();
    let mut renderer = Renderer::new(&gpu, planet.clone(), o.size, FORMAT);
    eprintln!("Planet ready in {planet_took:.1?}, scene in {:.1?}", start.elapsed() - planet_took);
    renderer.clouds.set_quality(&gpu, &renderer.targets, crate::clouds::Quality::Still);
    let target = Readback::new(&gpu, o.size);
    if let Some(seed) = o.curious {
        return wander(&gpu, Sun::bodies(planet), &mut renderer, &target, &o, seed);
    }
    if o.played {
        return play(&gpu, Sun::bodies(planet), &mut renderer, &target, &o);
    }
    let trip = &*script(&o, &planet, &renderer.forest.placement);

    // Frame numbers count from the start of the trip, whatever part is drawn.
    let moments: Vec<(String, usize, f64)> = if o.moments.is_empty() {
        let first = (o.from * o.fps).ceil() as usize;
        let last = (o.to.min(trip.duration()) * o.fps).floor() as usize;
        (first..=last).map(|i| (format!("frame_{i:05}"), i, i as f64 / o.fps)).collect()
    } else {
        let find = |name: &str| trip.shot_time(name).unwrap_or_else(|| fail(&format!("{name} is not part of this trip")));
        let timed = o.moments.iter().map(|(n, t)| (n.clone(), t.unwrap_or_else(|| find(n))));
        timed.map(|(n, t)| (n, (t * o.fps).round() as usize, t)).collect()
    };

    let mut frames = Vec::new();
    let mut previous: Option<f64> = None;
    for (name, frame, seconds) in moments {
        let view = trip.view(seconds);
        let start = Instant::now();
        let loaded = match (o.live, previous) {
            (true, Some(before)) => stream_live(&gpu, &mut renderer, trip, before, seconds),
            _ => settle(&gpu, &mut renderer, &view),
        };
        let dt = previous.replace(seconds).map_or(0.0, |before| seconds - before);
        let load = start.elapsed();
        let start = Instant::now();
        renderer.lander.pose = trip.lander(seconds);
        renderer.ship.set(trip.ship(seconds));
        trip.live(&gpu, &mut renderer, seconds, dt);
        let picture = target.draw(&gpu, &mut renderer, &view, o.samples);
        let drawn = start.elapsed();
        let file = format!("{name}.{}", if o.jpeg { "jpg" } else { "png" });
        save(&picture, &o.out.join(&file));

        let (body, dir, ground) = trip.ground(view.eye);
        let metrics = FrameMetrics {
            file,
            frame,
            seconds,
            chapter: trip.chapter(seconds),
            clearance_m: trip.clearance(view.eye),
            to_landing_m: trip.distance(view.eye),
            load_ms: ms(load),
            frame_ms: ms(drawn),
            loaded,
            terrain: renderer.terrain.stats.clone(),
            plants_missing: renderer.forest.missing(),
            trunk_m: trip.on_foot(seconds).then(|| trip.nearest_trunk(view.eye)).flatten(),
            foot_gap_m: trip
                .on_foot(seconds)
                .then(|| renderer.terrain.drawn_height_on(body, dir).map(|h| h - ground))
                .flatten(),
        };
        println!(
            "{name} {seconds:6.1} s  {:>10.1} m up  loaded in {:.0} ms, drawn in {:.0} ms",
            metrics.clearance_m, metrics.load_ms, metrics.frame_ms
        );
        frames.push(metrics);
    }

    let mut times: Vec<f64> = frames.iter().map(|f| f.frame_ms).collect();
    times.sort_by(f64::total_cmp);
    let worst = |get: fn(&FrameMetrics) -> f64| frames.iter().map(get).fold(0.0, f64::max);
    let metrics = Metrics {
        adapter: gpu.adapter.get_info().name,
        software: gpu.software,
        size: o.size,
        fps: o.fps,
        live_streaming: o.live,
        camera: watch_camera(trip),
        summary: Summary {
            frame_ms_median: times.get(times.len() / 2).copied().unwrap_or(0.0),
            frame_ms_worst: worst(|f| f.frame_ms),
            load_ms_worst: worst(|f| f.load_ms),
            foot_gap_worst_m: worst(|f| f.foot_gap_m.unwrap_or(0.0).abs()),
            unfinished_frames: frames.iter().filter(|f| !f.loaded).count(),
            tiles_late_worst: frames.iter().map(|f| f.terrain.tiles_late).max().unwrap_or(0),
            ground_too_coarse_worst: worst(|f| f.terrain.coarse_share()),
            plants_missing_worst: frames.iter().map(|f| f.plants_missing).max_by_key(|m| m.cells).unwrap_or_default(),
            level_changes: frames.iter().map(|f| f.terrain.switches).sum(),
        },
        frames,
    };
    write_json(&o.out.join("metrics.json"), &metrics);
    contact_sheet(&o.out, &metrics.frames.iter().map(|f| f.file.as_str()).collect::<Vec<_>>());
    println!("Wrote {} pictures to {}", metrics.frames.len(), o.out.display());
}

/// The trip that was asked for.
fn script<'a>(o: &Options, planet: &'a Arc<Planet>, forest: &Arc<Placement>) -> Box<dyn Script + 'a> {
    if let Some(to) = o.away {
        away_trip::script(Sun::bodies(planet.clone()), to)
    } else if o.anywhere {
        Box::new(anywhere::Anywhere::new(planet.clone()))
    } else if o.storm {
        Box::new(storm::StormTrip::new(planet.clone()))
    } else if o.range {
        Box::new(RangeViews::new(planet.clone()))
    } else if o.jungle {
        Box::new(JungleViews::new(planet.clone(), forest))
    } else {
        Box::new(Trip::through(planet, forest))
    }
}

/// Write the sound of a trip. Needs no graphics card, but without one it does not know where the clouds are.
fn listen(o: &Options, file: &Path) {
    let planet = Arc::new(Planet::new(1));
    let forest = Arc::new(crate::forest::placement(&planet));
    let trip = script(o, &planet, &forest);
    let clouds = crate::weather::now(planet.site());
    let start = Instant::now();
    let states = crate::sound::states(&*trip, &Sun::bodies(planet.clone()), clouds.as_deref(), o.from, o.to);
    let heard = start.elapsed();
    crate::sound::track(&states, file).expect("could not write the sound");
    let seconds = states.len() as f64 / 60.0;
    println!("Wrote {seconds:.1} s of sound to {}. Listening took {:.3} ms a frame, making it {:.2} % of one core", file.display(), ms(heard) / states.len().max(1) as f64, (start.elapsed() - heard).as_secs_f64() / seconds * 100.0);
}

/// Fly the real controls with a stand-in player at 60 steps a second.
fn play(gpu: &Gpu, bodies: Bodies, renderer: &mut Renderer, target: &Readback, o: &Options) {
    let mut trees = Trees::default();
    let planet = &*bodies.planet;
    let sun = Sun::new(planet);
    let mut player = Player::in_orbit(planet);
    let mut pilot = Pilot::default();
    let mut hud = Hud::new(gpu, FORMAT);
    hud.patient = true;
    let every = (60.0 / o.fps).round().max(1.0) as usize;
    let mut log = Vec::new();
    for tick in 0.. {
        let seconds = tick as f64 * TICK;
        if pilot.stage == Stage::Done || seconds > o.to.max(400.0) {
            break;
        }
        let controls = pilot.controls(&player, TICK);
        trees.follow(&renderer.forest, player.eye().position);
        player.step(&World { bodies: &bodies, drawn: None, trunks: &trees.near, leaves: &trees.crowns }, &controls, TICK);
        let eye = player.eye();
        let view = View {
            eye: eye.position,
            rotation: eye.rotation,
            fov_y: eye.fov_y as f32,
            sun_dir: sun.at(seconds).as_vec3(),
            time: seconds,
        };
        hud.update(gpu, &bodies, &player, &view, o.size, Device::Controller, TICK);
        let wanted = seconds >= o.from && seconds <= o.to;
        if tick % every != 0 || !wanted {
            continue;
        }
        settle(gpu, renderer, &view);
        let file = format!("played_{:05}.png", tick / every);
        renderer.lander.pose = Some(player.lander());
        renderer.ship.set(player.ship());
        let picture = target.draw_with(gpu, renderer, &view, o.samples, Some(&hud));
        picture.save(o.out.join(&file)).expect("could not write the picture");
        log.push(PlayedFrame {
            file,
            seconds,
            stage: format!("{:?}", pilot.stage),
            clearance_m: player.clearance(&Ground::of(&*bodies.list()[player.body()])),
            foot_gap_m: player.foot_gap(&Ground::of(&*bodies.list()[player.body()])),
        });
    }
    write_json(&o.out.join("played.json"), &log);
    contact_sheet(&o.out, &log.iter().map(|f| f.file.as_str()).collect::<Vec<_>>());
    println!("Wrote {} pictures to {}", log.len(), o.out.display());
}

/// Let someone who was told nothing loose, and write down what they find.
fn wander(gpu: &Gpu, bodies: Bodies, renderer: &mut Renderer, target: &Readback, o: &Options, seed: u64) {
    let mut trees = Trees::default();
    let sun = Sun::new(&bodies.planet);
    let mut player = if o.at_lake { Player::by_the_lake(&bodies) } else { Player::in_orbit(&bodies.planet) };
    let mut person = Curious::new(seed);
    let mut hud = Hud::new(gpu, FORMAT);
    hud.patient = true;
    let (mut log, mut found, mut files) = (Vec::new(), Vec::new(), Vec::new());
    let (mut said, mut pictures, mut was_on_course) = (0, 0, false);
    let mut glimpse: Option<(i32, image::RgbImage)> = None;
    let end = if o.to.is_finite() { o.to } else { 600.0 };
    for tick in 0.. {
        let seconds = tick as f64 * TICK;
        if seconds > end {
            break;
        }
        let controls = person.controls(&player, &bodies, hud.says(), hud.invites(), TICK);
        // Trees matter only to walkers here, and this one stands still.
        if player.walking() {
            trees.follow(&renderer.forest, player.eye().position);
        }
        let aim = player.aim();
        player.step(&World { bodies: &bodies, drawn: None, trunks: &trees.near, leaves: &trees.crowns }, &controls, TICK);
        let eye = player.eye();
        let view = View {
            eye: eye.position,
            rotation: eye.rotation,
            fov_y: eye.fov_y as f32,
            sun_dir: sun.at(seconds).as_vec3(),
            time: seconds,
        };
        hud.update(gpu, &bodies, &player, &view, o.size, Device::Keyboard, TICK);
        let chosen = player.on_course() && !was_on_course;
        was_on_course = player.on_course();
        if chosen && let Some(aim) = aim {
            let name = curious::called(&bodies, aim);
            println!("{seconds:6.1} s  sets off for {name}");
            found.push((seconds, name));
        }
        for (when, words) in &person.diary[said..] {
            println!("{when:6.1} s  {words}");
            log.push((*when, words.clone()));
        }
        said = person.diary.len();
        if !person.wants_to_look() && !chosen {
            glimpse = None;
            continue;
        }
        if !chosen && glimpse.as_ref().is_some_and(|g| tick < g.0 + 20) {
            continue;
        }
        settle(gpu, renderer, &view);
        renderer.lander.pose = Some(player.lander());
        renderer.ship.set(player.ship());
        let picture = target.draw_with(gpu, renderer, &view, o.samples, Some(&hud));
        let screen = image::DynamicImage::from(picture).to_rgb8();
        if person.wants_to_look() {
            // Eyes see change: look twice, a moment apart.
            let Some((_, before)) = &glimpse else {
                glimpse = Some((tick, screen));
                continue;
            };
            person.look(before, &screen, &view, &player);
            glimpse = None;
        }
        pictures += 1;
        let file = format!("seen_{:04}.jpg", seconds as u32);
        screen.save(o.out.join(&file)).expect("could not write the picture");
        files.push(file);
    }
    write_json(&o.out.join("wander.json"), &(&found, &log));
    contact_sheet(&o.out, &files.iter().map(|f| f.as_str()).collect::<Vec<_>>());
    println!("Looked {pictures} times. Set off {} times: {found:?}", found.len());
}

#[derive(Serialize)]
struct PlayedFrame {
    file: String,
    seconds: f64,
    stage: String,
    clearance_m: f64,
    foot_gap_m: Option<f64>,
}

/// Wait until nothing is left to load.
pub fn settle(gpu: &Gpu, renderer: &mut Renderer, view: &View) -> bool {
    let start = Instant::now();
    while !renderer.stream(gpu, view) {
        gpu.device.poll(wgpu::PollType::Poll).ok();
        std::thread::sleep(Duration::from_millis(1));
        if start.elapsed() > Duration::from_secs(60) {
            eprintln!("Gave up waiting for the scene to load: {:?}", renderer.terrain.stats);
            return false;
        }
    }
    true
}

/// Fly from one picture to the next in real time, loading as a player's machine would.
fn stream_live(gpu: &Gpu, renderer: &mut Renderer, trip: &dyn Script, from: f64, to: f64) -> bool {
    let ticks = ((to - from) / TICK).round().max(1.0) as usize;
    let mut loaded = false;
    let start = Instant::now();
    for i in 1..=ticks {
        loaded = renderer.stream(gpu, &trip.view(from + (to - from) * i as f64 / ticks as f64));
        let due = Duration::from_secs_f64(i as f64 * TICK);
        std::thread::sleep(due.saturating_sub(start.elapsed()));
    }
    loaded
}

/// Step the camera at 60 a second and note anything that is not smooth motion.
fn watch_camera(trip: &dyn Script) -> CameraReport {
    let views: Vec<View> =
        (0..(trip.duration() / TICK) as usize).into_par_iter().map(|i| trip.view(i as f64 * TICK)).collect();
    let mut report = CameraReport { jumps: Vec::new(), sharpest_turn_change: 0.0, sharpest_speed_change: 0.0 };
    for (i, w) in views.windows(3).enumerate() {
        let height = trip.clearance(w[1].eye) + 2.0;
        let turn = |a: &View, b: &View| b.forward() - a.forward();
        let turn_change = (turn(&w[1], &w[2]) - turn(&w[0], &w[1])).length() / TICK;
        let speed_change = ((w[2].eye - w[1].eye) - (w[1].eye - w[0].eye)).length() / TICK / height;
        report.sharpest_turn_change = report.sharpest_turn_change.max(turn_change);
        report.sharpest_speed_change = report.sharpest_speed_change.max(speed_change);
        if turn_change > 0.05 || speed_change > 0.12 {
            report.jumps.push(Jump { seconds: (i + 1) as f64 * TICK, turn_change, speed_change });
        }
    }
    report
}

/// A texture to draw into and the buffer that brings it back.
pub struct Readback {
    size: (u32, u32),
    stride: u32,
    texture: wgpu::Texture,
    buffer: wgpu::Buffer,
}

impl Readback {
    pub fn new(gpu: &Gpu, size: (u32, u32)) -> Self {
        let stride = (size.0 * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("capture"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (stride * size.1) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Self { size, stride, texture, buffer }
    }

    /// `samples` frames of the same instant are averaged into one clean picture. 0 draws one live frame, for judging motion.
    pub fn draw(&self, gpu: &Gpu, renderer: &mut Renderer, view: &View, samples: u32) -> RgbaImage {
        self.draw_with(gpu, renderer, view, samples, None)
    }

    fn draw_with(
        &self,
        gpu: &Gpu,
        renderer: &mut Renderer,
        view: &View,
        samples: u32,
        hud: Option<&Hud>,
    ) -> RgbaImage {
        let output = self.view();
        if samples == 0 {
            renderer.render(gpu, view, &output);
        } else {
            renderer.render_still(gpu, view, samples, &output);
        }
        if let Some(hud) = hud {
            hud.draw(gpu, &output);
        }
        self.read(gpu)
    }

    pub fn view(&self) -> wgpu::TextureView {
        self.texture.create_view(&Default::default())
    }

    /// Bring back what was drawn.
    pub fn read(&self, gpu: &Gpu) -> RgbaImage {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.stride),
                    rows_per_image: None,
                },
            },
            self.texture.size(),
        );
        gpu.queue.submit([encoder.finish()]);
        self.buffer.map_async(wgpu::MapMode::Read, .., |r| r.expect("could not read the picture back"));
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = self.buffer.get_mapped_range(..).unwrap();
        let row = self.size.0 as usize * 4;
        let pixels = data.chunks(self.stride as usize).flat_map(|r| &r[..row]).copied().collect();
        drop(data);
        self.buffer.unmap();
        RgbaImage::from_raw(self.size.0, self.size.1, pixels).unwrap()
    }
}

/// Up to 24 pictures from across the capture on one page.
fn contact_sheet(out: &Path, frames: &[&str]) {
    if frames.len() < 2 {
        return;
    }
    let n = frames.len().min(24);
    let picks: Vec<_> = (0..n).map(|i| frames[i * (frames.len() - 1) / (n - 1)]).collect();
    let small: Vec<RgbaImage> = picks
        .par_iter()
        .map(|f| {
            let full = open(&out.join(f));
            let w = 480;
            imageops::resize(&full, w, w * full.height() / full.width(), imageops::FilterType::Triangle)
        })
        .collect();
    let (w, h) = small[0].dimensions();
    let columns = (n as u32).min(4);
    let mut sheet = RgbaImage::new(columns * w, (n as u32).div_ceil(columns) * h);
    for (i, s) in small.iter().enumerate() {
        let i = i as u32;
        imageops::replace(&mut sheet, s, (i % columns * w) as i64, (i / columns * h) as i64);
    }
    sheet.save(out.join("sheet.png")).expect("could not write the contact sheet");
}

// Comparing ----------------------------------------------------------------

#[derive(Serialize)]
struct Difference {
    file: String,
    /// Average difference per channel, 0 to 255.
    mean: f64,
    /// The same after averaging every 16 pixel block. Ignores grain, catches a wrong picture.
    coarse: f64,
    /// Largest average difference over any 16 pixel block. Finds small, local changes.
    worst_block: f64,
    worst_block_at: (u32, u32),
    /// Share of pixels that differ by more than 8.
    changed: f64,
}

#[derive(Serialize)]
struct Comparison {
    a: String,
    b: String,
    identical: usize,
    only_in_a: Vec<String>,
    only_in_b: Vec<String>,
    /// Most different first.
    frames: Vec<Difference>,
}

pub fn compare(args: &[String]) {
    let mut folders = Vec::new();
    let mut out = PathBuf::from("comparison");
    let mut limit = f64::MAX;
    let mut args = args.iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--out" => out = args.next().unwrap_or_else(|| fail("--out needs a value")).into(),
            "--limit" => limit = args.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| fail("--limit needs a number")),
            _ => folders.push(PathBuf::from(a)),
        }
    }
    let [a, b] = folders.as_slice() else { fail("compare needs two folders") };
    std::fs::create_dir_all(&out).expect("could not create the output folder");
    let (in_a, in_b) = (pictures(a), pictures(b));
    let shared: Vec<_> = in_a.iter().filter(|f| in_b.contains(f)).cloned().collect();
    if shared.is_empty() {
        fail("the two folders share no pictures");
    }
    let mut frames: Vec<Difference> =
        shared.par_iter().map(|f| difference(f, &open(&a.join(f)), &open(&b.join(f)))).collect();
    frames.sort_by(|x, y| y.worst_block.total_cmp(&x.worst_block));

    // Named shots always get a picture. So do the frames that changed most.
    let named = |f: &str| {
        let name = f.split('.').next().unwrap_or_default();
        trip::SHOTS.contains(&name) || range_views::SHOTS.contains(&name) || jungle_views::SHOTS.contains(&name) || storm::SHOTS.contains(&name) || anywhere::SHOTS.contains(&name) || away_trip::body_of(name).is_some()
    };
    frames
        .iter()
        .enumerate()
        .filter(|(i, d)| *i < 8 || named(&d.file))
        .collect::<Vec<_>>()
        .par_iter()
        .for_each(|(_, d)| {
            save(&side_by_side(&open(&a.join(&d.file)), &open(&b.join(&d.file))), &out.join(&d.file));
        });

    println!("{:>24} {:>8} {:>8} {:>11} {:>9}", "picture", "mean", "coarse", "worst spot", "changed");
    for d in frames.iter().take(12) {
        println!("{:>24} {:>8.2} {:>8.2} {:>11.1} {:>8.1}%", d.file, d.mean, d.coarse, d.worst_block, d.changed * 100.0);
    }
    let missing = |x: &[String], y: &[String]| x.iter().filter(|f| !y.contains(f)).cloned().collect();
    let report = Comparison {
        a: a.display().to_string(),
        b: b.display().to_string(),
        identical: frames.iter().filter(|d| d.mean == 0.0).count(),
        only_in_a: missing(&in_a, &in_b),
        only_in_b: missing(&in_b, &in_a),
        frames,
    };
    println!("{} of {} pictures are identical", report.identical, report.frames.len());
    write_json(&out.join("comparison.json"), &report);
    let wrong: Vec<_> = report.frames.iter().filter(|d| d.coarse > limit).map(|d| d.file.as_str()).collect();
    if !wrong.is_empty() || (limit < f64::MAX && !(report.only_in_a.is_empty() && report.only_in_b.is_empty())) {
        eprintln!("These pictures don't match: {}. Missing: {:?} {:?}", wrong.join(", "), report.only_in_a, report.only_in_b);
        std::process::exit(1);
    }
}

fn pictures(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap_or_else(|e| fail(&format!("could not read {}: {e}", folder.display())))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| (n.ends_with(".png") || n.ends_with(".jpg")) && n != "sheet.png")
        .collect();
    names.sort();
    names
}

fn difference(file: &str, a: &RgbaImage, b: &RgbaImage) -> Difference {
    if a.dimensions() != b.dimensions() {
        fail(&format!("{file} has a different size in each folder"));
    }
    const BLOCK: u32 = 16;
    let (w, h) = a.dimensions();
    let columns = w.div_ceil(BLOCK);
    let mut blocks = vec![(0u32, 0u32); (columns * h.div_ceil(BLOCK)) as usize];
    let mut sums = vec![[0i32; 3]; blocks.len()];
    let (mut total, mut changed) = (0u64, 0u64);
    for ((x, y, p), q) in a.enumerate_pixels().zip(b.pixels()) {
        let d: u32 = (0..3).map(|c| p.0[c].abs_diff(q.0[c]) as u32).sum();
        total += d as u64;
        changed += (d > 24) as u64;
        let at = (y / BLOCK * columns + x / BLOCK) as usize;
        (0..3).for_each(|c| sums[at][c] += p.0[c] as i32 - q.0[c] as i32);
        let block = &mut blocks[at];
        block.0 += d;
        block.1 += 3;
    }
    let mean = |b: &(u32, u32)| b.0 as f64 / b.1.max(1) as f64;
    let (i, worst) = blocks.iter().enumerate().max_by(|x, y| mean(x.1).total_cmp(&mean(y.1))).unwrap();
    Difference {
        file: file.into(),
        mean: total as f64 / (w * h * 3) as f64,
        coarse: sums.iter().flatten().map(|s| s.unsigned_abs() as f64).sum::<f64>() / (w * h * 3) as f64,
        worst_block: mean(worst),
        worst_block_at: (i as u32 % columns * BLOCK, i as u32 / columns * BLOCK),
        changed: changed as f64 / (w * h) as f64,
    }
}

/// First, second, and the difference four times brighter.
fn side_by_side(a: &RgbaImage, b: &RgbaImage) -> RgbaImage {
    let (w, h) = a.dimensions();
    let mut page = RgbaImage::new(w * 3, h);
    imageops::replace(&mut page, a, 0, 0);
    imageops::replace(&mut page, b, w as i64, 0);
    for ((x, y, p), q) in a.enumerate_pixels().zip(b.pixels()) {
        let d = |c: usize| p.0[c].abs_diff(q.0[c]).saturating_mul(4);
        page.put_pixel(w * 2 + x, y, Rgba([d(0), d(1), d(2), 255]));
    }
    page
}

/// PNG or JPEG, by the file's name.
pub fn save(picture: &RgbaImage, path: &Path) {
    let done = if path.extension().is_some_and(|e| e == "jpg") {
        let file = std::fs::File::create(path).expect("could not create the picture");
        let rgb = image::DynamicImage::from(picture.clone()).to_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(file), 90).encode_image(&rgb)
    } else {
        picture.save(path)
    };
    done.expect("could not write the picture");
}

fn open(path: &Path) -> RgbaImage {
    image::open(path).unwrap_or_else(|e| fail(&format!("could not open {}: {e}", path.display()))).to_rgba8()
}

fn write_json(path: &Path, value: &impl Serialize) {
    let text = serde_json::to_string_pretty(value).unwrap();
    std::fs::write(path, text).expect("could not write the report");
}

fn ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 10_000.0).round() / 10.0
}
