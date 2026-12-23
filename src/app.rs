//! The window, input and the frame loop.

use std::sync::Arc;
use std::time::Instant;

use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

use crate::flight::{Ground, Player};
use crate::gpu::Gpu;
use crate::hud::Hud;
use crate::input::Input;
use crate::planet::Planet;
use crate::renderer::Renderer;
use crate::trip::Sun;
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

struct App {
    planet: Arc<Planet>,
    player: Player,
    sun: Sun,
    input: Input,
    /// The mouse steers while it is captured. Escape lets it go.
    captured: bool,
    time: f64,
    running: Option<Running>,
}

pub fn run() {
    let planet = Arc::new(Planet::new(1));
    let player = Player::in_orbit(&planet);
    let events = EventLoop::new().expect("no display to open a window on");
    events.set_control_flow(ControlFlow::Poll);
    let sun = Sun::new(&planet);
    let mut app = App { planet, player, sun, input: Input::new(), captured: false, time: 0.0, running: None };
    events.run_app(&mut app).unwrap();
}

impl App {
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
        let dt = r.last.elapsed().as_secs_f64().min(0.1);
        r.last = Instant::now();
        self.time += dt;
        let controls = self.input.poll(dt);
        let terrain = &r.renderer.terrain;
        let drawn = |dir| terrain.drawn_height(dir);
        let ground = Ground { planet: &self.planet, drawn: Some(&drawn) };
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
        match r.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                let output = t.texture.create_view(&Default::default());
                r.renderer.render(&r.gpu, &view, &output);
                r.hud.draw(&r.gpu, &output);
                r.gpu.queue.present(t);
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                r.surface.configure(&r.gpu.device, &r.config);
            }
            _ => {}
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.running.is_some() {
            return;
        }
        let window = Arc::new(events.create_window(Window::default_attributes().with_title("Verdance")).unwrap());
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone()).unwrap();
        let gpu = Gpu::new(&instance, Some(&surface));
        let size = window.inner_size();
        let mut config = surface.get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1)).unwrap();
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
                (r.config.width, r.config.height) = (s.width, s.height);
                r.surface.configure(&r.gpu.device, &r.config);
                r.renderer.resize(&r.gpu, (s.width, s.height));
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

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if let Some(r) = &self.running {
            r.window.request_redraw();
        }
    }
}
