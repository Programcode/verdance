//! Sun shadows: square maps of fixed world size around the eye, each five times
//! wider than the last. Near ones resolve leaves, the widest catches whole ridges.
//! Climbing drops the finest map and adds a wider one, so the same texel grid
//! stays put on the ground from a few metres up to orbit.
//!
//! One more map looks straight down. It tells how much sky a spot under the trees
//! can see. The same bind group carries the nearest glowing plants as small lights.

use bytemuck::{Pod, Zeroable};
use glam::{DQuat, DMat3, DVec3, DVec4, Mat4, Vec3, Vec4};

use crate::clouds::CloudShade;
use crate::gpu::Gpu;
use crate::quality::Quality;
use crate::ship::voyage::Carry;
use crate::renderer::Globals;

/// The most maps there can be, counting the one that looks down.
pub const MAX_LEVELS: usize = 6;
const MAX_GLOWS: usize = 16;
/// Half width of the map that looks down on the canopy, metres.
const ZENITH_RADIUS: f64 = 130.0;
const FINEST: f64 = 14.0;
const RATIO: f64 = 5.0;
/// Half the angle the sun covers in the sky, a touch wide to look soft.
const SUN_RADIUS: f32 = 0.0065;

/// Radians. A tree's shadow moves about a centimetre per step.
const SUN_STEP: f64 = 0.000_35;
/// Radians from one frame to the next. Only a ship that turns about makes the sun move like that.
const SWING: f64 = 0.001;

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
    /// This is the map that looks down on the canopy. It is seldom drawn, so leave out what moves.
    pub canopy: bool,
}

impl Cascade {
    /// Could something this big at this place cast into the map?
    pub fn touches(&self, center: DVec3, radius: f64) -> bool {
        let d = center - self.center;
        let along = d.dot(self.sun);
        (d - self.sun * along).length() < self.radius * 1.42 + radius && along > -self.radius * 2.0 - radius
    }
}

/// A small light: a luminous plant, animal or prop.
#[derive(Clone, Copy, Debug)]
pub struct Glow {
    pub pos: DVec3,
    /// Colour times strength: the light on a surface one metre away, on the scale where
    /// the sun is `SUN_ILLUMINANCE`. A bright fungus in deep shade is about 0.1.
    pub color: Vec3,
    /// Metres at which it has faded to nothing.
    pub reach: f32,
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
    /// What `props_in` said when this was drawn.
    props: u64,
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
    zenith: LevelUniform,
    glows: [[Vec4; 2]; MAX_GLOWS],
}

pub struct Shadow {
    /// Group 1 for everything that receives shadows. Pair with `shaders/shadow.wgsl`.
    pub layout: wgpu::BindGroupLayout,
    pub bind_group: wgpu::BindGroup,
    /// Group 1 while casters are drawn: one matrix, `caster.view_proj`.
    pub caster_layout: wgpu::BindGroupLayout,
    buffer: wgpu::Buffer,
    levels: Vec<Level>,
    zenith: Level,
    /// Every luminous thing nearby, set before `update`. The strongest at the eye are used.
    pub glows: Vec<Glow>,
    /// Middle and radius of every prop, set before `update`. A map is drawn again after one has moved.
    pub props: Vec<(DVec3, f64)>,
    /// The eye is inside or beside something built, set before `update`.
    pub indoors: bool,
    /// Near a ship that has moved, set before `update`: the maps then stay with the ship instead of planet space, so they
    /// last however far it travels.
    pub carry: Option<Carry>,
    resolution: u32,
    taps: u32,
    turn: usize,
    /// The sun the maps are drawn for. It moves in steps too small to see, because
    /// any turn of the light shifts the texel grid and makes edges crawl.
    sun: DVec3,
    /// Away from the ground of the nearest body, last frame.
    up: DVec3,
    /// Redraw every map every frame, so a capture never depends on what came before.
    pub redraw_all: bool,
}

/// `shadow_at`, `shadow_fast` and `cloud_shadow`, for shaders that bind `Shadow::bind_group` as group 1.
pub const WGSL: &str = concat!(include_str!("shaders/shadow.wgsl"), "\n", include_str!("shaders/clouds_shadow_map.wgsl"));
/// `solid_light`, for the lander and props. Goes after `WGSL`.
pub const SOLID_WGSL: &str = include_str!("shaders/solid.wgsl");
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
        let count = quality.shadow_levels.clamp(2, MAX_LEVELS - 1);
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow maps"),
            size: wgpu::Extent3d { width: resolution, height: resolution, depth_or_array_layers: count as u32 + 1 },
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
        let mut levels: Vec<_> = (0..=count)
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
                    props: 0,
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
        let zenith = levels.pop().unwrap();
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
        Self { layout, bind_group, caster_layout, buffer, levels, zenith, glows: Vec::new(), props: Vec::new(), indoors: false, carry: None, resolution, taps, turn: 0, sun: DVec3::ZERO, up: DVec3::ZERO, redraw_all: false }
    }

    /// Place the maps for this frame. Returns the ones that need drawing: the finest
    /// always, the others in turn, and any that fell too far behind.
    /// `ground` is the eye's height above the terrain and `up` points away from it.
    pub fn update(&mut self, gpu: &Gpu, globals: &Globals, ground: f64, up: DVec3) -> Vec<Cascade> {
        let view = &globals.view;
        // Everything below is worked out in the space the maps belong to. `tilt` leads there from the eye's surroundings.
        let there = self.carry.map_or(DQuat::IDENTITY, |c| c.turn());
        let back = there.inverse();
        let eye = self.carry.map_or(view.eye, |c| c.back(view.eye));
        let tilt = if self.carry.is_some() { Mat4::from_quat(back.as_quat()) } else { Mat4::IDENTITY };
        let up = back * up;
        let sun = back * view.sun_dir.as_dvec3().normalize();
        // Another body is the nearest now, or the eye has jumped. Nothing drawn before fits.
        let redraw_all = self.redraw_all || self.up.dot(up) < 0.5;
        self.up = up;
        // A ship that turns about has the sun wander over its decks, and the shadows have to keep up.
        let swings = self.carry.is_some() && self.sun.dot(sun) < SWING.cos();
        if redraw_all || swings || self.sun.dot(sun) < SUN_STEP.cos() {
            self.sun = sun;
        }
        let sun = self.sun;
        let count = self.levels.len();
        // A rung is useful once it can reach the ground at all.
        let first = ((ground * 0.45 / FINEST).max(1.0).ln() / RATIO.ln()).floor() as i32;
        // Any fixed frame around the sun works, as long as it doesn't depend on the camera.
        let side = if sun.y.abs() < 0.9 { DVec3::Y } else { DVec3::X };
        let right = side.cross(sun).normalize();
        let axes = DMat3::from_cols(right, sun.cross(right), sun);
        let forward = back * view.forward();

        let mut redraw = Vec::new();
        self.turn += 1;
        for step in 0..count {
            let rung = first + step as i32;
            let slot = rung as usize % count;
            let radius = FINEST * RATIO.powi(rung);
            let texel = 2.0 * radius / self.resolution as f64;
            // Lead the eye a little, and lean down to the ground when high above it.
            let wanted = eye + forward * radius * 0.55 - up * (ground - radius * 0.3).clamp(0.0, radius * 0.6);
            let level = &mut self.levels[slot];
            let drift = (level.at.center - wanted).length() / radius;
            let turned = level.at.axes.z_axis.dot(sun) < 1.0 - 1e-9;
            let moved = level.props != props_in(&self.props, &level.at, texel);
            // Leaves near the eye sway in the wind. From the air nothing seems to move, so a map lasts
            // until the eye has left its middle, or a while, because trees still arrive. No two of
            // these fall on the same frame.
            let turn = self.turn % 12;
            let due = level.at.rung != rung
                || redraw_all
                || drift > 0.3
                || (swings && turn % 3 == step % 3)
                || match (step, rung) {
                    (0, 0) => true,
                    (_, 1) if step < 2 => turn % 2 == 0,
                    (0 | 1, _) => turn == step * 6 || (drift > 0.08 && turn % 6 == step * 3),
                    _ => (turned || moved || drift > 0.04) && turn % 6 == [1, 5][step % 2] && turn / 6 == (step / 2) % 2,
                };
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
                    ahead: (radius * 3.0).max(if self.indoors { 1_600.0 } else { 400.0 }),
                    behind: radius * 1.6,
                };
                level.props = props_in(&self.props, &level.at, texel);
            }
            let to_clip = level.at.to_clip(eye) * tilt;
            if due {
                gpu.queue.write_buffer(&level.buffer, 0, bytemuck::bytes_of(&to_clip));
                redraw.push(Cascade {
                    index: slot,
                    center: self.carry.map_or(level.at.center, |c| c.out(level.at.center)),
                    radius,
                    texel,
                    sun: there * sun,
                    view_proj: to_clip,
                    canopy: false,
                });
            }
        }

        // The canopy hardly changes, so this map is only drawn again after a few steps.
        let canopy = ground < 250.0;
        let z = &mut self.zenith;
        if canopy && (redraw_all || z.at.rung < 0 || z.at.center.distance(eye) > ZENITH_RADIUS * 0.15) {
            let right = side.cross(up).normalize();
            z.at = Placement {
                rung: 0,
                center: eye,
                axes: DMat3::from_cols(right, up.cross(right), up),
                radius: ZENITH_RADIUS,
                ahead: 160.0,
                behind: 160.0,
            };
            let view_proj = z.at.to_clip(eye) * tilt;
            gpu.queue.write_buffer(&z.buffer, 0, bytemuck::bytes_of(&view_proj));
            redraw.push(Cascade {
                index: count,
                center: self.carry.map_or(z.at.center, |c| c.out(z.at.center)),
                radius: ZENITH_RADIUS,
                texel: 2.0 * ZENITH_RADIUS / self.resolution as f64,
                sun: there * up,
                view_proj,
                canopy: true,
            });
        } else if !canopy {
            z.at.rung = -1;
        }

        let clip_to_map = Mat4::from_translation(Vec3::new(0.5, 0.5, 0.0)) * Mat4::from_scale(Vec3::new(0.5, -0.5, 1.0));
        let mut uniform = Uniform::zeroed();
        for step in 0..count {
            let slot = (first + step as i32) as usize % count;
            let level = &self.levels[slot];
            uniform.levels[step] = LevelUniform {
                to_map: clip_to_map * level.at.to_clip(eye) * tilt,
                info: Vec4::new(
                    (2.0 * level.at.radius / self.resolution as f64) as f32,
                    (level.at.ahead + level.at.behind) as f32,
                    slot as f32,
                    (self.indoors && step + 1 == count) as u32 as f32,
                ),
            };
        }
        uniform.zenith = LevelUniform {
            to_map: clip_to_map * self.zenith.at.to_clip(eye) * tilt,
            info: Vec4::new(
                (2.0 * ZENITH_RADIUS / self.resolution as f64) as f32,
                (self.zenith.at.ahead + self.zenith.at.behind) as f32,
                count as f32,
                canopy as u32 as f32,
            ),
        };
        let glows = self.place_glows(view.eye, &mut uniform.glows);
        let noise = (globals.frame.frame_index % 64) as f32 * 0.618_034 % 1.0;
        uniform.params = Vec4::new(count as f32, self.taps as f32, SUN_RADIUS, noise);
        uniform.sun = view.sun_dir.extend(glows as f32);
        gpu.queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&uniform));
        redraw
    }

    /// Pick the glows that matter most at the eye. The weakest fade out as others overtake them.
    fn place_glows(&mut self, eye: DVec3, out: &mut [[Vec4; 2]; MAX_GLOWS]) -> usize {
        let weight = |g: &Glow| g.color.element_sum() as f64 / (g.pos.distance_squared(eye) + 4.0);
        self.glows.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
        let next = self.glows.get(MAX_GLOWS).map_or(0.0, weight);
        for (slot, g) in out.iter_mut().zip(&self.glows) {
            let shown = (2.0 * (1.0 - next / weight(g).max(1e-12))).clamp(0.0, 1.0) as f32;
            *slot = [(g.pos - eye).as_vec3().extend(g.reach), (g.color * shown).extend(0.0)];
        }
        self.glows.len().min(MAX_GLOWS)
    }

    /// Start drawing one map, or carry on with it. Groups 0 and 1 are bound; casters add their own from 2 up.
    pub fn begin<'e>(
        &self,
        globals: &Globals,
        encoder: &'e mut wgpu::CommandEncoder,
        cascade: &Cascade,
        clear: bool,
    ) -> wgpu::RenderPass<'e> {
        self.on(self.levels.get(cascade.index).unwrap_or(&self.zenith), globals, encoder, clear)
    }

    /// A pass over a map that is left as it is, to use casters without drawing one. See `Renderer::use_part`.
    pub fn corner<'e>(&self, globals: &Globals, encoder: &'e mut wgpu::CommandEncoder) -> wgpu::RenderPass<'e> {
        self.on(&self.levels[0], globals, encoder, false)
    }

    fn on<'e>(&self, level: &Level, globals: &Globals, encoder: &'e mut wgpu::CommandEncoder, clear: bool) -> wgpu::RenderPass<'e> {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shadow"),
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &level.target,
                depth_ops: Some(wgpu::Operations { load: if clear { wgpu::LoadOp::Clear(1.0) } else { wgpu::LoadOp::Load }, store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &level.bind_group, &[]);
        pass
    }
}

/// A number that changes when a prop big enough to show in a map moves by a texel, comes or goes. 0 without props.
fn props_in(props: &[(DVec3, f64)], at: &Placement, texel: f64) -> u64 {
    let seen = props.iter().filter(|(middle, radius)| *radius > texel && middle.distance(at.center) < at.radius * 3.0);
    // Added up, so their order doesn't matter.
    seen.fold(0, |sum, (middle, _)| {
        let cell = (*middle / texel).round().as_i64vec3();
        let mix = |h: u64, v: i64| (h ^ v as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
        sum.wrapping_add(mix(mix(mix(1, cell.x), cell.y), cell.z))
    })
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
