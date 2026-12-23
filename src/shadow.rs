//! Sun shadows: square maps of fixed world size around the eye, each five times
//! wider than the last. Near ones resolve leaves, the widest catches whole ridges.
//! Climbing drops the finest map and adds a wider one, so the same texel grid
//! stays put on the ground from a few metres up to orbit.

use bytemuck::{Pod, Zeroable};
use glam::{DMat3, DVec3, DVec4, Mat4, Vec3, Vec4};

use crate::clouds::CloudShade;
use crate::gpu::Gpu;
use crate::quality::Quality;
use crate::renderer::Globals;

pub const MAX_LEVELS: usize = 6;
const FINEST: f64 = 14.0;
const RATIO: f64 = 5.0;
/// Half the angle the sun covers in the sky, a touch wide to look soft.
const SUN_RADIUS: f32 = 0.0065;

/// One map being redrawn. Casters are drawn with `view_proj`, already bound as group 1.
#[derive(Clone, Copy, Debug)]
pub struct Cascade {
    pub index: usize,
    /// Middle of the covered area in planet space.
    pub center: DVec3,
    /// Half the width of the square, metres. Skip casters further than this from the
    /// line through `center` along `sun`.
    pub radius: f64,
    /// Metres per texel. Casters smaller than this can be left out.
    pub texel: f64,
    pub sun: DVec3,
    /// Eye-relative position to clip space, for culling on the CPU.
    pub view_proj: Mat4,
}

impl Cascade {
    /// Could something this big at this place cast into the map?
    pub fn touches(&self, center: DVec3, radius: f64) -> bool {
        let d = center - self.center;
        let along = d.dot(self.sun);
        (d - self.sun * along).length() < self.radius * 1.42 + radius && along > -self.radius * 2.0 - radius
    }
}

/// Where a map was last drawn.
#[derive(Clone, Copy)]
struct Placement {
    /// Which rung of the ladder of sizes this map holds, if any.
    rung: i32,
    center: DVec3,
    axes: DMat3,
    radius: f64,
    /// Depth range: metres towards and away from the sun.
    ahead: f64,
    behind: f64,
}

struct Level {
    at: Placement,
    target: wgpu::TextureView,
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LevelUniform {
    to_map: Mat4,
    info: Vec4,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    levels: [LevelUniform; MAX_LEVELS],
    params: Vec4,
    sun: Vec4,
}

pub struct Shadow {
    /// Group 1 for everything that receives shadows. Pair with `shaders/shadow.wgsl`.
    pub layout: wgpu::BindGroupLayout,
    pub bind_group: wgpu::BindGroup,
    /// Group 1 while casters are drawn: one matrix, `caster.view_proj`.
    pub caster_layout: wgpu::BindGroupLayout,
    buffer: wgpu::Buffer,
    levels: Vec<Level>,
    resolution: u32,
    taps: u32,
    turn: usize,
    /// Redraw every map every frame, so a capture never depends on what came before.
    pub redraw_all: bool,
}

/// `shadow_at`, `shadow_fast` and `cloud_shadow`, for shaders that bind `Shadow::bind_group` as group 1.
pub const WGSL: &str = concat!(include_str!("shaders/shadow.wgsl"), "\n", include_str!("shaders/clouds_shadow_map.wgsl"));
/// Prepend to a caster's vertex shader.
pub const CASTER_WGSL: &str = "struct Caster { view_proj: mat4x4f };\n@group(1) @binding(0) var<uniform> caster: Caster;\n";
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// Depth state for caster pipelines. Leave `cull_mode` off for leaves.
pub fn caster_depth() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: FORMAT,
        depth_write_enabled: Some(true),
        depth_compare: Some(wgpu::CompareFunction::Less),
        stencil: Default::default(),
        bias: wgpu::DepthBiasState { constant: 0, slope_scale: 1.5, clamp: 0.0 },
    }
}

impl Shadow {
    pub fn new(gpu: &Gpu, quality: &Quality, clouds: &CloudShade) -> Self {
        let (resolution, taps) = (quality.shadow_resolution, quality.shadow_taps);
        let count = quality.shadow_levels.clamp(2, MAX_LEVELS);
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow maps"),
            size: wgpu::Extent3d { width: resolution, height: resolution, depth_or_array_layers: count as u32 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let uniform = |label, size| {
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
        let uniform_type = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let all = wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE;
        let caster_layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow caster"),
            entries: &[entry(0, wgpu::ShaderStages::VERTEX, uniform_type)],
        });
        let layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow"),
            entries: &[&[
                entry(0, all, uniform_type),
                entry(
                    1,
                    all,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                ),
                entry(2, all, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison)),
                entry(3, all, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering)),
            ], &CloudShade::layout_entries()[..]].concat(),
        });
        let levels = (0..count)
            .map(|i| {
                let buffer = uniform("shadow caster", 64);
                let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("shadow caster"),
                    layout: &caster_layout,
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
                });
                Level {
                    at: Placement {
                        rung: -1,
                        center: DVec3::ZERO,
                        axes: DMat3::IDENTITY,
                        radius: 1.0,
                        ahead: 1.0,
                        behind: 1.0,
                    },
                    target: texture.create_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_array_layer: i as u32,
                        array_layer_count: Some(1),
                        ..Default::default()
                    }),
                    buffer,
                    bind_group,
                }
            })
            .collect();
        let buffer = uniform("shadow", size_of::<Uniform>() as u64);
        let compare = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow compare"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let point = gpu.device.create_sampler(&wgpu::SamplerDescriptor { label: Some("shadow point"), ..Default::default() });
        let maps = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow"),
            layout: &layout,
            entries: &[&[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&maps) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&compare) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&point) },
            ], &clouds.entries()[..]].concat(),
        });
        Self { layout, bind_group, caster_layout, buffer, levels, resolution, taps, turn: 0, redraw_all: false }
    }

    /// Place the maps for this frame. Returns the ones that need drawing: the two
    /// finest always, one wider map per frame, and any that fell too far behind.
    /// `ground` is the eye's height above the terrain.
    pub fn update(&mut self, gpu: &Gpu, globals: &Globals, ground: f64) -> Vec<Cascade> {
        let view = &globals.view;
        let sun = view.sun_dir.as_dvec3().normalize();
        let count = self.levels.len();
        // A rung is useful once it can reach the ground at all.
        let first = ((ground * 0.45 / FINEST).max(1.0).ln() / RATIO.ln()).floor() as i32;
        // Any fixed frame around the sun works, as long as it doesn't depend on the camera.
        let side = if sun.y.abs() < 0.9 { DVec3::Y } else { DVec3::X };
        let right = side.cross(sun).normalize();
        let axes = DMat3::from_cols(right, sun.cross(right), sun);
        let up = view.eye.normalize();
        let forward = view.forward();

        let mut redraw = Vec::new();
        self.turn += 1;
        for step in 0..count {
            let rung = first + step as i32;
            let slot = rung as usize % count;
            let radius = FINEST * RATIO.powi(rung);
            let texel = 2.0 * radius / self.resolution as f64;
            // Lead the eye a little, and lean down to the ground when high above it.
            let wanted = view.eye + forward * radius * 0.55 - up * (ground - radius * 0.3).clamp(0.0, radius * 0.6);
            let level = &mut self.levels[slot];
            let drift = (level.at.center - wanted).length() / radius;
            let turned = level.at.axes.z_axis.dot(sun) < 1.0 - 1e-9;
            let due = step < 2
                || level.at.rung != rung
                || self.redraw_all
                || drift > 0.3
                || ((turned || drift > 0.04) && self.turn % (count - 2) == step - 2);
            if due {
                // Snap to whole texels so edges hold still while the camera moves.
                let mut local = axes.transpose() * wanted;
                local.x = (local.x / texel).round() * texel;
                local.y = (local.y / texel).round() * texel;
                level.at = Placement {
                    rung,
                    center: axes * local,
                    axes,
                    radius,
                    ahead: (radius * 3.0).max(400.0),
                    behind: radius * 1.6,
                };
            }
            let to_clip = level.at.to_clip(view.eye);
            if due {
                gpu.queue.write_buffer(&level.buffer, 0, bytemuck::bytes_of(&to_clip));
                redraw.push(Cascade {
                    index: slot,
                    center: level.at.center,
                    radius,
                    texel,
                    sun,
                    view_proj: to_clip,
                });
            }
        }

        let clip_to_map = Mat4::from_translation(Vec3::new(0.5, 0.5, 0.0)) * Mat4::from_scale(Vec3::new(0.5, -0.5, 1.0));
        let mut uniform = Uniform::zeroed();
        for step in 0..count {
            let slot = (first + step as i32) as usize % count;
            let level = &self.levels[slot];
            uniform.levels[step] = LevelUniform {
                to_map: clip_to_map * level.at.to_clip(view.eye),
                info: Vec4::new(
                    (2.0 * level.at.radius / self.resolution as f64) as f32,
                    (level.at.ahead + level.at.behind) as f32,
                    slot as f32,
                    0.0,
                ),
            };
        }
        let noise = (globals.frame.frame_index % 64) as f32 * 0.618_034 % 1.0;
        uniform.params = Vec4::new(count as f32, self.taps as f32, SUN_RADIUS, noise);
        uniform.sun = sun.as_vec3().extend(0.0);
        gpu.queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&uniform));
        redraw
    }

    /// Start drawing one map. Groups 0 and 1 are bound; casters add their own from 2 up.
    pub fn begin<'e>(
        &self,
        globals: &Globals,
        encoder: &'e mut wgpu::CommandEncoder,
        cascade: &Cascade,
    ) -> wgpu::RenderPass<'e> {
        let level = &self.levels[cascade.index];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shadow"),
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &level.target,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &level.bind_group, &[]);
        pass
    }
}

impl Placement {
    /// Eye-relative metres to clip space, depth 0 towards the sun and 1 away from it.
    fn to_clip(&self, eye: DVec3) -> Mat4 {
        let offset = self.axes.transpose() * (eye - self.center);
        let (s, d) = (1.0 / self.radius, 1.0 / (self.ahead + self.behind));
        let row = |axis: DVec3, scale: f64, add: f64| (axis * scale).extend(add);
        let x = row(self.axes.x_axis, s, offset.x * s);
        let y = row(self.axes.y_axis, s, offset.y * s);
        let z = row(-self.axes.z_axis, d, (self.ahead - offset.z) * d);
        glam::DMat4::from_cols(x, y, z, DVec4::W).transpose().as_mat4()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Moving the eye must not move a cached map over the ground.
    #[test]
    fn a_ground_point_keeps_its_texel_as_the_eye_moves() {
        let sun = DVec3::new(0.3, 0.8, 0.5).normalize();
        let right = DVec3::Y.cross(sun).normalize();
        let center = DVec3::new(1.2e6, 5.9e6, 2.0e6);
        let map = Placement {
            rung: 0,
            center,
            axes: DMat3::from_cols(right, sun.cross(right), sun),
            radius: 14.0,
            ahead: 400.0,
            behind: 22.0,
        };
        let seen_from = |eye: DVec3| map.to_clip(eye).project_point3((center + DVec3::new(3.0, 1.0, 2.0) - eye).as_vec3());
        let moved = seen_from(center) - seen_from(center + DVec3::new(9.0, -4.0, 6.0));
        let texel = 2.0 / 2048.0;
        assert!(moved.truncate().length() < texel * 0.05, "moved {moved}");
    }
}
