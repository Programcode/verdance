//! The great ship: it hangs still over the coast of the landmark, high above the air.
//!
//! Places inside are in metres on the ship's own axes, see `build`. Its origin is on the deck of the landing bay.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::sync::mpsc::{Receiver, channel};

use bytemuck::{Pod, Zeroable};
use glam::{DAffine3, DMat3, DQuat, DVec3, Mat3, Vec3, dvec3, vec3};

use rayon::prelude::*;

use crate::gpu::{DEPTH_FORMAT, Gpu, HDR_FORMAT, Later, OVER_BACKGROUND, texture_entry};
use crate::planet::{PLANET_RADIUS, Planet};
use crate::renderer::{Globals, Targets, color_pass};
use crate::shadow::{self, Cascade, Glow, Shadow};
use crate::terrain::side_planes;

pub mod build;
pub mod design;
pub mod hull;
mod lamps;
pub mod lift;
mod moving;
pub mod voyage;

use build::{Build, Size, Skin};
use lamps::Light;
use voyage::Carry;
use moving::Mover;

/// Metres above the sea.
const HEIGHT: f64 = 620_000.0;
/// Metres along the ground from the landmark to the point under the ship.
const ASIDE: f64 = 640_000.0;

/// Where the ship is, and how it lies.
#[derive(Clone, Copy, Debug)]
pub struct Berth {
    /// The ship's origin in planet space.
    pub position: DVec3,
    /// Ship's axes to planet space.
    pub rotation: DQuat,
    /// The landmark that the windows look at.
    pub coast: DVec3,
}

impl Berth {
    /// Past the landmark seen from the landing, and a little away from the sun. The ship is rolled so that its tall
    /// windows look down at the coast, with the edge of the planet above it. That also lets the low sun in.
    pub fn new(planet: &Planet, sun: DVec3) -> Self {
        let site = planet.site();
        let horn = site.landmark;
        let onward = (site.landmark - site.landing).reject_from(horn).normalize();
        let shade = -(sun.reject_from(horn) - onward * sun.reject_from(horn).dot(onward)).normalize();
        let way = (onward * 0.80 + shade * 0.60).normalize();
        let arc = ASIDE / PLANET_RADIUS;
        let up = horn * arc.cos() + way * arc.sin();
        let position = up * (PLANET_RADIUS + HEIGHT);
        let coast = (horn * PLANET_RADIUS - position).normalize();
        // Aim between the coast and the planet's edge, and a little towards the sun.
        let edge = -(PLANET_RADIUS / position.length()).acos();
        let flat = coast.reject_from(up).normalize();
        let flat = (flat + sun.reject_from(up).normalize() * 0.33).normalize();
        let down = coast.dot(up).asin() * 0.95 + edge * 0.05;
        let out = flat * down.cos() + up * down.sin();
        let along = out.cross(up).normalize();
        let roof = along.cross(out);
        Self { position, coast: horn * PLANET_RADIUS, rotation: DQuat::from_mat3(&DMat3::from_cols(out, roof, along)) }
    }

    /// Over another world, in the same way: beside its landmark, windows down at it and a little towards the sun.
    pub fn over(world: &dyn crate::body::Ground, sun: DVec3) -> Self {
        let mark = world.landmark();
        let radius = world.radius();
        // From as high as it takes to see a good part of it at once.
        let (height, aside) = (radius * 0.27, radius * 0.30);
        let side = mark.cross(sun).normalize();
        let shade = -sun.reject_from(mark).normalize();
        let way = (shade * 0.5 + side * 0.87).normalize();
        let arc = aside / radius;
        let up = mark * arc.cos() + way * arc.sin();
        let position = up * (radius + height);
        let coast = (mark * radius - position).normalize();
        let flat = coast.reject_from(up).normalize();
        let flat = (flat + sun.reject_from(up).normalize() * 0.33).normalize();
        let down = coast.dot(up).asin() * 0.9;
        let out = flat * down.cos() + up * down.sin();
        let along = out.cross(up).normalize();
        let rotation = DQuat::from_mat3(&DMat3::from_cols(out, along.cross(out), along));
        Self { position: world.center() + position, coast: world.center() + mark * radius, rotation }
    }

    /// Planet space to the ship's own axes.
    pub fn inside(&self, position: DVec3) -> DVec3 {
        self.rotation.inverse() * (position - self.position)
    }

    /// The ship's own axes to planet space.
    pub fn outside(&self, place: DVec3) -> DVec3 {
        self.position + self.rotation * place
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    pos: [f32; 3],
    normal: [i8; 4],
    /// Colour and roughness.
    paint: [u8; 4],
    /// Metal, glow, skin, and the way it moves with the way its light beats.
    finish: [u8; 4],
    /// Light from lamps that reaches this spot, and how much of the sky's. Then what comes in through the openings of the
    /// rooms: from the world outside, and from the sun on the decks.
    light: [u16; 4],
    day: [u16; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    /// Rows of the rotation, with the eye-relative position in w.
    rows: [[f32; 4]; 3],
    panes: [[f32; 4]; 2],
    /// The lamp that is giving up: where it is, and its light now.
    failing: [f32; 4],
    /// Rounds of the wave of lamps and of the beacons, 0 to 1. Then the strength of the failing lamp.
    beats: [f32; 4],
    /// How hard the engines push, and the jets at the bow.
    drive: [f32; 4],
    /// Rows that put every moving part in its place.
    movers: [[[f32; 4]; 3]; moving::COUNT],
    /// Light from the world outside, as `lamps::PLANET`, and how strongly the sun shines in. Then that world: its centre
    /// relative to the eye, and its radius.
    day: [f32; 4],
    world: [f32; 4],
}

type Packed = (Vec<Vertex>, Vec<u32>, Vec<Part>);

/// What the ship is doing, as far as drawing it goes.
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    /// How far the lift and the car are on their way out, in seconds. See `lift`.
    pub lifts: [f64; 2],
    /// Where it is and how it lies, once it has left its first berth.
    pub now: Option<Berth>,
    /// 0 to 1: how hard the engines push, and the jets at the bow that stop it.
    pub thrust: f64,
    pub brake: f64,
    /// How far the wheel at the helm is turned, radians.
    pub wheel: f64,
    /// The worlds it is between, by their places in `Bodies::list`, and how far it has come from one to the other, 0 to 1.
    pub from: usize,
    pub to: usize,
    pub along: f64,
}

impl State {
    /// Somewhere on the way from one world to another.
    pub fn under_way(course: &voyage::Course, time: f64) -> Self {
        Self {
            now: Some(course.pose(time)),
            thrust: course.thrust(time),
            brake: course.brake(time),
            wheel: course.helm(time) * 2.4,
            from: course.from,
            to: course.to,
            along: course.along(time),
            ..Default::default()
        }
    }

    /// Between two moments, `t` from 0 to 1.
    pub fn lerp(&self, next: &State, t: f64) -> Self {
        let between = |a: f64, b: f64| a + (b - a) * t;
        let now = match (self.now, next.now) {
            (Some(a), Some(b)) => Some(Berth { position: a.position.lerp(b.position, t), rotation: a.rotation.slerp(b.rotation, t), ..a }),
            _ => self.now,
        };
        Self {
            lifts: [0, 1].map(|i| between(self.lifts[i], next.lifts[i])),
            now,
            thrust: between(self.thrust, next.thrust),
            brake: between(self.brake, next.brake),
            wheel: between(self.wheel, next.wheel),
            along: if self.to == next.to { between(self.along, next.along) } else { self.along },
            ..*self
        }
    }
}

/// Triangles that are drawn or left out together.
struct Part {
    size: Size,
    mover: Mover,
    middle: Vec3,
    radius: f32,
    indices: std::ops::Range<u32>,
}

pub struct Ship {
    /// Where it is now, and where it lay at first.
    pub berth: Berth,
    home: Berth,
    state: State,
    parts: Vec<Part>,
    seen: Vec<std::ops::Range<u32>>,
    /// The shape while it is still being worked out, and then on the graphics card: corners and triangles.
    making: Option<Receiver<Packed>>,
    made: Option<[wgpu::Buffer; 2]>,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    /// The hull, its shadow, the light it is from afar, and frost.
    pipelines: Later<[wgpu::RenderPipeline; 4]>,
    frost_layout: wgpu::BindGroupLayout,
    /// Where the moving parts are in this frame.
    places: [DAffine3; moving::COUNT],
    /// Metres from the eye to the ship's origin, and whether a world stands between.
    away: f64,
    hidden: bool,
}

/// Its shape does not depend on the planet, so everything shares one.
static BUILT: LazyLock<Build> = LazyLock::new(design::build);

/// Beyond this only its light is drawn. That shows from every world.
const FARTHEST: f64 = 3.0e6;
/// Within this distance shadows are made for the ship.
pub const NEARBY: f64 = 40_000.0;
/// The same for the frost at the engines. How many flakes of it there are at most.
const FROST_RANGE: f64 = 9_000.0;
const FROST: u32 = 5 * 22;
/// The same for the engines at work and the jets at the bow.
const JETS: u32 = 9 * 22;

impl Ship {
    pub fn new(gpu: &Gpu, globals: &Globals, shadow: &Shadow, planet: Arc<Planet>, berth: Berth, sun: DVec3) -> Self {
        // Nobody sees the ship in the first minute, so the start does not wait for it.
        let (send, making) = channel();
        let sun = (berth.rotation.inverse() * sun).as_vec3();
        let down = (berth.rotation.inverse() * -berth.position.normalize()).as_vec3();
        std::thread::spawn(move || {
            let build = &*BUILT;
            // Two threads of its own leave the rest to the ground and the plants of the first view.
            let threads = rayon::ThreadPoolBuilder::new().num_threads(2).build().expect("no threads for the ship's lamps");
            let light = threads.install(|| lamps::bake(build, sun, down));
            let map = threads.install(|| little_map(build, &planet, &berth));
            send.send(pack(build, &light, &map)).ok();
        });
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ship"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let uniform = buffer(gpu, "ship place", bytemuck::bytes_of(&Uniform::zeroed()), wgpu::BufferUsages::UNIFORM);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ship"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let frost_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ship frost"),
            entries: &[texture_entry(0, wgpu::TextureSampleType::Depth)],
        });
        let groups = [&globals.layout, &shadow.layout, &shadow.caster_layout, &layout, &frost_layout].map(Clone::clone);
        let pipelines = gpu.later(move |gpu| {
            let device = &gpu.device;
            let [globals, lit_group, dark, own, depth] = &groups;
            let pipeline = |label, group, module: &wgpu::ShaderModule, attributes: &[wgpu::VertexAttribute], depth, fragment| {
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some(label),
                    bind_group_layouts: &[Some(globals), Some(group), Some(own)],
                    ..Default::default()
                });
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module,
                        entry_point: Some("vs"),
                        compilation_options: Default::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: size_of::<Vertex>() as u64,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes,
                        })],
                    },
                    primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
                    depth_stencil: Some(depth),
                    multisample: Default::default(),
                    fragment,
                    multiview_mask: None,
                    cache: None,
                })
            };
            let lit = gpu.shader_parts("ship", &[shadow::WGSL, shadow::SOLID_WGSL, include_str!("../shaders/ship.wgsl")]);
            let cold = gpu.shader_parts("ship frost", &[include_str!("../shaders/ship_frost.wgsl")]);
            let flat = gpu.shader_parts("ship shadow", &[shadow::CASTER_WGSL, include_str!("../shaders/ship_shadow.wgsl")]);
            let nearest = wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            };
            let all = wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4, 2 => Unorm8x4, 3 => Uint8x4, 4 => Unorm16x4, 5 => Unorm16x2];
            let target = wgpu::FragmentState {
                module: &lit,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(HDR_FORMAT.into())],
            };
            let spark_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("ship spark"),
                bind_group_layouts: &[Some(globals), Some(lit_group), Some(own)],
                ..Default::default()
            });
            let spark = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("ship spark"),
                layout: Some(&spark_layout),
                vertex: wgpu::VertexState { module: &lit, entry_point: Some("spark_vs"), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
                depth_stencil: Some(nearest.clone()),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &lit,
                    entry_point: Some("spark_fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR_FORMAT,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
                            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
            let frost_groups = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("ship frost"),
                bind_group_layouts: &[Some(globals), Some(depth), Some(own)],
                ..Default::default()
            });
            let frost = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("ship frost"),
                layout: Some(&frost_groups),
                vertex: wgpu::VertexState { module: &cold, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &cold,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: Some(OVER_BACKGROUND), write_mask: wgpu::ColorWrites::COLOR })],
                }),
                multiview_mask: None,
                cache: None,
            });
            let hull = pipeline("ship", lit_group, &lit, &all, nearest, Some(target));
            [hull, pipeline("ship shadow", dark, &flat, &[all[0], all[3]], shadow::caster_depth(), None), spark, frost]
        });
        Self {
            pipelines,
            frost_layout,
            state: State::default(),
            home: berth,
            places: moving::places(0.0, &State::default()),
            berth,
            parts: Vec::new(),
            seen: Vec::new(),
            making: Some(making),
            made: None,
            uniform,
            bind_group,
            away: f64::MAX,
            hidden: false,
        }
    }

    /// Take the shape in once it is done. Returns whether this view has what it needs of it.
    pub fn load(&mut self, gpu: &Gpu, eye: DVec3) -> bool {
        if let Some((vertices, indices, parts)) = self.making.as_ref().and_then(|m| m.try_recv().ok()) {
            self.made = Some([
                buffer(gpu, "ship", bytemuck::cast_slice(&vertices), wgpu::BufferUsages::VERTEX),
                buffer(gpu, "ship indices", bytemuck::cast_slice(&indices), wgpu::BufferUsages::INDEX),
            ]);
            self.parts = parts;
            self.making = None;
        }
        self.made.is_some() || self.berth.position.distance(eye) > range(Size::Hull)
    }

    /// Lamps that light the lander and props near them, for the shadows' list of small lights.
    pub fn glows(&self, eye: DVec3) -> impl Iterator<Item = Glow> + '_ {
        let near = self.berth.position.distance(eye) < 400.0;
        // The lift takes its lamp along. Those on the platform are far from all others.
        BUILT.lamps.iter().filter(|l| l.shines_on_all).filter_map(move |l| {
            let own = l.pos.as_dvec3();
            let cabin = [lift::LIFT, lift::CAR].into_iter().find(|i| (own - lift::HOMES[*i].as_dvec3()).abs().cmplt(dvec3(1.5, 3.0, 1.5)).all());
            let pos = self.berth.outside(own + cabin.map_or(DVec3::ZERO, |i| lift::offset(i, self.state.lifts[i])));
            (near || pos.distance(eye) < 60.0).then_some(Glow { pos, color: l.color, reach: 40.0 })
        })
    }

    /// Among the rooms or right in front of them.
    pub fn indoors(&self, eye: DVec3) -> bool {
        self.berth.position.distance(eye) < 170.0
    }

    /// Take over what the ship is doing. Before every frame, and before loading for one.
    pub fn set(&mut self, state: State) {
        self.state = state;
        self.berth = state.now.unwrap_or(self.home);
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// From its first berth to where it is now, for an eye that is with it.
    pub fn carry(&self, eye: DVec3) -> Option<Carry> {
        self.state.now.filter(|now| now.position.distance(eye) < NEARBY).map(|now| Carry { home: self.home, now })
    }

    /// 0 far away to 1 alongside.
    pub fn near(&self, eye: DVec3) -> f32 {
        (1.5 - self.berth.position.distance(eye) / 60_000.0).clamp(0.0, 1.0) as f32
    }

    /// Metres to the ship and its own up, when that is what shadows should be made for.
    pub fn clearance(&self, eye: DVec3) -> Option<(f64, DVec3)> {
        let place = self.berth.inside(eye);
        let far = place.length();
        (far < NEARBY).then(|| ((far - 1_000.0).max(0.0), self.berth.rotation * DVec3::Y))
    }

    pub fn update(&mut self, gpu: &Gpu, globals: &Globals) {
        self.seen.clear();
        let offset = self.berth.position - globals.view.eye;
        self.away = offset.length();
        // The other worlds are too far off to hide it by themselves.
        let worlds = [(DVec3::ZERO, crate::planet::PLANET_RADIUS), (globals.moon.center, globals.moon.radius), globals.ember[0]];
        self.hidden = worlds.iter().any(|(center, radius)| {
            let to = *center - globals.view.eye;
            let along = to.dot(offset) / self.away;
            along > 0.0 && along < self.away && (to.length_squared() - along * along).max(0.0).sqrt() < radius * 0.998
        });
        let turn = Mat3::from_quat(self.berth.rotation.as_quat());
        let o = offset.as_vec3();
        let rows = [0, 1, 2].map(|i| [turn.x_axis[i], turn.y_axis[i], turn.z_axis[i], o[i]]);
        let time = globals.view.time;
        self.places = moving::places(time, &self.state);
        let strength = moving::failing(time);
        let (day, shine, world) = self.daylight(globals);
        let uniform = Uniform {
            rows,
            panes: design::PANES,
            failing: design::FAILING.extend(design::FAILING_LIGHT * strength).to_array(),
            beats: [moving::beat(time, 9.0), moving::beat(time, 3.4), strength, 0.0],
            drive: [self.state.thrust as f32, self.state.brake as f32, 0.0, 0.0],
            movers: self.places.map(|m| {
                let (m, o) = (m.matrix3.as_mat3(), m.translation.as_vec3());
                [0, 1, 2].map(|i| [m.x_axis[i], m.y_axis[i], m.z_axis[i], o[i]])
            }),
            day: day.extend(shine).to_array(),
            world: (world.0 - globals.view.eye).as_vec3().extend(world.1 as f32).to_array(),
        };
        gpu.queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
        let planes = side_planes(&globals.frame.view_proj);
        let shown = self.parts.iter().filter(|p| {
            let near = offset + self.berth.rotation * self.places[p.mover as usize].transform_point3(p.middle.as_dvec3());
            let far = near.length() - p.radius as f64;
            self.away < FARTHEST
                && far <= range(p.size)
                && (p.size != Size::Far || far > 440.0)
                && planes.iter().all(|s| s.dot(near.as_vec3().extend(1.0)) > -p.radius)
        });
        for p in shown {
            add(&mut self.seen, p);
        }
    }

    /// What the windows look out at: its light, how strongly the sun shines in, and the world itself. `lamps` worked all
    /// that out for the first berth, so there it is just that.
    fn daylight(&self, globals: &Globals) -> (Vec3, f32, (DVec3, f64)) {
        let planet = (DVec3::ZERO, crate::planet::PLANET_RADIUS);
        if self.state.now.is_none() {
            return (lamps::PLANET, 1.0, planet);
        }
        let sun = globals.view.sun_dir.as_dvec3();
        // The same as `planetshine` and `moon_bounce` in atmosphere.wgsl, on a wall with the windows' outlook.
        let falls = |berth: &Berth, world: (DVec3, f64), glows: f64| {
            let away = berth.position - world.0;
            let up = away.normalize();
            let size = (world.1 / away.length()).powi(2).min(1.0);
            let facing = -up.dot(berth.rotation * DVec3::X);
            size * (up.dot(sun).max(0.0) + glows) * (facing.max(0.0) * (1.0 - size) + (0.5 + 0.5 * facing) * size)
        };
        let home = falls(&self.home, planet, 0.05).max(0.05);
        let (moon, ember) = ((globals.moon.center, globals.moon.radius), globals.ember[0]);
        let shares = [(planet, lamps::PLANET, 0.05), (moon, vec3(1.7, 1.55, 1.38), 0.0), (ember, vec3(0.9, 0.42, 0.22), 0.5)];
        let day = shares.iter().map(|(world, color, glows)| *color * (falls(&self.berth, *world, *glows) / home) as f32).sum::<Vec3>();
        let shine = |berth: &Berth| {
            let own = berth.rotation.inverse() * sun;
            own.x.max(0.0) * (own.y * 8.0).clamp(0.0, 1.0)
        };
        let shine = (shine(&self.berth) / shine(&self.home).max(0.05)).min(1.5) as f32;
        let wide = |w: &(DVec3, f64)| w.1 / w.0.distance(self.berth.position);
        let world = [planet, moon, ember].into_iter().max_by(|a, b| wide(a).total_cmp(&wide(b))).unwrap();
        (day, shine, world)
    }

    pub fn draw(&self, shadow: &Shadow, globals: &Globals, pass: &mut wgpu::RenderPass<'_>) {
        let Some([hull, _, spark, _]) = self.pipelines.get() else { return };
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &shadow.bind_group, &[]);
        if !self.seen.is_empty() {
            pass.set_pipeline(hull);
            self.triangles(pass, &self.seen);
        }
        if self.away > 30_000.0 && !self.hidden {
            pass.set_pipeline(spark);
            pass.set_bind_group(2, &self.bind_group, &[]);
            pass.draw(0..4, 0..1);
        }
    }

    pub fn draw_shadow(&self, pass: &mut wgpu::RenderPass<'_>, cascade: &Cascade) {
        if cascade.canopy || self.away > 40_000.0 {
            return;
        }
        let mut ranges = Vec::new();
        for p in &self.parts {
            let wide = [f64::MAX, 8.0, 0.4, 0.4, 0.0][p.size as usize];
            if cascade.texel < wide && cascade.touches(self.berth.outside(self.places[p.mover as usize].transform_point3(p.middle.as_dvec3())), p.radius as f64) {
                add(&mut ranges, p);
            }
        }
        if let Some([_, caster, ..]) = self.pipelines.get().filter(|_| !ranges.is_empty()) {
            pass.set_pipeline(caster);
            self.triangles(pass, &ranges);
        }
    }

    /// Frost that blows off near the engines now and then, over the finished picture.
    pub fn draw_frost(&self, gpu: &Gpu, globals: &Globals, targets: &Targets, encoder: &mut wgpu::CommandEncoder) {
        if self.away > FROST_RANGE {
            return;
        }
        let mut pass = color_pass(encoder, "ship frost", &targets.hdr, wgpu::LoadOp::Load);
        pass.set_bind_group(0, &globals.bind_group, &[]);
        self.puffs(gpu, targets, 6, &mut pass);
    }

    /// Use the frost without drawing any. Group 0 is bound.
    pub fn touch_frost(&self, gpu: &Gpu, targets: &Targets, pass: &mut wgpu::RenderPass<'_>) {
        self.puffs(gpu, targets, 1, pass);
    }

    fn puffs(&self, gpu: &Gpu, targets: &Targets, corners: u32, pass: &mut wgpu::RenderPass<'_>) {
        let Some([.., frost]) = self.pipelines.get() else { return };
        let depth = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ship frost"),
            layout: &self.frost_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&targets.depth) }],
        });
        pass.set_pipeline(frost);
        pass.set_bind_group(1, &depth, &[]);
        pass.set_bind_group(2, &self.bind_group, &[]);
        let jets = if self.state.thrust + self.state.brake > 0.0 { JETS } else { 0 };
        pass.draw(0..corners, 0..FROST + jets);
    }

    /// Use everything without drawing it. See `Renderer::keep_at_hand`.
    pub fn touch(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some([hull, _, spark, _]) = self.pipelines.get() else { return };
        pass.set_bind_group(2, &self.bind_group, &[]);
        pass.set_pipeline(spark);
        pass.draw(0..1, 0..1);
        pass.set_pipeline(hull);
        self.triangles(pass, std::slice::from_ref(&(0..1)));
    }

    pub fn touch_shadow(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some([_, caster, ..]) = self.pipelines.get() else { return };
        pass.set_pipeline(caster);
        self.triangles(pass, std::slice::from_ref(&(0..1)));
    }

    fn triangles(&self, pass: &mut wgpu::RenderPass<'_>, ranges: &[std::ops::Range<u32>]) {
        let Some([vertices, indices]) = &self.made else { return };
        pass.set_bind_group(2, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        for r in ranges {
            pass.draw_indexed(r.clone(), 0, 0..1);
        }
    }
}

fn buffer(gpu: &Gpu, label: &str, bytes: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    let b = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: bytes.len() as u64,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    gpu.queue.write_buffer(&b, 0, bytes);
    b
}

/// Neighbours in the index buffer go in one draw.
fn add(ranges: &mut Vec<std::ops::Range<u32>>, p: &Part) {
    match ranges.last_mut() {
        Some(r) if r.end == p.indices.start => r.end = p.indices.end,
        _ => ranges.push(p.indices.clone()),
    }
}

/// Metres from the eye at which parts of a size stop mattering.
fn range(size: Size) -> f64 {
    match size {
        Size::Hull => 400_000.0,
        Size::Large => 12_000.0,
        Size::Small => 900.0,
        Size::Inside => 500.0,
        Size::Far => 400_000.0,
    }
}

/// The planet's own coasts and mountains, for the globe over the table at the helm: the corners that need a colour, and
/// the colour. The place under the first berth is on top, where the bead floats that stands for the ship.
fn little_map(build: &Build, planet: &Planet, berth: &Berth) -> HashMap<usize, [f32; 3]> {
    let turn = DQuat::from_rotation_arc(DVec3::Y, berth.position.normalize());
    let globe = build.corners.par_iter().enumerate().filter(|(_, c)| c.paint.skin == Skin::Planet);
    globe
        .map(|(i, c)| {
            let s = planet.surface(turn * c.normal.as_dvec3().normalize(), 40_000.0);
            let deep = (s.water - s.height) as f32;
            let color = if deep > 0.0 {
                vec3(0.030, 0.13, 0.16).lerp(vec3(0.010, 0.036, 0.085), (deep / 900.0).clamp(0.0, 1.0).sqrt())
            } else {
                let dry = vec3(0.19, 0.135, 0.075).lerp(vec3(0.085, 0.10, 0.045), s.moisture.clamp(0.0, 1.0));
                let ground = dry.lerp(vec3(0.022, 0.060, 0.026), s.forest.clamp(0.0, 1.0));
                ground.lerp(vec3(0.13, 0.115, 0.10), s.rock.clamp(0.0, 1.0) * 0.7).lerp(vec3(0.60, 0.62, 0.65), s.snow.max(s.cold * 0.8).clamp(0.0, 1.0))
            };
            (i, color.to_array())
        })
        .collect()
}

/// Sort triangles into parts of the same size that lie together. `map` has colours of its own for some corners.
fn pack(build: &Build, light: &[Light], map: &HashMap<usize, [f32; 3]>) -> Packed {
    let cell = |size| if size == Size::Inside { 24.0 } else { 160.0 };
    let mut keyed: Vec<((Size, Mover), [i32; 3], [u32; 3])> = (build.triangles.iter())
        .map(|(t, size)| {
            let middle = t.iter().map(|i| build.corners[*i as usize].pos).sum::<Vec3>() / 3.0;
            let at = (middle / cell(*size)).floor();
            ((*size, build.corners[t[0] as usize].mover), [at.z as i32, at.y as i32, at.x as i32], *t)
        })
        .collect();
    keyed.sort_by_key(|(size, at, _)| (*size, *at));
    let mut indices = Vec::with_capacity(keyed.len() * 3);
    let mut parts = Vec::new();
    for group in keyed.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        let start = indices.len() as u32;
        indices.extend(group.iter().flat_map(|g| g.2));
        let points = || group.iter().flat_map(|g| g.2).map(|i| build.corners[i as usize].pos);
        let low = points().fold(Vec3::INFINITY, Vec3::min);
        let high = points().fold(Vec3::NEG_INFINITY, Vec3::max);
        let middle = (low + high) * 0.5;
        let radius = points().map(|p| p.distance(middle)).fold(0.0, f32::max);
        let (size, mover) = group[0].0;
        parts.push(Part { size, mover, middle, radius, indices: start..indices.len() as u32 });
    }
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let half = |v: f32| ((v / lamps::BRIGHTEST).clamp(0.0, 1.0).sqrt() * 65_535.0) as u16;
    let vertices = (build.corners.iter().zip(light).enumerate())
        .map(|(i, (c, light))| {
            let color = map.get(&i).unwrap_or(&c.paint.color);
            let n = (c.normal * 127.0).round();
            Vertex {
                pos: c.pos.to_array(),
                normal: [n.x as i8, n.y as i8, n.z as i8, 0],
                paint: [color[0].sqrt(), color[1].sqrt(), color[2].sqrt(), c.paint.rough].map(byte),
                finish: [byte(c.paint.metal), (c.paint.glow * 8.0).min(255.0) as u8, c.paint.skin as u8, c.mover as u8 | (c.paint.beat as u8) << 4],
                light: light.lamps.extend(light.sky * lamps::BRIGHTEST).to_array().map(half),
                day: [light.planet, light.sun].map(half),
            }
        })
        .collect();
    (vertices, indices, parts)
}

/// Where the tender is after `time` seconds, on the ship's own axes.
#[cfg(test)]
pub fn tender_place(time: f64) -> DVec3 {
    moving::places(time, &State::default())[Mover::Tender as usize].transform_point3(moving::DOCK)
}

/// The ship as something to bump into and stand on, in its place over the coast.
pub fn hull(planet: &Planet) -> hull::Hull {
    let berth = Berth::new(planet, crate::trip::Sun::new(planet).at(0.0));
    let solids = BUILT.solids.iter().copied().chain([design::glass()]).collect();
    let rails = BUILT.rails.iter().copied().chain([design::rail()]).collect();
    hull::Hull::new(berth, solids, [rails, BUILT.nets.clone()], BUILT.decks.clone(), DVec3::from(design::GATE))
}

/// Somewhere to look at the ship from, for pictures: `place` and `target` are on the ship's own axes.
pub fn look(berth: &Berth, place: DVec3, target: DVec3) -> (DVec3, DQuat) {
    let up = berth.rotation * dvec3(0.0, 1.0, 0.0);
    let (eye, to) = (berth.outside(place), berth.outside(target));
    (eye, crate::view::View::look_at(eye, to, up))
}
