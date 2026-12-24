//! Owns every pass and runs them in order.

use std::sync::Arc;
use std::time::Instant;

use bytemuck::{Pod, Zeroable};
use glam::{DQuat, DVec3, Mat4, Quat, Vec3, Vec4};

use crate::body::Ground;
use crate::clouds::{CloudShade, Clouds};
use crate::flight::SHIP;
use crate::forest::Forest;
use crate::gpu::{DEPTH_FORMAT, Gpu, HDR_FORMAT, both};
use crate::lander::Lander;
use crate::life::Life;
use crate::light::Light;
use crate::moon::Moon;
use crate::planet::{PLANET_RADIUS, Planet};
use crate::post::Post;
use crate::props::Props;
use crate::quality::Quality;
use crate::shadow::Shadow;
use crate::session::{note_card, timed};
use crate::ship::voyage::Carry;
use crate::ship::{self, Berth, Ship};
use crate::sky::{Haze, Sky, Tables};
use crate::smoke::Smoke;
use crate::storm::Rain;
use crate::terrain::Terrain;
use crate::trip::Sun;
use crate::view::View;
use crate::water::Water;

pub const SUN_ILLUMINANCE: f32 = 20.0;
pub const NEAR: f32 = 0.1;

/// Matches `Frame` in shaders/globals.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Frame {
    pub view_proj: Mat4,
    pub inv_view_proj: Mat4,
    pub prev_view_proj: Mat4,
    pub planet_center: Vec3,
    pub planet_radius: f32,
    pub sun_dir: Vec3,
    pub sun_illuminance: f32,
    pub eye_up: Vec3,
    pub eye_height: f32,
    pub eye_delta: Vec3,
    pub frame_index: u32,
    pub eye_wrapped: Vec3,
    pub time: f32,
    pub size: [f32; 2],
    pub jitter: [f32; 2],
    pub haze: [f32; 4],
    pub moon: [f32; 4],
    pub ember: [f32; 4],
    pub fire: [f32; 4],
    pub prev_near: Mat4,
    pub near: [f32; 4],
    pub storm: crate::storm::Now,
}

/// The frame uniform and air tables, bound as group 0 by every pipeline.
pub struct Globals {
    pub frame: Frame,
    /// The view this frame was built from, for work that needs f64.
    pub view: View,
    pub haze: Haze,
    pub moon: Moon,
    /// The burning world and its lake: planet space, and radius.
    pub ember: [(DVec3, f64); 2],
    pub air: Tables,
    pub buffer: wgpu::Buffer,
    pub layout: wgpu::BindGroupLayout,
    pub bind_group: wgpu::BindGroup,
}

pub struct Targets {
    /// The size the scene is drawn at, which may be smaller than the output.
    pub size: (u32, u32),
    pub hdr: wgpu::TextureView,
    pub depth: wgpu::TextureView,
}

impl Targets {
    pub fn new(gpu: &Gpu, size: (u32, u32)) -> Self {
        Self { size, hdr: gpu.target("hdr", size, HDR_FORMAT), depth: gpu.target("depth", size, DEPTH_FORMAT) }
    }
}

pub struct Renderer {
    pub globals: Globals,
    pub targets: Targets,
    pub terrain: Terrain,
    pub lander: Lander,
    pub ship: Ship,
    /// Objects of the program that uses this crate.
    pub props: Props,
    pub shadow: Shadow,
    pub forest: Forest,
    /// Leave plants out, for quick looks at the ground.
    pub bare: bool,
    pub water: Water,
    pub sky: Sky,
    pub clouds: Clouds,
    pub life: Life,
    pub light: Light,
    pub smoke: Smoke,
    pub rain: Rain,
    pub post: Post,
    /// One pixel, for `keep_at_hand`.
    corner: Targets,
    planet: Arc<Planet>,
    quality: Quality,
    output_size: (u32, u32),
    previous: Option<(View, Mat4, Option<Carry>)>,
    /// Set by `bench` to time each pass on its own. Slower, because the card runs dry between passes.
    pub probe: Option<Probe>,
}

/// Milliseconds spent on each part of the frames drawn while it was set.
#[derive(Default)]
pub struct Probe {
    pub gpu: Vec<(String, f64)>,
    pub cpu: Vec<(String, f64)>,
    since: Option<Instant>,
    /// Leave the graphics card alone and only time the processor.
    pub whole: bool,
    /// Radius of each shadow map drawn, metres.
    pub maps: Vec<f64>,
}

impl Probe {
    /// Note the time spent here since the last note.
    fn cpu(probe: &mut Option<Probe>, name: &str) {
        let Some(p) = probe else { return };
        if let Some(since) = p.since {
            p.cpu.push((name.into(), since.elapsed().as_secs_f64() * 1e3));
        }
        p.since = Some(Instant::now());
    }

    /// Send off what has been recorded so far and wait until the card has drawn it.
    fn gpu(probe: &mut Option<Probe>, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, name: &str) {
        Self::cpu(probe, "encode");
        let Some(p) = probe.as_mut().filter(|p| !p.whole) else { return };
        let part = std::mem::replace(encoder, gpu.device.create_command_encoder(&Default::default())).finish();
        let start = Instant::now();
        gpu.queue.submit([part]);
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        p.gpu.push((name.into(), start.elapsed().as_secs_f64() * 1e3));
        p.since = Some(Instant::now());
    }
}

/// What `Renderer::use_part` goes through: things that are lit, that cast shadows, and that lie over the picture.
const LIT: usize = 7;
const DARK: usize = 5;
pub const PARTS: usize = LIT + DARK + 4;
const NAMES: [&str; PARTS] = [
    "plants", "birds and drift", "lander", "ship", "props", "moon, ember and rocks", "water", "plants' shadows", "lander's shadow", "ship's shadow",
    "props' shadows", "rocks' shadows", "smoke", "rain", "light in the air", "ship's frost",
];

impl Renderer {
    /// `size` and `output` describe the picture handed to `render`.
    pub fn new(gpu: &Gpu, planet: Arc<Planet>, size: (u32, u32), output: wgpu::TextureFormat) -> Self {
        let mut new = Self::for_orbit(gpu, planet, size, output);
        gpu.finish();
        new.warm_up(gpu, output);
        new
    }

    /// Only what the view from orbit needs. The rest is missing from the picture until `Gpu::all_made`.
    pub fn for_orbit(gpu: &Gpu, planet: Arc<Planet>, size: (u32, u32), output: wgpu::TextureFormat) -> Self {
        let quality = Quality::chosen(gpu);
        let globals = Globals::new(gpu, &planet);
        let targets = Targets::new(gpu, quality.drawn_size(size));
        let shade = CloudShade::new(gpu);
        let shadow = Shadow::new(gpu, &quality, &shade);
        let (g, t, s) = (&globals, &targets, &shadow);
        // Most of the wait is for the graphics driver to translate shaders, one thread each.
        let (clouds, terrain, lander, ship, props, forest, sky, life, light, smoke, post) = std::thread::scope(|threads| {
            let clouds = threads.spawn(|| timed("clouds", || Clouds::new(gpu, g, t, shade, planet.site())));
            let terrain = threads.spawn(|| timed("terrain", || {
                let (mut terrain, water) = both(|| Terrain::new(gpu, g, s, planet.clone()), || Water::begin(gpu, g, s, &planet.shelf_shader()));
                for body in &Sun::bodies(planet.clone()).list()[1..SHIP] {
                    terrain.add(gpu, body.clone());
                }
                let water = Water::new(gpu, t, &terrain, water);
                (terrain, water)
            }));
            let lander = threads.spawn(|| timed("lander", || Lander::new(gpu, g, s)));
            let sun = Sun::new(&planet).at(0.0);
            let berth = Berth::new(&planet, sun);
            let map = planet.clone();
            let ship = threads.spawn(move || timed("ship", || Ship::new(gpu, g, s, map, berth, sun)));
            let props = threads.spawn(|| timed("props", || Props::new(gpu, g, s)));
            let forest = threads.spawn(|| timed("forest", || Forest::new(gpu, g, s, planet.clone())));
            let sky = threads.spawn(|| timed("sky", || Sky::new(gpu, g, t, s)));
            let life = threads.spawn(|| timed("life", || Life::new(gpu, g, s, &planet)));
            let light = threads.spawn(|| timed("light", || Light::new(gpu, g, t, s, quality)));
            let smoke = threads.spawn(|| timed("smoke", || Smoke::new(gpu, g, t)));
            let post = threads.spawn(|| timed("post", || Post::new(gpu, g, t, (quality.picture_size(size), size), output)));
            macro_rules! join {
                ($($part:ident),*) => { ($($part.join().expect("a part of the scene could not be made")),*) };
            }
            join!(clouds, terrain, lander, ship, props, forest, sky, life, light, smoke, post)
        });
        let (terrain, water) = terrain;
        let rain = Rain::new(gpu, g, t);
        Self {
            lander,
            ship,
            props,
            bare: false,
            forest,
            water,
            terrain,
            sky,
            clouds,
            life,
            light,
            rain,
            smoke,
            post,
            shadow,
            globals,
            targets,
            planet,
            corner: Targets::new(gpu, (1, 1)),
            quality,
            output_size: size,
            previous: None,
            probe: None,
        }
    }

    /// Draw a frame from the landing spot into nothing, among a few trees, because that uses
    /// everything there is.
    /// Graphics drivers finish a pipeline or make room for a texture when it is first used, and
    /// that would otherwise stall the way down.
    fn warm_up(&mut self, gpu: &Gpu, output: wgpu::TextureFormat) {
        let site = *self.planet.site();
        let eye = site.landing * (PLANET_RADIUS + self.planet.height(site.landing, 0.0) + 2.0);
        let view = View {
            eye,
            rotation: View::look_at(eye, site.landmark * (PLANET_RADIUS + 1000.0), site.landing),
            fov_y: 1.0,
            sun_dir: Sun::new(&self.planet).at(0.0).as_vec3(),
            time: 0.0,
        };
        let nowhere = gpu.target("warm up", self.output_size, output);
        let bare = std::mem::replace(&mut self.bare, true);
        self.forest.sample(gpu, eye);
        self.render(gpu, &view, &nowhere);
        self.forest.clear();
        self.bare = bare;
        self.cut();
        // No wait: the graphics card gets on with it while the first view loads.
    }

    /// The next frame has nothing to do with the last one.
    pub fn cut(&mut self) {
        self.previous = None;
        self.post.cut = true;
        self.clouds.start_over();
    }

    /// Everything that decides how good the picture is, in words.
    pub fn settings(&self) -> String {
        let (picture, drawn) = (self.quality.picture_size(self.output_size), self.targets.size);
        format!(
            "picture {}x{}, scene drawn at {}x{} (scale {}), clouds {}, shadows {} x {}, {:?}",
            picture.0, picture.1, drawn.0, drawn.1, self.quality.render_scale, self.clouds.settings(),
            self.quality.shadow_levels, self.quality.shadow_resolution, self.quality
        )
    }

    pub fn resize(&mut self, gpu: &Gpu, size: (u32, u32)) {
        if size == self.output_size || size.0 == 0 || size.1 == 0 {
            return;
        }
        self.output_size = size;
        self.make_targets(gpu);
    }

    pub fn output_size(&self) -> (u32, u32) {
        self.output_size
    }

    /// Draw the scene at this share of the output's size, and let the temporal filter make up the rest.
    pub fn set_scale(&mut self, gpu: &Gpu, scale: f32) {
        self.quality.render_scale = scale;
        if self.quality.drawn_size(self.output_size) != self.targets.size {
            self.make_targets(gpu);
        }
    }

    fn make_targets(&mut self, gpu: &Gpu) {
        let size = self.output_size;
        self.targets = Targets::new(gpu, self.quality.drawn_size(size));
        let t = &self.targets;
        self.forest.resize(gpu, t);
        self.water.resize(gpu, t);
        self.sky.resize(gpu, t);
        self.clouds.resize(gpu, t);
        self.light.resize(gpu, t);
        self.smoke.resize(gpu, t);
        self.rain.resize(gpu, t);
        self.post.resize(gpu, t, (self.quality.picture_size(size), size));
    }

    /// Average `samples` frames of a frozen moment into one clean picture.
    pub fn render_still(&mut self, gpu: &Gpu, view: &View, samples: u32, output: &wgpu::TextureView) {
        self.shadow.redraw_all = true;
        for i in 1..=samples {
            self.post.still = i;
            self.render(gpu, view, output);
        }
        self.post.still = 0;
        self.shadow.redraw_all = false;
    }

    /// Ask for everything this view needs. Returns true once nothing is left to load.
    pub fn stream(&mut self, gpu: &Gpu, view: &View) -> bool {
        let ground = self.terrain.update(gpu, view, self.targets.size);
        let plants = self.bare || self.forest.stream(gpu, view);
        let ship = self.ship.load(gpu, view.eye);
        ground && plants && ship
    }

    pub fn render(&mut self, gpu: &Gpu, view: &View, output: &wgpu::TextureView) -> wgpu::SubmissionIndex {
        let mut probe = self.probe.take();
        Probe::cpu(&mut probe, "between frames");
        self.terrain.update(gpu, view, self.targets.size);
        Probe::cpu(&mut probe, "stream ground");
        if !self.bare {
            self.forest.stream(gpu, view);
        }
        Probe::cpu(&mut probe, "stream plants");
        self.ship.load(gpu, view.eye);
        self.update_globals(gpu, view);
        let (ground, up) = self.ship.clearance(view.eye).unwrap_or_else(|| self.terrain.clearance(view.eye));
        self.shadow.glows = self.forest.glows(view.eye);
        self.shadow.glows.extend(self.ship.glows(view.eye));
        self.shadow.indoors = self.ship.indoors(view.eye);
        self.shadow.carry = self.ship.carry(view.eye);
        self.props.place(&mut self.shadow);
        let cascades = self.shadow.update(gpu, &self.globals, ground.max(0.0), up);
        self.post.sunlit = self.ship.near(view.eye);
        self.light.update(gpu, &self.globals, &self.planet);
        self.lander.update(gpu, view);
        self.ship.update(gpu, &self.globals);
        self.props.update(gpu, &self.globals, &cascades);
        self.life.update(gpu, &self.globals, &self.planet);
        Probe::cpu(&mut probe, "update");
        let (g, t) = (&self.globals, &self.targets);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let apart = probe.as_ref().is_some_and(|p| !p.whole);
        if let Some(p) = &mut probe {
            p.maps = cascades.iter().map(|c| c.radius).collect();
        }
        // An empty hand-in, to know what the waiting itself costs.
        Probe::gpu(&mut probe, gpu, &mut encoder, "nothing");
        self.keep_at_hand(&mut encoder);
        Probe::gpu(&mut probe, gpu, &mut encoder, "kept at hand");
        self.sky.prepare(g, &mut encoder);
        Probe::gpu(&mut probe, gpu, &mut encoder, "sky tables");
        self.clouds.prepare(gpu, g, &mut encoder);
        Probe::gpu(&mut probe, gpu, &mut encoder, "cloud shade");
        self.forest.cull(gpu, g, t, &mut encoder);
        self.forest.cull_shadows(gpu, g, &cascades, &mut encoder);
        Probe::gpu(&mut probe, gpu, &mut encoder, "plant culling");
        for cascade in &cascades {
            let mut pass = self.shadow.begin(g, &mut encoder, cascade, true);
            self.terrain.draw_shadow(&mut pass, cascade);
            self.lander.draw_shadow(&mut pass, cascade);
            self.ship.draw_shadow(&mut pass, cascade);
            self.props.draw_shadow(&mut pass, cascade);
            if apart {
                drop(pass);
                Probe::gpu(&mut probe, gpu, &mut encoder, &format!("ground shadow {:.0} m", cascade.radius));
                for part in 0..3 {
                    let mut pass = self.shadow.begin(g, &mut encoder, cascade, false);
                    self.forest.draw_shadow_part(&mut pass, cascade, part);
                    drop(pass);
                    let name = ["trunk", "leaf", "far tree"][part];
                    Probe::gpu(&mut probe, gpu, &mut encoder, &format!("{name} shadow {:.0} m", cascade.radius));
                }
            } else {
                self.forest.draw_shadow(&mut pass, cascade);
            }
        }
        {
            let mut pass = opaque_pass(&mut encoder, t, true);
            if apart {
                // Nearer and further plants are told apart, at the price of an extra pass.
                self.forest.draw_part(g, &self.shadow, &mut pass, 0..2);
                drop(pass);
                Probe::gpu(&mut probe, gpu, &mut encoder, "near plants");
                pass = opaque_pass(&mut encoder, t, false);
                self.forest.draw_part(g, &self.shadow, &mut pass, 2..3);
                drop(pass);
                Probe::gpu(&mut probe, gpu, &mut encoder, "far plants");
                pass = opaque_pass(&mut encoder, t, false);
            } else {
                self.forest.draw(g, &self.shadow, &mut pass);
            }
            self.terrain.draw(g, &self.shadow, &mut pass);
            self.lander.draw(&self.shadow, g, &mut pass);
            self.ship.draw(&self.shadow, g, &mut pass);
            self.props.draw(&self.shadow, g, &mut pass);
            self.life.draw(g, &self.shadow, &mut pass);
        }
        Probe::gpu(&mut probe, gpu, &mut encoder, "ground");
        self.light.draw_occlusion(g, t, &mut encoder);
        Probe::gpu(&mut probe, gpu, &mut encoder, "occlusion");
        self.water.draw(g, t, &self.shadow, &self.terrain, &mut encoder);
        Probe::gpu(&mut probe, gpu, &mut encoder, "water");
        self.sky.draw(g, t, &self.shadow, &mut encoder);
        Probe::gpu(&mut probe, gpu, &mut encoder, "sky");
        self.clouds.draw(gpu, g, t, &mut encoder);
        Probe::gpu(&mut probe, gpu, &mut encoder, "clouds");
        self.light.draw(g, t, &self.shadow, &mut encoder);
        self.smoke.draw(g, t, ground, &mut encoder);
        self.rain.draw(g, t, &mut encoder);
        self.ship.draw_frost(gpu, g, t, &mut encoder);
        self.life.draw_drift(g, t, &self.shadow, &mut encoder);
        Probe::gpu(&mut probe, gpu, &mut encoder, "mist");
        self.post.draw(gpu, g, &mut encoder, output, |e, part| Probe::gpu(&mut probe, gpu, e, part));
        let sent = gpu.queue.submit([encoder.finish()]);
        Probe::cpu(&mut probe, "hand in");
        self.probe = probe;
        sent.expect("something was handed in")
    }

    /// Use whatever may go undrawn for a while, down to a single corner that covers no pixel.
    /// Metal drivers put memory away that no frame has used for some seconds, and bringing the
    /// plants back held the way down for a quarter of a second, in whichever pass came first.
    fn keep_at_hand(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = opaque_pass(encoder, &self.corner, true);
        pass.set_bind_group(0, &self.globals.bind_group, &[]);
        pass.set_bind_group(1, &self.shadow.bind_group, &[]);
        (0..LIT).for_each(|n| self.touch(n, &mut pass));
    }

    fn touch(&self, n: usize, pass: &mut wgpu::RenderPass<'_>) {
        match n {
            0 => self.forest.touch(pass),
            1 => self.life.touch(pass),
            2 => self.lander.touch(pass),
            3 => self.ship.touch(pass),
            4 => self.props.touch(pass),
            5 => self.terrain.touch(pass),
            _ => self.water.touch(&self.terrain, pass),
        }
    }

    /// Draw with one of the `PARTS` where nobody sees it, if it is made. A driver may put the last touch to a pipeline only
    /// then, and that held the way down for a fifth of a second at the first trees.
    pub fn use_part(&self, gpu: &Gpu, n: usize) {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        if n < LIT {
            let mut pass = opaque_pass(&mut encoder, &self.corner, true);
            pass.set_bind_group(0, &self.globals.bind_group, &[]);
            pass.set_bind_group(1, &self.shadow.bind_group, &[]);
            self.touch(n, &mut pass);
        } else if n < LIT + DARK {
            let mut pass = self.shadow.corner(&self.globals, &mut encoder);
            match n - LIT {
                0 => self.forest.touch_shadows(&mut pass),
                1 => self.lander.touch_shadow(&mut pass),
                2 => self.ship.touch_shadow(&mut pass),
                3 => self.props.touch_shadow(&mut pass),
                _ => self.terrain.rocks.touch_shadow(&mut pass),
            }
        } else {
            let mut pass = color_pass(&mut encoder, "corner", &self.corner.hdr, wgpu::LoadOp::Load);
            pass.set_bind_group(0, &self.globals.bind_group, &[]);
            match n - LIT - DARK {
                0 => self.smoke.touch(&mut pass),
                1 => self.rain.touch(&mut pass),
                2 => self.light.touch(&self.shadow, &mut pass),
                _ => self.ship.touch_frost(gpu, &self.targets, &mut pass),
            }
        }
        gpu.queue.submit([encoder.finish()]);
        note_card(&gpu.queue, move || format!("first use: {}", NAMES[n]));
    }

    fn update_globals(&mut self, gpu: &Gpu, view: &View) {
        let (w, h) = self.targets.size;
        let rotation = Mat4::from_quat(Quat::from_xyzw(
            view.rotation.x as f32,
            view.rotation.y as f32,
            view.rotation.z as f32,
            view.rotation.w as f32,
        ));
        let proj = projection(view.fov_y, w as f32 / h as f32);
        // Every frame looks through a slightly different point of each pixel; `post` gathers them.
        let still = proj * rotation.transpose();
        let index = self.globals.frame.frame_index.wrapping_add(1);
        let sample = if self.post.still > 0 { self.post.still } else { index % 16 + 1 };
        let jitter = [(halton(sample, 2) * 2.0 - 1.0) / w as f32, (halton(sample, 3) * 2.0 - 1.0) / h as f32];
        let view_proj = Mat4::from_translation(Vec3::new(jitter[0], jitter[1], 0.0)) * still;
        let carry = self.ship.carry(view.eye);
        let (prev_eye, prev_view_proj, prev_carry) = self.previous.map_or((view.eye, still, carry), |(v, m, c)| (v.eye, m, c));
        let step = self.previous.map_or(0.0, |(v, ..)| view.time - v.time);
        self.previous = Some((*view, still, carry));
        // What is close by has gone along with a ship under way since the last frame, and turned with it.
        let mut prev_near = prev_view_proj;
        if carry.is_some() || prev_carry.is_some() {
            let turn = |c: Option<Carry>| c.map_or(DQuat::IDENTITY, |c| c.turn());
            let aboard = carry.map_or(view.eye, |c| c.back(view.eye));
            let was = prev_carry.map_or(aboard, |c| c.out(aboard)) - prev_eye;
            let turned = turn(prev_carry) * turn(carry).inverse();
            prev_near = prev_view_proj * Mat4::from_rotation_translation(turned.as_quat(), was.as_vec3());
        }
        let wrap = |v: f64| v.rem_euclid(4096.0);
        let e = view.eye;
        let relative = |(at, wide): (DVec3, f64)| (at - e).as_vec3().extend(wide as f32).to_array();
        self.globals.view = *view;
        self.globals.frame = Frame {
            view_proj,
            inv_view_proj: unproject(view.fov_y, w as f32 / h as f32, rotation, jitter),
            prev_view_proj,
            planet_center: (-e).as_vec3(),
            planet_radius: PLANET_RADIUS as f32,
            sun_dir: view.sun_dir,
            sun_illuminance: SUN_ILLUMINANCE,
            eye_up: e.normalize().as_vec3(),
            eye_height: (e.length() - PLANET_RADIUS) as f32,
            eye_delta: (e - prev_eye).as_vec3(),
            frame_index: index,
            eye_wrapped: DVec3::new(wrap(e.x), wrap(e.y), wrap(e.z)).as_vec3(),
            time: view.time as f32,
            size: [w as f32, h as f32],
            jitter,
            haze: self.globals.haze.uniform(),
            moon: self.globals.moon.uniform(e),
            ember: relative(self.globals.ember[0]),
            fire: relative(self.globals.ember[1]),
            prev_near,
            near: [if carry.is_some() { ship::NEARBY as f32 } else { 0.0 }, 0.0, 0.0, 0.0],
            storm: crate::storm::Now::at(view, e - prev_eye, step),
        };
        gpu.queue.write_buffer(&self.globals.buffer, 0, bytemuck::bytes_of(&self.globals.frame));
    }
}

impl Globals {
    pub fn new(gpu: &Gpu, planet: &Planet) -> Self {
        let ember = Sun::ember(planet);
        let air = Tables::new(gpu);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame"),
            size: size_of::<Frame>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let frame = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame"),
            entries: &[&[frame], &Tables::layout_entries()[..]].concat(),
        });
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame"),
            layout: &layout,
            entries: &[
                &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
                &air.entries()[..],
            ]
            .concat(),
        });
        let view = View {
            eye: DVec3::Y * PLANET_RADIUS * 2.0,
            rotation: Default::default(),
            fov_y: 1.0,
            sun_dir: Vec3::Y,
            time: 0.0,
        };
        Self {
            frame: Zeroable::zeroed(),
            view,
            haze: Haze::for_planet(planet),
            moon: Moon::new(planet),
            ember: [(ember.center(), ember.radius()), (ember.fire(), crate::ember::LAKE)],
            air,
            buffer,
            layout,
            bind_group,
        }
    }
}

/// Trees, ground, lander and props go here, into an empty picture or on top of what is there.
fn opaque_pass<'e>(encoder: &'e mut wgpu::CommandEncoder, t: &Targets, clear: bool) -> wgpu::RenderPass<'e> {
    let store = wgpu::StoreOp::Store;
    let (color, depth) = if clear {
        (wgpu::LoadOp::Clear(wgpu::Color::BLACK), wgpu::LoadOp::Clear(0.0))
    } else {
        (wgpu::LoadOp::Load, wgpu::LoadOp::Load)
    };
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("opaque"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &t.hdr,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: color, store },
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: &t.depth,
            depth_ops: Some(wgpu::Operations { load: depth, store }),
            stencil_ops: None,
        }),
        ..Default::default()
    })
}

/// Reversed depth with no far plane: 1 at `NEAR`, 0 at infinity.
fn projection(fov_y: f32, aspect: f32) -> Mat4 {
    let f = 1.0 / (fov_y * 0.5).tan();
    Mat4::from_cols(Vec4::X * f / aspect, Vec4::Y * f, -Vec4::W, Vec4::Z * NEAR)
}

/// The inverse of `projection` after turning the world by `rotation` and shifting the picture by `jitter`, put together
/// from exact parts. Inverting the whole matrix leaves rounding errors about as large as the depth of things hundreds
/// of kilometres away, and their distance would be wrong by a different amount in every frame.
fn unproject(fov_y: f32, aspect: f32, rotation: Mat4, jitter: [f32; 2]) -> Mat4 {
    let f = 1.0 / (fov_y * 0.5).tan();
    rotation
        * Mat4::from_cols(Vec4::X * aspect / f, Vec4::Y / f, Vec4::W / NEAR, -Vec4::Z)
        * Mat4::from_translation(Vec3::new(-jitter[0], -jitter[1], 0.0))
}

/// Evenly spread points in 0..1.
fn halton(mut i: u32, base: u32) -> f32 {
    let (mut f, mut r) = (1.0, 0.0);
    while i > 0 {
        f /= base as f32;
        r += f * (i % base) as f32;
        i /= base;
    }
    r
}

/// A pass that writes one colour target and no depth.
pub fn color_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
        })],
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn far_things_keep_their_distance_when_read_back_from_depth() {
        for step in 0..200 {
            let turn = Quat::from_euler(glam::EulerRot::YXZ, 0.7 + step as f32 * 1e-3, -1.1 + step as f32 * 7e-4, 0.3);
            let rotation = Mat4::from_quat(turn);
            let jitter = [(step % 7) as f32 * 1e-4 - 3e-4, (step % 5) as f32 * 1e-4 - 2e-4];
            let shift = Mat4::from_translation(Vec3::new(jitter[0], jitter[1], 0.0));
            let there = shift * projection(1.0, 1.6) * rotation.transpose();
            let back = unproject(1.0, 1.6, rotation, jitter);
            for away in [10.0, 1e4, 6e5, 3e6, 2e8] {
                let pos = turn * (Vec3::new(0.3, 0.2, -1.0) * away);
                let clip = there * pos.extend(1.0);
                let ndc = clip.truncate() / clip.w;
                let p = back * ndc.extend(1.0);
                let error = (p.truncate() / p.w).distance(pos) / away;
                assert!(error < 1e-4, "{away} m away: wrong by {:.3} %", error * 100.0);
            }
        }
    }
}
