//! The window, input and the frame loop.

use std::sync::Arc;
use std::time::Instant;

use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

use crate::flight::{Ground, Player};
use crate::forest::Trees;
use crate::gpu::Gpu;
use crate::hud::Hud;
use crate::input::Input;
use crate::planet::Planet;
use crate::quality::Quality;
use crate::renderer::Renderer;
use crate::trip::{self, Sun, Trip};
use crate::view::View;

struct Running {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    renderer: Renderer,
    hud: Hud,
    last: Instant,
}

struct App<'a> {
    /// Plays the scripted trip and times every frame instead of taking controls.
    tour: Option<Tour<'a>>,
    planet: Arc<Planet>,
    player: Player,
    sun: Sun,
    input: Input,
    trees: Trees,
    /// The mouse steers while it is captured. Escape lets it go.
    captured: bool,
    time: f64,
    running: Option<Running>,
}

pub fn run(tour: bool) {
    let planet = Arc::new(Planet::new(1));
    let player = Player::in_orbit(&planet);
    let events = EventLoop::new().expect("no display to open a window on");
    events.set_control_flow(ControlFlow::Poll);
    let sun = Sun::new(&planet);
    let trip_planet = planet.clone();
    let tour = tour.then(|| Tour { planet: &trip_planet, trip: None, frames: Vec::new() });
    let mut app = App { tour, planet, player, sun, input: Input::new(), trees: Trees::default(), captured: false, time: 0.0, running: None };
    events.run_app(&mut app).unwrap();
    if let Some(tour) = app.tour {
        tour.report();
    }
}

impl App<'_> {
    fn capture_mouse(&mut self, on: bool) {
        let Some(r) = &self.running else { return };
        self.captured = on
            && r.window
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| r.window.set_cursor_grab(CursorGrabMode::Confined))
                .is_ok();
        if !self.captured {
            r.window.set_cursor_grab(CursorGrabMode::None).ok();
        }
        r.window.set_cursor_visible(!self.captured);
        self.input.release();
    }

    fn draw(&mut self) {
        let Some(r) = &mut self.running else { return };
        let whole = r.last.elapsed().as_secs_f64();
        let dt = whole.min(0.1);
        r.last = Instant::now();
        self.time += dt;
        if let Some(tour) = &mut self.tour {
            // The first moments are start-up, not flying.
            if self.time > 2.0 {
                tour.frames.push((self.time, whole * 1e3));
            }
            let trip = tour.trip.get_or_insert_with(|| Trip::through(tour.planet, &r.renderer.forest.placement));
            let view = trip.view(self.time);
            r.renderer.lander.pose = trip.lander(self.time);
            r.show(&view, false);
            return;
        }
        let controls = self.input.poll(dt);
        let terrain = &r.renderer.terrain;
        let drawn = |dir| terrain.drawn_height(dir);
        self.trees.follow(&r.renderer.forest, self.player.eye().position);
        let ground = Ground { planet: &self.planet, drawn: Some(&drawn), trunks: &self.trees.near };
        self.player.step(&ground, &controls, dt);
        let eye = self.player.eye();
        let view = View {
            eye: eye.position,
            rotation: eye.rotation,
            fov_y: eye.fov_y as f32,
            sun_dir: self.sun.at(self.time).as_vec3(),
            time: self.time,
        };
        let size = (r.config.width, r.config.height);
        r.hud.update(&r.gpu, &self.player, &view, size, self.input.device, dt);
        r.renderer.lander.pose = Some(self.player.lander());
        r.show(&view, true);
    }
}

impl Running {
    fn show(&mut self, view: &View, hints: bool) {
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                let output = t.texture.create_view(&Default::default());
                self.renderer.render(&self.gpu, view, &output);
                if hints {
                    self.hud.draw(&self.gpu, &output);
                }
                self.gpu.queue.present(t);
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.gpu.device, &self.config);
            }
            _ => {}
        }
    }
}

struct Tour<'a> {
    planet: &'a Planet,
    /// Planned once the forest knows where its trees are.
    trip: Option<Trip<'a>>,
    /// Seconds into the trip, and how long that frame took in milliseconds.
    frames: Vec<(f64, f64)>,
}

impl Tour<'_> {
    fn report(&self) {
        println!("{:>10} {:>7} {:>9} {:>9} {:>9}", "part", "frames", "typical", "slow 1%", "worst");
        let parts = std::iter::once("all").chain(trip::SHOTS);
        for part in parts {
            let mut ms: Vec<f64> = self
                .frames
                .iter()
                .filter(|(t, _)| part == "all" || Trip::chapter(*t) == part)
                .map(|f| f.1)
                .collect();
            if ms.is_empty() {
                continue;
            }
            ms.sort_by(f64::total_cmp);
            let at = |share: f64| ms[((ms.len() - 1) as f64 * share) as usize];
            println!("{part:>10} {:>7} {:>6.1} ms {:>6.1} ms {:>6.1} ms", ms.len(), at(0.5), at(0.99), at(1.0));
        }
    }
}

impl ApplicationHandler for App<'_> {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.running.is_some() {
            return;
        }
        let window = Arc::new(events.create_window(Window::default_attributes().with_title("Verdance")).unwrap());
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone()).unwrap();
        let gpu = Gpu::new(&instance, Some(&surface));
        let size = window.inner_size();
        let (width, height) = Quality::chosen().output_size((size.width.max(1), size.height.max(1)));
        let mut config = surface.get_default_config(&gpu.adapter, width, height).unwrap();
        config.format = config.format.add_srgb_suffix();
        surface.configure(&gpu.device, &config);
        let renderer = Renderer::new(&gpu, self.planet.clone(), (config.width, config.height), config.format);
        let hud = Hud::new(&gpu, config.format);
        self.running = Some(Running { window, surface, config, gpu, renderer, hud, last: Instant::now() });
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Focused(false) => self.capture_mouse(false),
            WindowEvent::Resized(s) if s.width > 0 && s.height > 0 => {
                let Some(r) = &mut self.running else { return };
                let size = Quality::chosen().output_size((s.width, s.height));
                (r.config.width, r.config.height) = size;
                r.surface.configure(&r.gpu.device, &r.config);
                r.renderer.resize(&r.gpu, size);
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
                        let Some(r) = &self.running else { return };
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
        if self.tour.is_some() && self.time > trip::DURATION {
            events.exit();
        }
        if let Some(r) = &self.running {
            r.window.request_redraw();
        }
    }
}
