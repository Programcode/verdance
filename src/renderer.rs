//! Owns every pass and runs them in order.

use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Quat, Vec3, Vec4};

use crate::clouds::Clouds;
use crate::forest::Forest;
use crate::gpu::{DEPTH_FORMAT, Gpu, HDR_FORMAT};
use crate::light::Light;
use crate::planet::{PLANET_RADIUS, Planet};
use crate::post::Post;
use crate::shadow::Shadow;
use crate::sky::{Haze, Sky, Tables};
use crate::terrain::Terrain;
use crate::view::View;
use crate::water::Water;

pub const SUN_ILLUMINANCE: f32 = 20.0;
const NEAR: f32 = 0.1;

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
}

/// The frame uniform and air tables, bound as group 0 by every pipeline.
pub struct Globals {
    pub frame: Frame,
    /// The view this frame was built from, for work that needs f64.
    pub view: View,
    pub haze: Haze,
    pub air: Tables,
    pub buffer: wgpu::Buffer,
    pub layout: wgpu::BindGroupLayout,
    pub bind_group: wgpu::BindGroup,
}

pub struct Targets {
    pub size: (u32, u32),
    pub hdr: wgpu::TextureView,
    pub depth: wgpu::TextureView,
}

impl Targets {
    fn new(gpu: &Gpu, size: (u32, u32)) -> Self {
        Self { size, hdr: gpu.target("hdr", size, HDR_FORMAT), depth: gpu.target("depth", size, DEPTH_FORMAT) }
    }
}

pub struct Renderer {
    pub globals: Globals,
    pub targets: Targets,
    pub terrain: Terrain,
    pub shadow: Shadow,
    pub forest: Forest,
    pub water: Water,
    pub sky: Sky,
    pub clouds: Clouds,
    pub light: Light,
    pub post: Post,
    previous: Option<(View, Mat4)>,
}

impl Renderer {
    pub fn new(gpu: &Gpu, planet: Arc<Planet>, size: (u32, u32), output: wgpu::TextureFormat) -> Self {
        let globals = Globals::new(gpu, Haze::for_planet(&planet));
        let targets = Targets::new(gpu, size);
        Self {
            clouds: Clouds::new(gpu, &globals, &targets, planet.site()),
            terrain: Terrain::new(gpu, &globals, planet),
            shadow: Shadow::new(gpu, &globals, &targets),
            forest: Forest::new(gpu, &globals, &targets),
            water: Water::new(gpu, &globals, &targets),
            sky: Sky::new(gpu, &globals, &targets),
            light: Light::new(gpu, &globals, &targets),
            post: Post::new(gpu, &globals, &targets, output),
            globals,
            targets,
            previous: None,
        }
    }

    pub fn resize(&mut self, gpu: &Gpu, size: (u32, u32)) {
        if size == self.targets.size || size.0 == 0 || size.1 == 0 {
            return;
        }
        self.targets = Targets::new(gpu, size);
        let t = &self.targets;
        self.shadow.resize(gpu, t);
        self.forest.resize(gpu, t);
        self.water.resize(gpu, t);
        self.sky.resize(gpu, t);
        self.clouds.resize(gpu, t);
        self.light.resize(gpu, t);
        self.post.resize(gpu, t);
    }

    /// Ask for everything this view needs. Returns true once nothing is left to load.
    pub fn stream(&mut self, gpu: &Gpu, view: &View) -> bool {
        self.terrain.update(gpu, view, self.targets.size)
    }

    pub fn render(&mut self, gpu: &Gpu, view: &View, output: &wgpu::TextureView) {
        self.stream(gpu, view);
        self.update_globals(gpu, view);
        let (g, t) = (&self.globals, &self.targets);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        self.sky.prepare(g, &mut encoder);
        self.clouds.prepare(gpu, g, &mut encoder);
        self.shadow.draw(gpu, g, t, &mut encoder);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("opaque"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.hdr,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            self.terrain.draw(g, &mut pass);
        }
        self.forest.draw(gpu, g, t, &mut encoder);
        self.water.draw(gpu, g, t, &mut encoder);
        self.sky.draw(gpu, g, t, &mut encoder);
        self.clouds.draw(gpu, g, t, &mut encoder);
        self.light.draw(gpu, g, t, &mut encoder);
        self.post.draw(gpu, g, t, &mut encoder, output);
        gpu.queue.submit([encoder.finish()]);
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
        let view_proj = proj * rotation.transpose();
        let (prev_eye, prev_view_proj) = self.previous.map_or((view.eye, view_proj), |(v, m)| (v.eye, m));
        self.previous = Some((*view, view_proj));
        let wrap = |v: f64| v.rem_euclid(4096.0);
        let e = view.eye;
        self.globals.view = *view;
        self.globals.frame = Frame {
            view_proj,
            inv_view_proj: view_proj.inverse(),
            prev_view_proj,
            planet_center: (-e).as_vec3(),
            planet_radius: PLANET_RADIUS as f32,
            sun_dir: view.sun_dir,
            sun_illuminance: SUN_ILLUMINANCE,
            eye_up: e.normalize().as_vec3(),
            eye_height: (e.length() - PLANET_RADIUS) as f32,
            eye_delta: (e - prev_eye).as_vec3(),
            frame_index: self.globals.frame.frame_index.wrapping_add(1),
            eye_wrapped: DVec3::new(wrap(e.x), wrap(e.y), wrap(e.z)).as_vec3(),
            time: view.time as f32,
            size: [w as f32, h as f32],
            jitter: [0.0; 2],
            haze: self.globals.haze.uniform(),
        };
        gpu.queue.write_buffer(&self.globals.buffer, 0, bytemuck::bytes_of(&self.globals.frame));
    }
}

impl Globals {
    fn new(gpu: &Gpu, haze: Haze) -> Self {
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
        Self { frame: Zeroable::zeroed(), view, haze, air, buffer, layout, bind_group }
    }
}

/// Reversed depth with no far plane: 1 at `NEAR`, 0 at infinity.
fn projection(fov_y: f32, aspect: f32) -> Mat4 {
    let f = 1.0 / (fov_y * 0.5).tan();
    Mat4::from_cols(Vec4::X * f / aspect, Vec4::Y * f, -Vec4::W, Vec4::Z * NEAR)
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
