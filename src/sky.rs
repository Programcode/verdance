//! Atmosphere over everything already drawn, and the lookup tables behind it.
//!
//! `Tables` lives in the shared bind group so every pass can ask how the sun
//! and sky light a point. `Sky` fills the tables and draws air, sun and stars.

#[allow(unused_imports)] use crate::gpu::Salted as _;
use crate::gpu::{ATMOSPHERE, GLOBALS, Gpu, HDR_FORMAT, OVER_BACKGROUND, both, texture_entry};
use crate::planet::Planet;
use crate::renderer::{Globals, Targets, color_pass};
use crate::shadow::{self, Shadow};

const TABLE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const TRANSMITTANCE: [u32; 3] = [256, 128, 1];
const BOUNCE: [u32; 3] = [64, 32, 1];
const IRRADIANCE: [u32; 3] = [64, 16, 3];
// Both follow the eye. Sizes match SKY_SIZE and AIR_SIZE in atmosphere.wgsl.
const SKY: [u32; 3] = [64, 96, 2];
const AIR: [u32; 3] = [48, 64, 64];

/// Mist that collects in low ground, on top of the thin dust that is everywhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Haze {
    /// Metres above sea level. Below this it stops getting thicker.
    pub floor: f32,
    /// Metres of height over which it thins by e.
    pub depth: f32,
    /// How much light it takes away per kilometre at the floor.
    pub density: f32,
}

impl Haze {
    pub fn for_planet(planet: &Planet) -> Self {
        let floor = planet.height(planet.site().valley, 1_000.0).max(0.0) as f32;
        Self { floor, depth: 400.0, density: 0.1 }
    }

    /// As `Frame::haze`, in kilometres.
    pub fn uniform(&self) -> [f32; 4] {
        [self.floor * 1e-3, 1000.0 / self.depth, self.density, 0.0]
    }
}

/// Lookup tables every pass can read, group 0 bindings 1 to 5.
pub struct Tables {
    sampler: wgpu::Sampler,
    transmittance: wgpu::TextureView,
    irradiance: wgpu::TextureView,
    sky: wgpu::TextureView,
    air: wgpu::TextureView,
}

impl Tables {
    pub fn new(gpu: &Gpu) -> Self {
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("air"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        use wgpu::TextureViewDimension::{D2, D2Array, D3};
        Self {
            sampler,
            transmittance: table(gpu, "transmittance", TRANSMITTANCE, D2),
            irradiance: table(gpu, "irradiance", IRRADIANCE, D2Array),
            sky: table(gpu, "sky table", SKY, D2Array),
            air: table(gpu, "air table", AIR, D3),
        }
    }

    pub fn layout_entries() -> [wgpu::BindGroupLayoutEntry; 5] {
        use wgpu::TextureViewDimension::{D2, D2Array, D3};
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let texture = |binding, view_dimension| {
            let sample_type = wgpu::TextureSampleType::Float { filterable: true };
            entry(binding, wgpu::BindingType::Texture { sample_type, view_dimension, multisampled: false })
        };
        [
            entry(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            texture(2, D2),
            texture(3, D2Array),
            texture(4, D2Array),
            texture(5, D3),
        ]
    }

    pub fn entries(&self) -> [wgpu::BindGroupEntry<'_>; 5] {
        [
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            view_entry(2, &self.transmittance),
            view_entry(3, &self.irradiance),
            view_entry(4, &self.sky),
            view_entry(5, &self.air),
        ]
    }
}

fn view_entry(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) }
}

fn table(gpu: &Gpu, label: &str, size: [u32; 3], view: wgpu::TextureViewDimension) -> wgpu::TextureView {
    let volume = view == wgpu::TextureViewDimension::D3;
    gpu.device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: size[2] },
            mip_level_count: 1,
            sample_count: 1,
            dimension: if volume { wgpu::TextureDimension::D3 } else { wgpu::TextureDimension::D2 },
            format: TABLE_FORMAT,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
        .create_view(&wgpu::TextureViewDescriptor { dimension: Some(view), ..Default::default() })
}

/// One compute shader that fills one table.
struct Fill {
    pipeline: wgpu::ComputePipeline,
    groups: [wgpu::BindGroup; 2],
    dispatch: (u32, u32),
}

impl Fill {
    fn run(&self, pass: &mut wgpu::ComputePass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.groups[0], &[]);
        pass.set_bind_group(1, &self.groups[1], &[]);
        pass.dispatch_workgroups(self.dispatch.0, self.dispatch.1, 1);
    }
}

pub struct Sky {
    /// Only depend on what the air is made of.
    fixed: [Fill; 3],
    /// Follow the eye and the sun.
    moving: [Fill; 2],
    filled_for: Option<Haze>,
    #[cfg(test)]
    bounce: wgpu::TextureView,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
}

impl Sky {
    pub fn new(gpu: &Gpu, globals: &Globals, targets: &Targets, shadow: &Shadow) -> Self {
        let bounce = table(gpu, "bounce", BOUNCE, wgpu::TextureViewDimension::D2);
        let module = gpu.shader("sky tables", include_str!("shaders/sky_lut.wgsl"));
        let t = &globals.air;
        let fill = |entry: &str, inputs: &[u32], bounced: bool, out: (u32, &wgpu::TextureView), size: [u32; 3]| {
            let pipeline = gpu.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: None,
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            });
            let group = |index, entries: &[wgpu::BindGroupEntry]| {
                gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(entry),
                    layout: &pipeline.get_bind_group_layout(index),
                    entries,
                })
            };
            let mut shared = vec![wgpu::BindGroupEntry { binding: 0, resource: globals.buffer.as_entire_binding() }];
            shared.extend(t.entries().into_iter().filter(|e| inputs.contains(&e.binding)));
            let mut own = vec![view_entry(out.0, out.1)];
            if bounced {
                own.push(view_entry(0, &bounce));
            }
            let groups = [group(0, &shared), group(1, &own)];
            Fill { pipeline, groups, dispatch: (size[0].div_ceil(8), size[1].div_ceil(8)) }
        };
        let fixed = || {
            let (first, bounce) = both(
                || fill("transmittance", &[], false, (1, &t.transmittance), TRANSMITTANCE),
                || fill("bounce", &[1, 2], false, (1, &bounce), BOUNCE),
            );
            [first, bounce, fill("irradiance", &[1, 2], true, (2, &t.irradiance), IRRADIANCE)]
        };
        let moving = || {
            both(
                || fill("sky", &[1, 2], true, (2, &t.sky), SKY),
                || fill("air", &[1, 2], true, (3, &t.air), AIR),
            )
        };

        let layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sky"),
            entries: &[texture_entry(0, wgpu::TextureSampleType::Depth)],
        });
        // Air dims blue more than red. One blend factor per colour needs a feature most
        // GPUs have, Apple's included. Elsewhere all colours dim alike.
        let tinted = gpu.device.features().contains(wgpu::Features::DUAL_SOURCE_BLENDING);
        let output = if tinted { include_str!("shaders/sky_tinted.wgsl") } else { include_str!("shaders/sky_plain.wgsl") };
        let enable = if tinted { "enable dual_source_blending;" } else { "" };
        let source = [enable, GLOBALS, ATMOSPHERE, shadow::WGSL, include_str!("shaders/moon.wgsl"), include_str!("shaders/sky.wgsl"), output].join("\n");
        let module = gpu.device.shad(wgpu::ShaderModuleDescriptor {
            label: Some("sky"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let mut blend = OVER_BACKGROUND;
        if tinted {
            blend.color.dst_factor = wgpu::BlendFactor::Src1;
        }
        // The image's alpha belongs to ambient occlusion.
        blend.alpha.src_factor = wgpu::BlendFactor::Zero;
        blend.alpha.dst_factor = wgpu::BlendFactor::One;
        let draw = || gpu.fullscreen_pipeline("sky", &module, &[&globals.layout, &shadow.layout, &layout], HDR_FORMAT, Some(blend));
        let ((fixed, (sky, air)), pipeline) = both(|| both(fixed, moving), draw);
        let moving = [sky, air];
        let bind_group = Self::bind(gpu, &layout, targets);
        Self { fixed, moving, filled_for: None, #[cfg(test)] bounce, pipeline, layout, bind_group }
    }

    fn bind(gpu: &Gpu, layout: &wgpu::BindGroupLayout, targets: &Targets) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky"),
            layout,
            entries: &[view_entry(0, &targets.depth)],
        })
    }

    pub fn resize(&mut self, gpu: &Gpu, targets: &Targets) {
        self.bind_group = Self::bind(gpu, &self.layout, targets);
    }

    /// Fill the tables for this frame. Must run before anything that is lit.
    pub fn prepare(&mut self, globals: &Globals, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("sky tables"),
            timestamp_writes: None,
        });
        if self.filled_for != Some(globals.haze) {
            self.fixed.iter().for_each(|f| f.run(&mut pass));
            self.filled_for = Some(globals.haze);
        }
        self.moving.iter().for_each(|f| f.run(&mut pass));
    }

    pub fn draw(&self, globals: &Globals, targets: &Targets, shadow: &Shadow, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = color_pass(encoder, "sky", &targets.hdr, wgpu::LoadOp::Load);
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &shadow.bind_group, &[]);
        pass.set_bind_group(2, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    //! The tables against a slow, direct march in f64 of the same air.


    use glam::{DVec3, Vec4};

    use super::*;
    use crate::planet::{PLANET_RADIUS, east_north_up};
    use crate::renderer::Renderer;
    use crate::view::View;

    const RAYLEIGH: DVec3 = DVec3::new(5.802e-3, 13.558e-3, 33.1e-3);
    const OZONE: DVec3 = DVec3::new(0.650e-3, 1.881e-3, 0.085e-3);

    struct Case {
        height: f64,
        /// Degrees above level, and metres away.
        pitch: f64,
        distance: f64,
        sun: f64,
    }

    /// Optical depth from `a` to `b` in planet space, metres: air without ozone, then all of it.
    fn depth(haze: &Haze, a: DVec3, b: DVec3) -> (DVec3, DVec3) {
        let n = 40_000;
        let step = (b - a).length() * 1e-3 / n as f64;
        let mut sum = (DVec3::ZERO, DVec3::ZERO);
        for i in 0..n {
            let h = (a.lerp(b, (i as f64 + 0.5) / n as f64).length() - PLANET_RADIUS).max(0.0);
            let low = haze.density as f64 * (-((h - haze.floor as f64).max(0.0)) / haze.depth as f64).exp();
            let air = RAYLEIGH * (-h / 8000.0).exp() + DVec3::splat(4.4e-3 * (-h / 1200.0).exp() + low);
            let ozone = OZONE * (1.0 - (h - 25_000.0).abs() / 15_000.0).max(0.0);
            sum.0 += air * step;
            sum.1 += (air + ozone) * step;
        }
        sum
    }

    /// Runs `body` on the GPU for each point: `p` is eye-relative metres, `out` takes three vec4f.
    fn ask(gpu: &Gpu, renderer: &Renderer, points: &[Vec4]) -> Vec<[Vec4; 3]> {
        use wgpu::util::DeviceExt;
        let source = [GLOBALS, ATMOSPHERE, include_str!("shaders/sky_lut.wgsl"), include_str!("shaders/sky_test.wgsl")];
        let module = gpu.device.shad(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(source.join("\n").into()),
        });
        let pipeline = gpu.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &module,
            entry_point: Some("ask"),
            compilation_options: Default::default(),
            cache: None,
        });
        let input = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(points),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let size = (points.len() * 48) as u64;
        let buffer = |usage| {
            gpu.device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage, mapped_at_creation: false })
        };
        let output = buffer(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
        let read = buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ);
        let g = &renderer.globals;
        let mut shared = vec![wgpu::BindGroupEntry { binding: 0, resource: g.buffer.as_entire_binding() }];
        shared.extend(g.air.entries().into_iter().filter(|e| [1, 2, 5].contains(&e.binding)));
        let own = [
            view_entry(0, &renderer.sky.bounce),
            wgpu::BindGroupEntry { binding: 4, resource: input.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 5, resource: output.as_entire_binding() },
        ];
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            for (i, entries) in [&shared[..], &own[..]].into_iter().enumerate() {
                let layout = &pipeline.get_bind_group_layout(i as u32);
                let group =
                    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries });
                pass.set_bind_group(i as u32, &group, &[]);
            }
            pass.dispatch_workgroups(points.len() as u32, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &read, 0, size);
        gpu.queue.submit([encoder.finish()]);
        read.map_async(wgpu::MapMode::Read, .., |r| r.unwrap());
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = read.get_mapped_range(..).unwrap();
        bytemuck::pod_collect_to_vec::<u8, [Vec4; 3]>(&data)
    }

    #[test]
    fn tables_match_a_direct_march() {
        let instance = crate::gpu::instance();
        let gpu = Gpu::new(&instance, None);
        let planet = &crate::flight::test_bodies().planet;
        let size = (16, 16);
        let mut renderer = Renderer::for_orbit(&gpu, planet.clone(), size, wgpu::TextureFormat::Rgba8UnormSrgb);
        let case = |height, pitch, distance, sun| Case { height, pitch, distance, sun };
        let cases = [
            case(2.0, 0.0, 30.0, 20.0),
            case(2.0, 1.0, 4_000.0, 20.0),
            case(2.0, 2.0, 40_000.0, 5.0),
            case(700.0, -3.0, 9_000.0, 5.0),
            case(700.0, 0.0, 60_000.0, 1.0),
            case(3_000.0, -8.0, 18_000.0, 12.0),
            case(11_000.0, -20.0, 30_000.0, 12.0),
            case(11_000.0, -3.0, 190_000.0, 12.0),
            case(60_000.0, -45.0, 82_000.0, 30.0),
            case(400_000.0, -90.0, 399_000.0, 30.0),
            case(400_000.0, -40.0, 650_000.0, 10.0),
            case(400_000.0, -20.5, 1_600_000.0, 10.0),
        ];
        let mut worst = 0.0f64;
        for c in &cases {
            let up = planet.site().landing;
            let (east, north, _) = east_north_up(up);
            let eye = up * (PLANET_RADIUS + c.height);
            let sun_dir = (east * c.sun.to_radians().cos() + up * c.sun.to_radians().sin()).as_vec3();
            let level = (east * 0.8 + north * 0.6).normalize();
            let view = View { eye, rotation: View::look_at(eye, eye + level, up), fov_y: 1.0, sun_dir, time: 0.0 };
            let target = gpu.target("test", size, wgpu::TextureFormat::Rgba8UnormSrgb);
            renderer.render(&gpu, &view, &target);
            let pos = (level * c.pitch.to_radians().cos() + up * c.pitch.to_radians().sin()) * c.distance;
            let [through, light, slow] = ask(&gpu, &renderer, &[pos.as_vec3().extend(0.0)])[0];
            let sunlight = ask(&gpu, &renderer, &[pos.as_vec3().extend(1.0)])[0][0];
            let haze = renderer.globals.haze;
            let there = eye + pos;
            let want = (-depth(&haze, eye, there).0).exp();
            // Out of the top of the air towards the sun.
            let s = view.sun_dir.as_dvec3().normalize();
            let b = there.dot(s);
            let top = PLANET_RADIUS + 100_000.0;
            let out = -b + (b * b - there.length_squared() + top * top).sqrt();
            let want_sun = (-depth(&haze, there, there + s * out).1).exp();
            let off = (through.truncate().as_dvec3() - want).abs().max_element();
            let off_sun = (sunlight.truncate().as_dvec3() - want_sun).abs().max_element();
            let off_light = ((light - slow).truncate().abs() / (slow.truncate() + 0.1)).max_element() as f64;
            println!(
                "{:>7} m {:>5} deg {:>9} m: through {:.4?} off {off:.4}, sun off {off_sun:.4}, light {:.4?} off {:.1}%",
                c.height, c.pitch, c.distance, want.to_array(), slow.truncate().to_array(), off_light * 100.0
            );
            worst = worst.max(off).max(off_sun).max(off_light * 0.5);
        }
        assert!(worst < 0.01, "tables are off by {worst}");
    }
}
