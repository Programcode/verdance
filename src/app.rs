//! The window, input and the frame loop.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::dpi::LogicalSize;
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

use crate::body::Bodies;
use crate::flight::{self, Player};
use crate::forest::Trees;
use crate::gpu::Gpu;
use crate::hud::Hud;
use crate::input::Input;
use crate::opening::Opening;
use crate::planet::{Planet, cache::SHAPING};
use crate::quality::{Governor, Quality};
use crate::session::{Place, Session};
use crate::renderer::{Probe, Renderer};
use crate::away_trip;
use crate::trip::{Script, Sun, Trip};
use crate::view::View;

/// The window and what draws before anything else exists.
struct Screen {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Arc<Gpu>,
    hud: Hud,
    opening: Opening,
    last: Instant,
    governor: Governor,
    session: Session,
    /// Where the last frame was drawn and how long our work on it took, if it was shown. How long it lasted is known
    /// once the next begins.
    shown: Option<(Place, f64)>,
}

/// Everything that takes a while to make. Built on its own thread.
struct World {
    bodies: &'static Bodies,
    renderer: Renderer,
    player: Player,
    sun: Sun,
    trees: Trees,
    /// What plays when nobody is at the controls.
    script: Option<Box<dyn Script>>,
}

/// A scripted trip to watch.
#[derive(Clone, Copy)]
pub enum Watch {
    Planet,
    /// There and back, by place in `Bodies::list`.
    Away(usize),
}

impl World {
    fn new(
        gpu: &Gpu,
        size: (u32, u32),
        format: wgpu::TextureFormat,
        shaped: &AtomicBool,
        watch: Option<Watch>,
    ) -> Self {
        let start = Instant::now();
        let shared = Arc::new(Planet::new(1));
        shaped.store(true, Relaxed);
        let planet_took = start.elapsed();
        let renderer = Renderer::for_orbit(gpu, shared.clone(), size, format);
        eprintln!("Planet ready in {planet_took:.1?}, scene in {:.1?}", start.elapsed() - planet_took);
        // These last as long as the game.
        let bodies: &'static Bodies = Box::leak(Box::new(Sun::bodies(shared)));
        let planet = &*bodies.planet;
        let script = watch.map(|w| -> Box<dyn Script> {
            match w {
                Watch::Planet => Box::new(Trip::through(planet, &renderer.forest.placement)),
                Watch::Away(to) => away_trip::script(bodies.clone(), to),
            }
        });
        Self {
            bodies,
            renderer,
            player: Player::in_orbit(planet),
            sun: Sun::new(planet),
            trees: Trees::default(),
            script,
        }
    }
}

/// Where the player is, for the notes of the session.
fn place(player: &Player, bodies: &Bodies) -> Place {
    let body = ["planet", "moon", "burning world", "ship"][player.body()];
    let state = if player.parked() {
        "landed"
    } else if !player.aloft() {
        if player.body() == flight::SHIP { "on board" } else { "on foot" }
    } else if bodies.list()[player.body()].altitude(player.own_eye().position) > 100_000.0 {
        "in space"
    } else {
        "in the air"
    };
    (body, state)
}

struct App {
    /// Began when the program did.
    began: Instant,
    /// Plays the scripted trip and times every frame instead of taking controls.
    tour: Option<Tour>,
    input: Input,
    /// The mouse steers while it is captured. Escape lets it go.
    captured: bool,
    /// Seconds since the window opened, and since the world appeared.
    waited: f64,
    time: f64,
    screen: Option<Screen>,
    loading: Option<Receiver<World>>,
    /// Makes what does not show from orbit, while the first view loads.
    rest: Option<JoinHandle<()>>,
    complete: bool,
    /// Everything is there, and is drawn behind the opening until that goes smoothly: for how long so far, and how many
    /// frames in a row were on time.
    rehearsal: Option<(f64, u32)>,
    /// Frames the graphics card has not finished yet.
    sent: VecDeque<wgpu::SubmissionIndex>,
    /// The planet is done and the scene is being built.
    shaped: Arc<AtomicBool>,
    world: Option<World>,
    /// The opening has been seen, and the first view has everything it needs.
    opened: bool,
    settled: bool,
}

pub fn run(watch: Option<Watch>) {
    let began = Instant::now();
    let events = EventLoop::new().expect("no display to open a window on");
    events.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        began,
        tour: watch.map(|watch| Tour { watch, frames: Vec::new(), drawn: None }),
        input: Input::new(),
        captured: false,
        waited: 0.0,
        time: std::env::var("TOUR_FROM").map_or(0.0, |a| a.parse().unwrap()),
        screen: None,
        loading: None,
        rest: None,
        complete: false,
        rehearsal: None,
        sent: VecDeque::new(),
        shaped: Arc::default(),
        world: None,
        opened: false,
        settled: false,
    };
    events.run_app(&mut app).unwrap();
    if let Some(tour) = app.tour {
        tour.report();
    }
}

/// How long the opening takes to give way to the real view.
const FADE_SECONDS: f64 = 1.8;
/// Longest wait for the first view to finish loading before showing it anyway.
const SETTLE_SECONDS: f64 = 6.0;
/// A frame that took longer does not count as on time in the rehearsal, which is over after this long in any case.
const ON_TIME: f64 = 0.045;
const REHEARSAL_SECONDS: f64 = 4.0;

impl App {
    fn capture_mouse(&mut self, on: bool) {
        let Some(s) = &self.screen else { return };
        self.captured = on
            && s.window
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| s.window.set_cursor_grab(CursorGrabMode::Confined))
                .is_ok();
        if !self.captured {
            s.window.set_cursor_grab(CursorGrabMode::None).ok();
        }
        s.window.set_cursor_visible(!self.captured);
        self.input.release();
    }

    fn draw(&mut self) {
        let Some(s) = &mut self.screen else { return };
        let whole = s.last.elapsed().as_secs_f64();
        let dt = whole.min(0.1);
        if let Ok(to) = std::env::var("TOUR_TO") && self.time > to.parse::<f64>().unwrap() { if let Some(t) = self.tour.take() { t.report(); } std::process::exit(0); }
        s.last = Instant::now();
        self.waited += whole;
        let size = (s.config.width, s.config.height);
        if let (Some((place, work)), Some(world)) = (s.shown.take(), &self.world) {
            s.session.frame(place, whole * 1e3, work, size, world.renderer.targets.size);
        }

        if let Some(loading) = &self.loading {
            match loading.try_recv() {
                Ok(mut world) => {
                    // The window may have changed size meanwhile.
                    world.renderer.resize(&s.gpu, size);
                    self.world = Some(world);
                    self.loading = None;
                    s.session.reached("scene");
                    let gpu = s.gpu.clone();
                    self.rest = Some(std::thread::spawn(move || gpu.catch_up(true)));
                    self.waited = 0.0;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => panic!("the planet could not be loaded"),
            }
        }
        let Some(world) = &mut self.world else {
            // Only the first launch shapes the planet. Later ones read it back.
            let note = if self.waited < 1.5 {
                None
            } else if self.shaped.load(Relaxed) {
                Some("Growing the forest")
            } else {
                SHAPING.load(Relaxed).then_some("Shaping the planet. This happens once.")
            };
            s.hud.note(&s.gpu, note, size, dt);
            let (hud, opening, time) = (&s.hud, &s.opening, self.waited);
            present(&s.surface, &s.gpu, &s.config, |output| {
                opening.draw(&s.gpu, output, size, time, 1.0);
                hud.draw(&s.gpu, output);
            });
            if !std::mem::replace(&mut self.opened, true) {
                s.session.reached("picture");
            }
            return;
        };

        if let Some(rest) = self.rest.take_if(|r| r.is_finished()) {
            rest.join().expect("the rest of the scene could not be made");
            self.complete = true;
            world.renderer.use_rest(&s.gpu);
            s.session.reached("everything");
        }
        // Drivers put the last touch to a pipeline or a texture when it is first drawn with, and that takes up to a
        // second in all. Nobody should be steering yet.
        if let Some((lasted, on_time)) = &mut self.rehearsal {
            *lasted += whole;
            *on_time = if whole < ON_TIME { *on_time + 1 } else { 0 };
            if *on_time > 12 || *lasted > REHEARSAL_SECONDS {
                self.rehearsal = None;
                self.settled = true;
                s.session.reached("controls");
            }
        }
        if self.settled {
            self.time += dt;
            if s.governor.frame(whole as f32) {
                world.renderer.set_scale(&s.gpu, s.governor.scale);
            }
        }
        let view = if let (Some(tour), Some(trip)) = (&mut self.tour, &world.script) {
            // The first moments are start-up, not flying.
            if let Some(last) = tour.drawn.take() {
                tour.frames.push(Timed { whole: whole * 1e3, ..last });
            }
            if self.time > 2.0 {
                tour.drawn = Some(Timed { part: trip.chapter(self.time), at: self.time, ..Default::default() });
                let mut probe = Probe::default();
                probe.whole = true;
                world.renderer.probe = Some(probe);
            }
            world.renderer.lander.pose = trip.lander(self.time);
            world.renderer.ship.set(trip.ship(self.time));
            trip.view(self.time)
        } else {
            let controls = self.input.poll(dt);
            if self.settled {
                let terrain = &world.renderer.terrain;
                let drawn = |body, dir| terrain.drawn_height_on(body, dir);
                world.trees.follow(&world.renderer.forest, world.player.eye().position);
                let mut solid = world.trees.near.clone();
                solid.extend(terrain.rocks.solid_near(world.player.eye().position, 12.0));
                let around = flight::World { bodies: world.bodies, drawn: Some(&drawn), trunks: &solid, leaves: &world.trees.crowns };
                world.player.step(&around, &controls, dt);
            }
            world.renderer.lander.pose = Some(world.player.lander());
            world.renderer.ship.set(world.player.ship());
            let eye = world.player.eye();
            View {
                eye: eye.position,
                rotation: eye.rotation,
                fov_y: eye.fov_y as f32,
                sun_dir: world.sun.at(self.time).as_vec3(),
                time: self.time,
            }
        };
        let patience = if self.tour.is_some() { 90.0 } else { SETTLE_SECONDS };
        // Behind the opening there is nothing to draw yet, so load as much as fits in a frame.
        let start = Instant::now();
        while !self.settled && self.rehearsal.is_none() && start.elapsed() < Duration::from_millis(12) {
            let ready = world.renderer.stream(&s.gpu, &view) || self.waited > patience;
            if ready && self.complete {
                self.rehearsal = Some((0.0, 0));
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let hints = self.tour.is_none() && self.time > FADE_SECONDS;
        if hints {
            s.hud.update(&s.gpu, world.bodies, &world.player, &view, size, self.input.device, dt);
        } else {
            s.hud.note(&s.gpu, None, size, dt);
        }
        let cover = 1.0 - (self.time / FADE_SECONDS).min(1.0);
        let (hud, opening, renderer) = (&s.hud, &s.opening, &mut world.renderer);
        let ready = self.settled || self.rehearsal.is_some();
        let begun = Instant::now();
        // Let the card draw one frame while the next is made. Without this a slow frame let dozens pile up behind it.
        let ahead: usize = std::env::var("AHEAD").map_or(1, |a| 1 + (a.parse::<usize>().unwrap() + self.time as usize) % 2);
        while self.sent.len() > ahead {
            let submission_index = self.sent.pop_front();
            s.gpu.device.poll(wgpu::PollType::Wait { submission_index, timeout: None }).expect("the graphics card is gone");
        }
        let mut free = 0.0;
        let here = match (&self.tour, &world.script) {
            (Some(_), Some(trip)) => ("tour", trip.chapter(self.time)),
            _ => place(&world.player, world.bodies),
        };
        let before = s.last.elapsed().as_secs_f64() * 1e3;
        let shown = present(&s.surface, &s.gpu, &s.config, |output| {
            free = begun.elapsed().as_secs_f64() * 1e3;
            if ready {
                let sent = renderer.render(&s.gpu, &view, output);
                self.sent.push_back(sent.clone());
                static WATCH: std::sync::OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<(wgpu::SubmissionIndex, Instant, f64)>>> = std::sync::OnceLock::new();
                let gpu = s.gpu.clone();
                let watch = WATCH.get_or_init(|| {
                    let (tell, told) = channel::<(wgpu::SubmissionIndex, Instant, f64)>();
                    std::thread::spawn(move || {
                        let mut all: Vec<(f64, f64)> = Vec::new();
                        while let Ok((index, began, at)) = told.recv() {
                            gpu.device.poll(wgpu::PollType::Wait { submission_index: Some(index), timeout: None }).unwrap();
                            all.push((at, began.elapsed().as_secs_f64() * 1e3));
                            println!("D {at:.4} {:.2}", all[all.len() - 1].1);
                            if all.len() % 300 == 0 {
                                let mut l: Vec<f64> = all[all.len() - 300..].iter().map(|a| a.1).collect();
                                l.sort_by(f64::total_cmp);
                                println!("DELAY until {at:.0} s: median {:.1} ms, slowest 5% {:.1}, worst {:.1}", l[150], l[285], l[299]);
                            }
                        }
                    });
                    std::sync::Mutex::new(tell)
                });
                watch.lock().unwrap().send((sent, s.last, self.time)).ok();
            }
            if cover > 0.0 {
                opening.draw(&s.gpu, output, size, 60.0, cover);
            }
            hud.draw(&s.gpu, output);
        });
        // Waiting for the window to hand over a picture is not work.
        let work = before + begun.elapsed().as_secs_f64() * 1e3 - free;
        s.shown = (shown && self.settled).then_some((here, work));
        if let Some(frame) = self.tour.as_mut().and_then(|t| t.drawn.as_mut())
            && let Some(probe) = world.renderer.probe.take()
        {
            let done: Vec<_> = probe.cpu.iter().map(|(n, ms)| format!("{n} {ms:.1}")).collect();
            let ground = &world.renderer.terrain.stats;
            (frame.waited, frame.drawn) = (free, begun.elapsed().as_secs_f64() * 1e3);
            frame.parts = format!("{:.2},{},{},{}", s.governor.scale, ground.upload_bytes, ground.tiles_late, done.join(" | "));
        }
    }
}

/// Draw into the window's next picture. False when it has none, such as behind other windows.
fn present(
    surface: &wgpu::Surface<'_>,
    gpu: &Gpu,
    config: &wgpu::SurfaceConfiguration,
    draw: impl FnOnce(&wgpu::TextureView),
) -> bool {
    match surface.get_current_texture() {
        wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
            draw(&t.texture.create_view(&Default::default()));
            gpu.queue.present(t);
            return true;
        }
        wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
            surface.configure(&gpu.device, config);
        }
        _ => {}
    }
    false
}

struct Tour {
    watch: Watch,
    frames: Vec<Timed>,
    /// The last one drawn. How long it took is known once the next begins.
    drawn: Option<Timed>,
}

/// One frame of a tour, in milliseconds.
#[derive(Clone, Default)]
struct Timed {
    /// Part of the trip, and seconds into it.
    part: &'static str,
    at: f64,
    whole: f64,
    /// Until the window had a picture free to draw in, and until the frame was handed in.
    waited: f64,
    drawn: f64,
    /// What the processor did meanwhile, and what else went on.
    parts: String,
}

impl Tour {
    fn report(&self) {
        println!("{:>12} {:>7} {:>9} {:>9} {:>9}", "part", "frames", "typical", "slow 1%", "worst");
        let mut parts = vec!["all"];
        for f in &self.frames {
            if !parts.contains(&f.part) {
                parts.push(f.part);
            }
        }
        for part in parts {
            let mut ms: Vec<f64> =
                self.frames.iter().filter(|f| part == "all" || f.part == part).map(|f| f.whole).collect();
            if ms.is_empty() {
                continue;
            }
            ms.sort_by(f64::total_cmp);
            let at = |share: f64| ms[((ms.len() - 1) as f64 * share) as usize];
            println!("{part:>12} {:>7} {:>6.1} ms {:>6.1} ms {:>6.1} ms", ms.len(), at(0.5), at(0.99), at(1.0));
        }
        let mut longest: Vec<_> = self.frames.iter().collect();
        longest.sort_by(|a, b| b.whole.total_cmp(&a.whole));
        println!("longest: ms, seconds into the trip, ms until the window was free, ms until handed in, scale, bytes of ground, tiles late, processor");
        for f in longest.iter().take(12) {
            println!("{:>8.1} at {:>6.2} s: {:.1}, {:.1}, {}", f.whole, f.at, f.waited, f.drawn, f.parts);
        }
        // Every frame, to lay several tours over each other.
        if let Ok(file) = std::env::var("VERDANCE_FRAMES") {
            let lines = self.frames.iter().map(|f| format!("{:.4},{:.2},{:.2},{:.2},{}\n", f.at, f.whole, f.waited, f.drawn, f.parts));
            let all = "at,ms,free,drawn,scale,ground_bytes,late,parts\n".to_string() + &lines.collect::<String>();
            std::fs::write(file, all).expect("could not write the frames");
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.screen.is_some() {
            return;
        }
        let attributes = Window::default_attributes().with_title("Verdance").with_inner_size(LogicalSize::new(1280, 800));
        let window = Arc::new(events.create_window(attributes).unwrap());
        let instance = crate::gpu::instance();
        let surface = instance.create_surface(window.clone()).unwrap();
        let gpu = Arc::new(Gpu::new(&instance, Some(&surface)));
        let size = window.inner_size();
        let mut config = surface.get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1)).unwrap();
        config.format = config.format.add_srgb_suffix();
        surface.configure(&gpu.device, &config);
        let (send, receive) = channel();
        let (shared, size, format) = (gpu.clone(), (config.width, config.height), config.format);
        let shaped = self.shaped.clone();
        let watch = self.tour.as_ref().map(|t| t.watch);
        std::thread::spawn(move || send.send(World::new(&shared, size, format, &shaped, watch)).ok());
        self.loading = Some(receive);
        let hud = Hud::new(&gpu, config.format);
        let opening = Opening::new(&gpu, config.format);
        let governor = Governor::new(&Quality::chosen(&gpu));
        let info = gpu.adapter.get_info();
        let hertz = window.current_monitor().and_then(|m| m.refresh_rate_millihertz()).map_or(60.0, |r| r as f64 / 1e3);
        let session = Session::new(self.began, &format!("{} ({:?})", info.name, info.backend), hertz);
        self.screen = Some(Screen { window, surface, config, gpu, hud, opening, last: Instant::now(), governor, session, shown: None });
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Focused(false) => self.capture_mouse(false),
            WindowEvent::Resized(s) if s.width > 0 && s.height > 0 => {
                let Some(screen) = &mut self.screen else { return };
                (screen.config.width, screen.config.height) = (s.width, s.height);
                screen.surface.configure(&screen.gpu.device, &screen.config);
                if let Some(world) = &mut self.world {
                    world.renderer.resize(&screen.gpu, (s.width, s.height));
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if self.captured {
                    self.input.button(button, state == ElementState::Pressed);
                } else if state == ElementState::Pressed {
                    self.capture_mouse(true);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(key) = event.physical_key else { return };
                let down = event.state == ElementState::Pressed;
                match key {
                    KeyCode::Escape if down => self.capture_mouse(false),
                    KeyCode::F11 if down && !event.repeat => {
                        let Some(r) = &self.screen else { return };
                        let full = r.window.fullscreen().is_none().then_some(Fullscreen::Borderless(None));
                        r.window.set_fullscreen(full);
                    }
                    _ => self.input.key(key, down),
                }
            }
            WindowEvent::RedrawRequested => self.draw(),
            _ => {}
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Some(screen) = &mut self.screen {
            screen.session.finish();
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event
            && self.captured
        {
            self.input.mouse_moved(x, y);
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if self.tour.is_some()
            && self.world.as_ref().and_then(|w| w.script.as_ref()).is_some_and(|s| self.time > s.duration()) {
            events.exit();
        }
        if let Some(r) = &self.screen {
            r.window.request_redraw();
        }
    }
}
