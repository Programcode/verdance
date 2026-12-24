//! The window, input and the frame loop.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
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
use crate::renderer::Renderer;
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
        let renderer = Renderer::new(gpu, shared.clone(), size, format);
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

struct App {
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
    /// The planet is done and the scene is being built.
    shaped: Arc<AtomicBool>,
    world: Option<World>,
    /// The first view has everything it needs.
    settled: bool,
}

pub fn run(watch: Option<Watch>) {
    let events = EventLoop::new().expect("no display to open a window on");
    events.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        tour: watch.map(|watch| Tour { watch, frames: Vec::new() }),
        input: Input::new(),
        captured: false,
        waited: 0.0,
        time: 0.0,
        screen: None,
        loading: None,
        shaped: Arc::default(),
        world: None,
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
        s.last = Instant::now();
        self.waited += whole;
        let size = (s.config.width, s.config.height);

        if let Some(loading) = &self.loading {
            match loading.try_recv() {
                Ok(mut world) => {
                    // The window may have changed size meanwhile.
                    world.renderer.resize(&s.gpu, size);
                    self.world = Some(world);
                    self.loading = None;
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
            return;
        };

        if self.settled {
            self.time += dt;
            if s.governor.frame(whole as f32) {
                world.renderer.set_scale(&s.gpu, s.governor.scale);
            }
        }
        let view = if let (Some(tour), Some(trip)) = (&mut self.tour, &world.script) {
            // The first moments are start-up, not flying.
            if self.time > 2.0 {
                tour.frames.push((trip.chapter(self.time), whole * 1e3));
            }
            world.renderer.lander.pose = trip.lander(self.time);
            world.renderer.ship.lift = trip.lift(self.time);
            trip.view(self.time)
        } else {
            let controls = self.input.poll(dt);
            if self.settled {
                let terrain = &world.renderer.terrain;
                let drawn = |body, dir| terrain.drawn_height_on(body, dir);
                world.trees.follow(&world.renderer.forest, world.player.eye().position);
                let mut solid = world.trees.near.clone();
                solid.extend(terrain.rocks.solid_near(world.player.eye().position, 12.0));
                let around = flight::World { bodies: world.bodies, drawn: Some(&drawn), trunks: &solid };
                world.player.step(&around, &controls, dt);
            }
            world.renderer.lander.pose = Some(world.player.lander());
            world.renderer.ship.lift = world.player.lift();
            let eye = world.player.eye();
            View {
                eye: eye.position,
                rotation: eye.rotation,
                fov_y: eye.fov_y as f32,
                sun_dir: world.sun.at(self.time).as_vec3(),
                time: self.time,
            }
        };
        // Nobody is waiting at the controls of a tour, so it starts complete.
        let patience = if self.tour.is_some() { 90.0 } else { SETTLE_SECONDS };
        // Behind the opening there is nothing to draw yet, so load as much as fits in a frame.
        let start = Instant::now();
        while !self.settled && start.elapsed() < Duration::from_millis(12) {
            self.settled = world.renderer.stream(&s.gpu, &view) || self.waited > patience;
            if !self.settled {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let hints = self.tour.is_none() && self.time > FADE_SECONDS;
        if hints {
            s.hud.update(&s.gpu, &world.player, &view, size, self.input.device, dt);
        } else {
            s.hud.note(&s.gpu, None, size, dt);
        }
        let cover = 1.0 - (self.time / FADE_SECONDS).min(1.0);
        let (hud, opening, renderer, ready) = (&s.hud, &s.opening, &mut world.renderer, self.settled);
        present(&s.surface, &s.gpu, &s.config, |output| {
            if ready {
                renderer.render(&s.gpu, &view, output);
            }
            if cover > 0.0 {
                opening.draw(&s.gpu, output, size, 60.0, cover);
            }
            hud.draw(&s.gpu, output);
        });
    }
}

fn present(
    surface: &wgpu::Surface<'_>,
    gpu: &Gpu,
    config: &wgpu::SurfaceConfiguration,
    draw: impl FnOnce(&wgpu::TextureView),
) {
    match surface.get_current_texture() {
        wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
            draw(&t.texture.create_view(&Default::default()));
            gpu.queue.present(t);
        }
        wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
            surface.configure(&gpu.device, config);
        }
        _ => {}
    }
}

struct Tour {
    watch: Watch,
    /// Part of the trip, and how long that frame took in milliseconds.
    frames: Vec<(&'static str, f64)>,
}

impl Tour {
    fn report(&self) {
        println!("{:>12} {:>7} {:>9} {:>9} {:>9}", "part", "frames", "typical", "slow 1%", "worst");
        let mut parts = vec!["all"];
        for (part, _) in &self.frames {
            if !parts.contains(part) {
                parts.push(part);
            }
        }
        for part in parts {
            let mut ms: Vec<f64> =
                self.frames.iter().filter(|(p, _)| part == "all" || *p == part).map(|f| f.1).collect();
            if ms.is_empty() {
                continue;
            }
            ms.sort_by(f64::total_cmp);
            let at = |share: f64| ms[((ms.len() - 1) as f64 * share) as usize];
            println!("{part:>12} {:>7} {:>6.1} ms {:>6.1} ms {:>6.1} ms", ms.len(), at(0.5), at(0.99), at(1.0));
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
        self.screen = Some(Screen { window, surface, config, gpu, hud, opening, last: Instant::now(), governor });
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
