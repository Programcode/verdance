//! Light that needs the finished depth image: ambient occlusion in crevices, and
//! mist near the ground with sunbeams through it.

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec3, Vec4};

use crate::gpu::{Gpu, HDR_FORMAT, Later, OVER_BACKGROUND, texture_entry};
use crate::planet::{PLANET_RADIUS, Planet, east_north_up};
use crate::quality::Quality;
use crate::renderer::{Globals, NEAR, Targets, color_pass};
use crate::shadow::{self, Shadow};

/// Sunbeams brighter than thin mist would make them, so it can stay thin and leave darks dark.
const SHAFTS: f32 = 2.4;
const OCCLUSION_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// Matches `Lens` in shaders/lens.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Lens {
    right: Vec4,
    up: Vec4,
    forward: Vec4,
    mist: Vec4,
    mist_slope: Vec4,
    quality: Vec4,
}

/// Mist lies on a tilted plane that follows the broad shape of the ground nearby.
#[derive(Clone, Copy, Debug)]
pub struct Mist {
    /// Height of the mist floor under the eye, metres above sea level.
    pub floor: f64,
    /// Metres of climb per metre along world axes.
    pub slope: Vec3,
    /// Height over which it thins to a third.
    pub thickness: f32,
    /// Share of light lost per metre at the floor, close to the eye.
    pub density: f32,
    pub reach: f32,
}

impl Default for Mist {
    fn default() -> Self {
        Self { floor: 0.0, slope: Vec3::ZERO, thickness: 26.0, density: 0.0022, reach: 6_000.0 }
    }
}

impl Mist {
    /// Lay the mist along the broad shape of the ground below `eye`, so it fills
    /// valleys and leaves ridges clear.
    fn follow(&mut self, planet: &Planet, eye: DVec3) {
        const SPAN: f64 = 500.0;
        let (east, north, up) = east_north_up(eye.normalize());
        let height = |e: f64, n: f64| {
            let dir = (up * PLANET_RADIUS + east * e + north * n).normalize();
            planet.height(dir, 1200.0).max(0.0)
        };
        let (e0, e1, n0, n1) = (height(-SPAN, 0.0), height(SPAN, 0.0), height(0.0, -SPAN), height(0.0, SPAN));
        self.floor = (e0 + e1 + n0 + n1) * 0.25;
        let climb = |a: f64, b: f64| ((b - a) / (2.0 * SPAN)).clamp(-0.5, 0.5);
        self.slope = (east * climb(e0, e1) + north * climb(n0, n1)).as_vec3();
    }
}

struct Pass {
    pipeline: Later<wgpu::RenderPipeline>,
    layout: wgpu::BindGroupLayout,
}

pub struct Light {
    pub mist: Mist,
    quality: Quality,
    lens: wgpu::Buffer,
    /// Seen only from nearby, like the mist, so both are made after the first view.
    occlude: Pass,
    occlude_apply: Pass,
    march: Pass,
    march_apply: Pass,
    screen: Screen,
}

/// Images and bindings that depend on the screen size.
struct Screen {
    copy: wgpu::TextureView,
    occlusion: wgpu::TextureView,
    mist: wgpu::TextureView,
    occlude: wgpu::BindGroup,
    occlude_apply: wgpu::BindGroup,
    march: wgpu::BindGroup,
    march_apply: wgpu::BindGroup,
}

fn lens_entry() -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

impl Light {
    pub fn new(gpu: &Gpu, globals: &Globals, targets: &Targets, shadow: &Shadow, quality: Quality) -> Self {
        let lens = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("lens"),
            size: size_of::<Lens>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        const LENS: &str = include_str!("shaders/lens.wgsl");
        let depth = wgpu::TextureSampleType::Depth;
        let float = wgpu::TextureSampleType::Float { filterable: true };
        let pass = |label: &'static str, parts: &'static [&'static str], entries: &[_], shadowed: bool, format, blend| {
            let layout = gpu
                .device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries });
            let mut layouts = vec![globals.layout.clone(), layout.clone()];
            if shadowed {
                layouts.insert(1, shadow.layout.clone());
            }
            let pipeline = gpu.later("light shader", move |gpu| {
                let module = gpu.shader_parts(label, parts);
                gpu.fullscreen_pipeline(label, &module, &layouts.iter().collect::<Vec<_>>(), format, blend)
            });
            Pass { pipeline, layout }
        };
        let occlude = pass(
            "occlusion",
            &[LENS, include_str!("shaders/occlusion.wgsl")],
            &[lens_entry(), texture_entry(1, depth)],
            false,
            OCCLUSION_FORMAT,
            None,
        );
        let occlude_apply = pass(
            "occlusion apply",
            &[LENS, include_str!("shaders/occlusion_apply.wgsl")],
            &[lens_entry(), texture_entry(1, depth), texture_entry(2, float), texture_entry(3, float)],
            false,
            HDR_FORMAT,
            None,
        );
        let march = pass(
            "mist",
            &[LENS, shadow::WGSL, include_str!("shaders/mist.wgsl")],
            &[lens_entry(), texture_entry(1, depth)],
            true,
            HDR_FORMAT,
            None,
        );
        let march_apply = pass(
            "mist apply",
            &[include_str!("shaders/mist_apply.wgsl")],
            &[texture_entry(0, depth), texture_entry(1, float)],
            false,
            HDR_FORMAT,
            Some(OVER_BACKGROUND),
        );
        let screen = Screen::new(gpu, targets, &lens, [&occlude, &occlude_apply, &march, &march_apply]);
        Self { mist: Mist::default(), quality, lens, occlude, occlude_apply, march, march_apply, screen }
    }

    /// Recreate whatever depends on the screen size.
    pub fn resize(&mut self, gpu: &Gpu, targets: &Targets) {
        self.screen = Screen::new(
            gpu,
            targets,
            &self.lens,
            [&self.occlude, &self.occlude_apply, &self.march, &self.march_apply],
        );
    }

    /// Call once per frame before the passes below.
    pub fn update(&mut self, gpu: &Gpu, globals: &Globals, planet: &Planet) {
        let view = &globals.view;
        self.mist.follow(planet, view.eye);
        let [w, h] = globals.frame.size;
        let tan = (view.fov_y as f64 * 0.5).tan();
        let axis = |v: DVec3, w: f32| (view.rotation * v).as_vec3().extend(w);
        let mut lens = Lens {
            right: axis(DVec3::X * tan * (w / h) as f64, NEAR),
            up: axis(DVec3::Y * tan, 0.0),
            forward: axis(DVec3::NEG_Z, 0.0),
            mist: Vec4::new(self.mist.floor as f32, self.mist.thickness, self.mist.density, self.mist.reach),
            mist_slope: self.mist.slope.extend(self.quality.mist_steps as f32),
            quality: Vec4::new(self.quality.occlusion_slices as f32, self.quality.occlusion_steps as f32, SHAFTS, 0.0),
        };
        lens.up.w = 0.0;
        gpu.queue.write_buffer(&self.lens, 0, bytemuck::bytes_of(&lens));
    }

    /// Darken crevices. Runs on the opaque image, before water, haze and clouds.
    pub fn draw_occlusion(&self, globals: &Globals, targets: &Targets, encoder: &mut wgpu::CommandEncoder) {
        let (Some(occlude), Some(apply)) = (self.occlude.pipeline.get(), self.occlude_apply.pipeline.get()) else { return };
        fill(encoder, "occlusion", &self.screen.occlusion, occlude, &[&globals.bind_group, &self.screen.occlude]);
        encoder.copy_texture_to_texture(
            targets.hdr.texture().as_image_copy(),
            self.screen.copy.texture().as_image_copy(),
            targets.hdr.texture().size(),
        );
        fill(
            encoder,
            "occlusion apply",
            &targets.hdr,
            apply,
            &[&globals.bind_group, &self.screen.occlude_apply],
        );
    }

    /// Use the mist without drawing any. Group 0 is bound.
    pub fn touch(&self, shadow: &Shadow, pass: &mut wgpu::RenderPass<'_>) {
        let (Some(march), Some(apply)) = (self.march.pipeline.get(), self.march_apply.pipeline.get()) else { return };
        pass.set_pipeline(march);
        pass.set_bind_group(1, &shadow.bind_group, &[]);
        pass.set_bind_group(2, &self.screen.march, &[]);
        pass.draw(0..1, 0..1);
        pass.set_pipeline(apply);
        pass.set_bind_group(1, &self.screen.march_apply, &[]);
        pass.draw(0..1, 0..1);
    }

    /// Lay sunlit mist over everything else.
    pub fn draw(&self, globals: &Globals, targets: &Targets, shadow: &Shadow, encoder: &mut wgpu::CommandEncoder) {
        // High above the mist there is nothing to see.
        if globals.frame.eye_height as f64 - self.mist.floor > self.mist.reach as f64 {
            return;
        }
        let (Some(march), Some(apply)) = (self.march.pipeline.get(), self.march_apply.pipeline.get()) else { return };
        fill(
            encoder,
            "mist",
            &self.screen.mist,
            march,
            &[&globals.bind_group, &shadow.bind_group, &self.screen.march],
        );
        let mut pass = color_pass(encoder, "mist apply", &targets.hdr, wgpu::LoadOp::Load);
        pass.set_pipeline(apply);
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &self.screen.march_apply, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn fill(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    target: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    groups: &[&wgpu::BindGroup],
) {
    let mut rp = color_pass(encoder, label, target, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
    rp.set_pipeline(pipeline);
    for (i, g) in groups.iter().enumerate() {
        rp.set_bind_group(i as u32, *g, &[]);
    }
    rp.draw(0..3, 0..1);
}

impl Screen {
    fn new(gpu: &Gpu, targets: &Targets, lens: &wgpu::Buffer, passes: [&Pass; 4]) -> Self {
        let half = (targets.size.0.div_ceil(2), targets.size.1.div_ceil(2));
        let copy = gpu.target("hdr copy", targets.size, HDR_FORMAT);
        let occlusion = gpu.target("occlusion", half, OCCLUSION_FORMAT);
        let mist = gpu.target("mist", half, HDR_FORMAT);
        let bind = |pass: &Pass, resources: &[wgpu::BindingResource<'_>]| {
            let entries: Vec<_> = resources
                .iter()
                .enumerate()
                .map(|(i, r)| wgpu::BindGroupEntry { binding: i as u32, resource: r.clone() })
                .collect();
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("light"),
                layout: &pass.layout,
                entries: &entries,
            })
        };
        let tex = |view| wgpu::BindingResource::TextureView(view);
        let l = lens.as_entire_binding();
        let d = tex(&targets.depth);
        Self {
            occlude: bind(passes[0], &[l.clone(), d.clone()]),
            occlude_apply: bind(passes[1], &[l.clone(), d.clone(), tex(&occlusion), tex(&copy)]),
            march: bind(passes[2], &[l, d.clone()]),
            march_apply: bind(passes[3], &[d, tex(&mist)]),
            copy,
            occlusion,
            mist,
        }
    }
}
