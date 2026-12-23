//! The window, input and the frame loop. Rough stand-in: keyboard only.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::flight::{Controls, Flight};
use crate::gpu::Gpu;
use crate::planet::Planet;
use crate::renderer::Renderer;

struct Running {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    renderer: Renderer,
    last: Instant,
}

struct App {
    planet: Arc<Planet>,
    flight: Flight,
    keys: HashSet<KeyCode>,
    running: Option<Running>,
}

pub fn run() {
    let planet = Arc::new(Planet::new(1));
    let flight = Flight::new(&planet);
    let events = EventLoop::new().expect("no display to open a window on");
    events.set_control_flow(ControlFlow::Poll);
    events.run_app(&mut App { planet, flight, keys: HashSet::new(), running: None }).unwrap();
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
        self.running = Some(Running { window, surface, config, gpu, renderer, last: Instant::now() });
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(r) = &mut self.running else { return };
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Resized(s) if s.width > 0 && s.height > 0 => {
                (r.config.width, r.config.height) = (s.width, s.height);
                r.surface.configure(&r.gpu.device, &r.config);
                r.renderer.resize(&r.gpu, (s.width, s.height));
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(k) = event.physical_key {
                    match event.state {
                        ElementState::Pressed => self.keys.insert(k),
                        ElementState::Released => self.keys.remove(&k),
                    };
                }
            }
            WindowEvent::RedrawRequested => {
                let dt = r.last.elapsed().as_secs_f64().min(0.1);
                r.last = Instant::now();
                let axis = |a, b| self.keys.contains(&a) as i32 as f64 - self.keys.contains(&b) as i32 as f64;
                let controls = Controls {
                    forward: axis(KeyCode::KeyW, KeyCode::KeyS),
                    right: axis(KeyCode::KeyD, KeyCode::KeyA),
                    up: axis(KeyCode::Space, KeyCode::ShiftLeft),
                    yaw: axis(KeyCode::ArrowRight, KeyCode::ArrowLeft),
                    pitch: axis(KeyCode::ArrowUp, KeyCode::ArrowDown),
                    roll: axis(KeyCode::KeyE, KeyCode::KeyQ),
                };
                self.flight.update(&self.planet, &controls, dt);
                match r.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                        r.renderer.render(&r.gpu, &self.flight.view, &t.texture.create_view(&Default::default()));
                        r.gpu.queue.present(t);
                    }
                    wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                        r.surface.configure(&r.gpu.device, &r.config);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if let Some(r) = &self.running {
            r.window.request_redraw();
        }
    }
}
