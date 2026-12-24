//! Volumetric clouds on a shell around the planet.
//!
//! Noise and weather are painted once at startup. Each frame `prepare` draws the
//! cloud shadow map, then `draw` marches the layer at low resolution, blends it
//! with the last frame and lays it over the image.

use bytemuck::{Pod, Zeroable};
use glam::{DVec2, DVec3, DVec4, Vec4};
use wgpu::TextureFormat as Format;

use crate::gpu::{Gpu, HDR_FORMAT, OVER_BACKGROUND, both, texture_entry};
use crate::kept::painted;
use crate::planet::{PLANET_RADIUS, Site, east_north_up};
use crate::renderer::{Globals, Targets, color_pass};
use crate::session::note_card;
use crate::storm;

const FIELD: &str = include_str!("shaders/clouds_field.wgsl");
/// `cloud_shadow(pos)`, for lit passes. Its bindings are group 1, 4 to 6.
pub const SHADOW_WGSL: &str = include_str!("shaders/clouds_shadow_map.wgsl");

const BIG_NOISE: u32 = 128;
const FINE_NOISE: u32 = 64;
const GLOBE: u32 = 1024;
const SITE_MAP: u32 = 2048;
const STORM_MAP: u32 = 1024;
/// The winds that wind up the world's weather. Smooth, so a small map will do.
const FLOW: u32 = 384;
/// Half width of the fine weather map around the landmark.
const SITE_REACH: f64 = 560_000.0;
const SHADE: u32 = 256;
const LEVELS: usize = 3;
const BLUE: u32 = 64;

/// Metres covered by one repeat of each noise.
const TILES: [f64; 4] = [13_000.0, 47_000.0, 2_300.0, 310.0];
/// High cloud: metres per repeat across the wind, and how much of the length along it is taken out.
const HIGH_TILE: f64 = 16_000.0;
const STRETCH: f64 = 0.68;
/// Metres per second, east and north at the landmark.
const WIND: DVec2 = DVec2::new(9.0, 3.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Low,
    Medium,
    High,
    /// For single pictures: no help from earlier frames, so every pixel is marched.
    Still,
}

struct Budget {
    steps: u32,
    light_steps: u32,
    /// Screen pixels per cloud pixel, along each side.
    scale: u32,
    /// Cloud pixels per traced pixel, along each side.
    pattern: u32,
}

impl Quality {
    fn budget(self) -> Budget {
        let (steps, light_steps, scale, pattern) = match self {
            Quality::Low => (32, 2, 3, 2),
            Quality::Medium => (48, 3, 2, 2),
            Quality::High => (72, 4, 2, 1),
            Quality::Still => (128, 4, 2, 1),
        };
        Budget { steps, light_steps, scale, pattern }
    }
}

/// How much of the picture the far layer makes up, at `height` metres. The march fades out
/// between the two heights and is not run beyond them.
fn far_share(height: f64) -> f32 {
    let x = ((height - 3.0e6) / 4.0e6).clamp(0.0, 1.0);
    (x * x * (3.0 - 2.0 * x)) as f32
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Field {
    site: Vec4,
    east: Vec4,
    north: Vec4,
    noise: [Vec4; 4],
    steps: [u32; 4],
    pick: Vec4,
    shift: Vec4,
    wind: Vec4,
    high: Vec4,
    far: Vec4,
    storm: [Vec4; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ShadeLevel {
    x: Vec4,
    y: Vec4,
    center: Vec4,
}

/// The cloud shadow map as lit passes see it. Matches `CloudShade` in clouds_shadow_map.wgsl.
pub struct CloudShade {
    pub uniform: wgpu::Buffer,
    pub map: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
}

impl CloudShade {
    pub fn new(gpu: &Gpu) -> Self {
        Self {
            uniform: uniform(gpu, "cloud shade", 32 + 16 * LEVELS),
            map: Self::texture(gpu, "cloud shade"),
            sampler: gpu.device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("cloud shade"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
        }
    }

    fn texture(gpu: &Gpu, label: &str) -> wgpu::TextureView {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: SHADE, height: SHADE, depth_or_array_layers: LEVELS as u32 + 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: Format::Rgba16Float,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let array = Some(wgpu::TextureViewDimension::D2Array);
        texture.create_view(&wgpu::TextureViewDescriptor { dimension: array, ..Default::default() })
    }

    /// Layout entries for bindings 4, 5 and 6.
    pub fn layout_entries() -> [wgpu::BindGroupLayoutEntry; 3] {
        let stages = wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE;
        [
            entry(4, stages, uniform_type()),
            entry(5, stages, texture_type(wgpu::TextureViewDimension::D2Array)),
            entry(6, stages, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
        ]
    }

    pub fn entries(&self) -> [wgpu::BindGroupEntry<'_>; 3] {
        [
            wgpu::BindGroupEntry { binding: 4, resource: self.uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&self.map) },
            wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&self.sampler) },
        ]
    }
}

/// The shadow map's frame: across the sunlight, x level with the ground under `up`.
#[derive(Clone, Copy, Default)]
struct ShadeAxes {
    sun: DVec3,
    up: DVec3,
    x: DVec3,
    y: DVec3,
}

struct Sized {
    trace: wgpu::BindGroup,
    traced: (u32, u32),
    /// Each blends into its own texture from the other's.
    blend: [wgpu::BindGroup; 2],
    over: [wgpu::BindGroup; 2],
    size: (u32, u32),
}

pub struct Clouds {
    pub shade: CloudShade,
    quality: Quality,
    site: Site,
    field: wgpu::Buffer,
    field_group: wgpu::BindGroup,
    seen_group: wgpu::BindGroup,
    levels: wgpu::Buffer,
    /// Draw the shadow map, then soften it.
    shade_steps: [(wgpu::ComputePipeline, wgpu::BindGroup); 2],
    trace_pipeline: wgpu::ComputePipeline,
    blend_pipeline: wgpu::ComputePipeline,
    over_pipeline: wgpu::RenderPipeline,
    trace_layout: wgpu::BindGroupLayout,
    blend_layout: wgpu::BindGroupLayout,
    over_layout: wgpu::BindGroupLayout,
    blue: wgpu::TextureView,
    sized: Sized,
    /// Where each level of the shadow map was last drawn: middle, then half widths, along the axes.
    shade_at: [DVec4; LEVELS],
    shade_axes: ShadeAxes,
    /// Whether the last frame was marched, or seen from too far for that.
    marched: bool,
    /// Counts drawn frames since the picture last had to start over.
    age: u32,
}

impl Clouds {
    pub fn new(gpu: &Gpu, globals: &Globals, targets: &Targets, shade: CloudShade, site: &Site) -> Self {
        let compute = wgpu::ShaderStages::COMPUTE;
        let drawing = compute | wgpu::ShaderStages::FRAGMENT;
        let (((globe, near, storm), big), (fine, blue)) = both(
            || both(|| paint_weather(gpu, site), || fill_noise(gpu, BIG_NOISE, 0)),
            || both(|| fill_noise(gpu, FINE_NOISE, 1), || blue_noise(gpu)),
        );

        let sampler = |address, label| {
            gpu.device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some(label),
                address_mode_u: address,
                address_mode_v: address,
                address_mode_w: address,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            })
        };
        let tiled = sampler(wgpu::AddressMode::Repeat, "cloud noise");
        let clamped = sampler(wgpu::AddressMode::ClampToEdge, "cloud maps");

        let field = uniform(gpu, "cloud field", size_of::<Field>());
        let field_entries = [
            entry(0, drawing, uniform_type()),
            entry(1, drawing, texture_type(wgpu::TextureViewDimension::Cube)),
            entry(2, drawing, texture_type(wgpu::TextureViewDimension::D2)),
            entry(3, drawing, texture_type(wgpu::TextureViewDimension::D3)),
            entry(7, compute, texture_type(wgpu::TextureViewDimension::D3)),
            entry(8, drawing, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            entry(9, drawing, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            entry(10, drawing, texture_type(wgpu::TextureViewDimension::D2)),
        ];
        use wgpu::BindingResource::{Sampler, TextureView};
        let bound = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let field_bound = [
            bound(0, field.as_entire_binding()),
            bound(1, TextureView(&globe)),
            bound(2, TextureView(&near)),
            bound(3, TextureView(&big)),
            bound(7, TextureView(&fine)),
            bound(8, Sampler(&tiled)),
            bound(9, Sampler(&clamped)),
            bound(10, TextureView(&storm)),
        ];
        let make_group = |layout, entries: &[_]| {
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("cloud field"), layout, entries })
        };
        // Drawing the shadow map can't also read it, so that pass gets the field alone.
        let field_layout = layout(gpu, "cloud field", &field_entries);
        let field_group = make_group(&field_layout, &field_bound);

        let levels = uniform(gpu, "cloud shade levels", size_of::<[ShadeLevel; LEVELS]>());
        let array = wgpu::TextureViewDimension::D2Array;
        let raw = CloudShade::texture(gpu, "cloud shade raw");
        let shade_entries = [
            entry(0, compute, uniform_type()),
            entry(1, compute, storage_type(Format::Rgba16Float, array)),
            entry(2, compute, texture_type(array)),
        ];
        let shade_layout = layout(gpu, "cloud shade", &shade_entries[..2]);
        let soften_layout = layout(gpu, "cloud shade soften", &shade_entries);
        let shade_group = group(gpu, &shade_layout, &[levels.as_entire_binding(), TextureView(&raw)]);
        let soften_group =
            group(gpu, &soften_layout, &[levels.as_entire_binding(), TextureView(&shade.map), TextureView(&raw)]);

        let seen_layout = layout(gpu, "clouds seen", &[&field_entries[..], &CloudShade::layout_entries()].concat());
        let seen_group = make_group(&seen_layout, &[&field_bound[..], &shade.entries()].concat());

        let d2 = wgpu::TextureViewDimension::D2;
        let loaded = wgpu::TextureSampleType::Float { filterable: false };
        let trace_layout = layout(
            gpu,
            "cloud trace",
            &[
                texture_entry(0, wgpu::TextureSampleType::Depth),
                texture_entry(1, loaded),
                entry(2, compute, storage_type(HDR_FORMAT, d2)),
                entry(3, compute, storage_type(Format::R32Float, d2)),
            ],
        );
        let blend_layout = layout(
            gpu,
            "cloud blend",
            &[
                texture_entry(0, loaded),
                texture_entry(1, loaded),
                texture_entry(2, wgpu::TextureSampleType::Float { filterable: true }),
                entry(3, compute, storage_type(HDR_FORMAT, d2)),
            ],
        );
        let over_layout = layout(
            gpu,
            "cloud over",
            &[texture_entry(0, wgpu::TextureSampleType::Depth), texture_entry(1, loaded)],
        );

        let pipeline = |label: &str, source: &str, entry: &str, field, last: &wgpu::BindGroupLayout| {
            let module = gpu.shader_parts(label, &[FIELD, SHADOW_WGSL, source]);
            compute_pipeline(gpu, label, &module, entry, &[&globals.layout, field, last])
        };
        let shade_source = include_str!("shaders/clouds_shade.wgsl");
        let shading = |entry, last| pipeline("cloud shade", shade_source, entry, &field_layout, last);
        let trace = || pipeline("cloud trace", include_str!("shaders/clouds_trace.wgsl"), "trace", &seen_layout, &trace_layout);
        let blend = || pipeline("cloud blend", include_str!("shaders/clouds_blend.wgsl"), "blend_frames", &seen_layout, &blend_layout);
        let over = || {
            let module = gpu.shader_parts("cloud over", &[FIELD, SHADOW_WGSL, include_str!("shaders/clouds_over.wgsl")]);
            let groups = [&globals.layout, &seen_layout, &over_layout];
            gpu.fullscreen_pipeline("cloud over", &module, &groups, HDR_FORMAT, Some(OVER_BACKGROUND))
        };
        let ((shade_pipeline, soften_pipeline), (trace_pipeline, (blend_pipeline, over_pipeline))) = both(
            || both(|| shading("draw_shade", &shade_layout), || shading("soften_shade", &soften_layout)),
            || both(trace, || both(blend, over)),
        );
        let shade_steps = [(shade_pipeline, shade_group), (soften_pipeline, soften_group)];

        let quality = Quality::Medium;
        let sized = Sized::new(gpu, targets, &quality.budget(), &trace_layout, &blend_layout, &over_layout, &blue);
        Self {
            shade,
            quality,
            site: *site,
            field,
            field_group,
            seen_group,
            levels,
            shade_steps,
            trace_pipeline,
            blend_pipeline,
            over_pipeline,
            trace_layout,
            blend_layout,
            over_layout,
            blue,
            sized,
            shade_at: [DVec4::ZERO; LEVELS],
            shade_axes: ShadeAxes::default(),
            marched: false,
            age: 0,
        }
    }

    pub fn resize(&mut self, gpu: &Gpu, targets: &Targets) {
        self.sized = Sized::new(
            gpu,
            targets,
            &self.quality.budget(),
            &self.trace_layout,
            &self.blend_layout,
            &self.over_layout,
            &self.blue,
        );
        self.age = 0;
    }

    pub fn settings(&self) -> String {
        let b = self.quality.budget();
        let blend = if self.quality == Quality::Still { "each frame alone" } else { "blended over frames" };
        format!("{:?} ({} steps, 1/{} size, 1 of {} pixels a frame, {blend})", self.quality, b.steps, b.scale, b.pattern * b.pattern)
    }

    /// Forget earlier frames, after a cut.
    pub fn start_over(&mut self) {
        self.age = 0;
    }

    pub fn set_quality(&mut self, gpu: &Gpu, targets: &Targets, quality: Quality) {
        if quality != self.quality {
            self.quality = quality;
            self.resize(gpu, targets);
        }
    }

    /// Draw the shadow map. Call before anything that uses `cloud_shadow`.
    pub fn prepare(&mut self, gpu: &Gpu, globals: &Globals, encoder: &mut wgpu::CommandEncoder) {
        let view = &globals.view;
        let budget = self.quality.budget();
        let (east, north, up) = east_north_up(self.site.landmark);
        let drift = (east * WIND.x + north * WIND.y) * view.time;
        let noise = [0, 1, 2, 3].map(|i| {
            // The shader swaps axes on the second and fourth noise so their grids never line up.
            let at = (view.eye - drift) / TILES[i];
            let at = [at, DVec3::new(at.y, at.z, at.x), at, DVec3::new(at.z, at.x, at.y)][i];
            (at - at.floor()).as_vec3().extend((1.0 / TILES[i]) as f32)
        });
        let wind = (east * 0.8 + north * 0.6).normalize();
        let at = view.eye - drift * 2.0;
        let high = (at - wind * at.dot(wind) * STRETCH) / HIGH_TILE;
        // Revisit every pixel of the pattern in turn, corners first.
        let n = if budget.pattern == 2 { [(0, 0), (1, 1), (1, 0), (0, 1)][self.age as usize % 4] } else { (0, 0) };
        let reuse = self.quality != Quality::Still && self.age > 0;
        // Last frame's clouds are only there to build on if they were marched.
        let blend = reuse && self.marched;
        let pixel = 2.0 * (view.fov_y * 0.5).tan() / globals.frame.size[1] * budget.scale as f32;
        let still = self.quality == Quality::Still;
        let shift = |step: f32| if still { (self.age as f32 * step + 0.5).fract() - 0.5 } else { 0.0 };
        let height = view.eye.length() - PLANET_RADIUS;
        let far = far_share(height);
        let fray = ((height - 600_000.0) / 120_000.0).clamp(0.0, 1.0) as f32;
        // From high up the clouds are flat, and further out the far layer takes over: fewer steps will do.
        let steps = (budget.steps as f32 * (1.0 - fray * 0.16) * (1.0 - far * 0.5)) as u32;
        let field = Field {
            site: up.as_vec3().extend(SITE_REACH as f32),
            east: east.as_vec3().extend(0.0),
            north: north.as_vec3().extend(0.0),
            noise,
            steps: [steps, budget.light_steps, budget.scale, budget.pattern],
            pick: Vec4::new(n.0 as f32, n.1 as f32, blend as u32 as f32, pixel),
            shift: Vec4::new(shift(0.754_877_67), shift(0.569_840_3), 0.0, 0.0),
            wind: wind.as_vec3().extend(STRETCH as f32),
            high: (high - high.floor()).as_vec3().extend((1.0 / HIGH_TILE) as f32),
            far: Vec4::new(far, fray, 0.0, 0.0),
            storm: storm_axes(storm::REACH as f32),
        };
        gpu.queue.write_buffer(&self.field, 0, bytemuck::bytes_of(&field));

        // Clouds drift slowly, so in play every other frame redraws one level and the others stay where they were.
        // The map also keeps its axes until the sun or the player has really moved: turning them
        // a little each frame would slide its texels across the ground.
        let sun = view.sun_dir.as_dvec3().normalize();
        let overhead = view.eye.normalize();
        let held = &self.shade_axes;
        let all = !reuse || held.sun.distance(sun) > 4e-4 || held.up.distance(overhead) > 0.1;
        if all {
            // One axis level with the ground, so the other can be squeezed by the sun's slant.
            let x = overhead.cross(sun).try_normalize().unwrap_or_else(|| sun.any_orthonormal_vector());
            self.shade_axes = ShadeAxes { sun, up: overhead, x, y: sun.cross(x) };
        }
        let ShadeAxes { sun, x, y, .. } = self.shade_axes;
        let forward = view.forward();
        let b = forward.dot(view.eye);
        let disc = b * b - (view.eye.length_squared() - PLANET_RADIUS * PLANET_RADIUS);
        let ahead = if b < 0.0 && disc > 0.0 { -b - disc.sqrt() } else { (2.0 * PLANET_RADIUS * height.max(1.0)).sqrt() };
        // Fit the finest level to what the lens takes in. Sizes come in steps and centres
        // snap to whole texels, which keeps shadow edges from crawling.
        let [w, h] = globals.frame.size;
        let across = ahead.min(height * 2.0 + 6_000.0) * ((view.fov_y * 0.5).tan() * w / h) as f64 * 1.2;
        let finest = ((height * 0.5).min(across).max(6_000.0).log2() * 2.0).ceil() * 0.5;
        let levels: [ShadeLevel; LEVELS] = std::array::from_fn(|i| {
            let draw = all || self.age as usize % (LEVELS * 2) == i * 2 + 1;
            if draw {
                let half = finest.exp2() * 4f64.powi(i as i32);
                let focus = (view.eye + forward * ahead.min(half * 0.6 + height * 1.5)).normalize();
                // Low sun squeezes the ground along y. Leave room for hills and the planet's curve.
                let slant = focus.dot(sun).abs();
                let tall = (half * slant + half * half / (2.0 * PLANET_RADIUS) + 2_500.0).min(half);
                let snap = |axis: DVec3, half: f64| {
                    let texel = half * 2.0 / SHADE as f64;
                    ((focus * PLANET_RADIUS).dot(axis) / texel).round() * texel
                };
                self.shade_at[i] = DVec4::new(snap(x, half), snap(y, tall), half, tall);
            }
            let at = self.shade_at[i];
            let center = DVec4::new(at.x - view.eye.dot(x), at.y - view.eye.dot(y), at.z, at.w).as_vec4();
            ShadeLevel { x: x.as_vec3().extend(draw as u32 as f32), y: y.as_vec3().extend(0.0), center }
        });
        gpu.queue.write_buffer(&self.levels, 0, bytemuck::cast_slice(&levels));
        let mut shade = vec![x.as_vec3().extend(1.0), y.as_vec3().extend(0.0)];
        shade.extend(levels.iter().map(|l| l.center));
        gpu.queue.write_buffer(&self.shade.uniform, 0, bytemuck::cast_slice(&shade));

        if levels.iter().all(|l| l.x.w < 0.5) {
            return;
        }
        let mut pass = begin(encoder, "cloud shade");
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &self.field_group, &[]);
        // The layer after the levels tells how overcast it is.
        for (pipeline, group) in &self.shade_steps {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(2, group, &[]);
            pass.dispatch_workgroups(SHADE.div_ceil(8), SHADE.div_ceil(8), LEVELS as u32 + 1);
        }
    }

    pub fn draw(&mut self, _gpu: &Gpu, globals: &Globals, targets: &Targets, encoder: &mut wgpu::CommandEncoder) {
        let s = &self.sized;
        let turn = self.age as usize % 2;
        // Far out one look at the map per pixel replaces the march.
        let far = far_share(globals.view.eye.length() - PLANET_RADIUS);
        self.marched = far < 1.0;
        if self.marched {
            let mut pass = begin(encoder, "clouds");
            pass.set_bind_group(0, &globals.bind_group, &[]);
            pass.set_bind_group(1, &self.seen_group, &[]);
            pass.set_pipeline(&self.trace_pipeline);
            pass.set_bind_group(2, &s.trace, &[]);
            pass.dispatch_workgroups(s.traced.0.div_ceil(8), s.traced.1.div_ceil(8), 1);
            pass.set_pipeline(&self.blend_pipeline);
            pass.set_bind_group(2, &s.blend[turn], &[]);
            pass.dispatch_workgroups(s.size.0.div_ceil(8), s.size.1.div_ceil(8), 1);
        }
        let mut pass = color_pass(encoder, "cloud over", &targets.hdr, wgpu::LoadOp::Load);
        pass.set_pipeline(&self.over_pipeline);
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &self.seen_group, &[]);
        pass.set_bind_group(2, &s.over[turn], &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        self.age = self.age.wrapping_add(1);
    }
}

impl Sized {
    fn new(
        gpu: &Gpu,
        targets: &Targets,
        budget: &Budget,
        trace_layout: &wgpu::BindGroupLayout,
        blend_layout: &wgpu::BindGroupLayout,
        over_layout: &wgpu::BindGroupLayout,
        blue: &wgpu::TextureView,
    ) -> Self {
        use wgpu::BindingResource::TextureView;
        let shrink = |s: (u32, u32), by: u32| (s.0.div_ceil(by).max(1), s.1.div_ceil(by).max(1));
        let size = shrink(targets.size, budget.scale);
        let traced = shrink(size, budget.pattern);
        let make = |label, size: (u32, u32), format| {
            gpu.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default())
        };
        let light = make("cloud light", traced, HDR_FORMAT);
        let distance = make("cloud distance", traced, Format::R32Float);
        let frames = [make("clouds a", size, HDR_FORMAT), make("clouds b", size, HDR_FORMAT)];
        let trace = group(
            gpu,
            trace_layout,
            &[TextureView(&targets.depth), TextureView(blue), TextureView(&light), TextureView(&distance)],
        );
        let blend = [0, 1].map(|i| {
            group(
                gpu,
                blend_layout,
                &[
                    TextureView(&light),
                    TextureView(&distance),
                    TextureView(&frames[1 - i]),
                    TextureView(&frames[i]),
                ],
            )
        });
        let over =
            [0, 1].map(|i| group(gpu, over_layout, &[TextureView(&targets.depth), TextureView(&frames[i])]));
        Self { trace, traced, blend, over, size }
    }
}

fn entry(binding: u32, visibility: wgpu::ShaderStages, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None }
}

fn uniform_type() -> wgpu::BindingType {
    wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: false,
        min_binding_size: None,
    }
}

fn texture_type(view_dimension: wgpu::TextureViewDimension) -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension,
        multisampled: false,
    }
}

fn storage_type(format: Format, view_dimension: wgpu::TextureViewDimension) -> wgpu::BindingType {
    wgpu::BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format, view_dimension }
}

fn uniform(gpu: &Gpu, label: &str, size: usize) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn layout(gpu: &Gpu, label: &str, entries: &[wgpu::BindGroupLayoutEntry]) -> wgpu::BindGroupLayout {
    gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries })
}

/// Resources take bindings 0, 1, 2... in order.
fn group(gpu: &Gpu, layout: &wgpu::BindGroupLayout, resources: &[wgpu::BindingResource<'_>]) -> wgpu::BindGroup {
    let entries: Vec<_> = resources
        .iter()
        .enumerate()
        .map(|(i, r)| wgpu::BindGroupEntry { binding: i as u32, resource: r.clone() })
        .collect();
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries: &entries })
}

fn compute_pipeline(
    gpu: &Gpu,
    label: &str,
    module: &wgpu::ShaderModule,
    entry: &str,
    layouts: &[&wgpu::BindGroupLayout],
) -> wgpu::ComputePipeline {
    let layouts: Vec<_> = layouts.iter().map(|l| Some(*l)).collect();
    let layout = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &layouts,
        ..Default::default()
    });
    gpu.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        module,
        entry_point: Some(entry),
        compilation_options: Default::default(),
        cache: None,
    })
}

fn begin<'e>(encoder: &'e mut wgpu::CommandEncoder, label: &str) -> wgpu::ComputePass<'e> {
    encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some(label), timestamp_writes: None })
}

fn plain_shader(gpu: &Gpu, label: &str, source: &str) -> wgpu::ShaderModule {
    gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

/// For what is painted once and then kept on disk, see `kept`.
const PAINTED: wgpu::TextureUsages = wgpu::TextureUsages::STORAGE_BINDING
    .union(wgpu::TextureUsages::TEXTURE_BINDING)
    .union(wgpu::TextureUsages::COPY_SRC)
    .union(wgpu::TextureUsages::COPY_DST);

/// A tiling 3D texture with every mip filled.
fn fill_noise(gpu: &Gpu, size: u32, kind: u32) -> wgpu::TextureView {
    let mips = size.ilog2() + 1;
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("cloud noise"),
        size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: size },
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: Format::Rgba8Unorm,
        usage: PAINTED,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let code = [include_str!("clouds.rs"), include_str!("shaders/clouds_noise.wgsl")];
    painted(gpu, ["cloud shapes", "cloud wisps"][kind as usize], &code, &[&texture], || paint_noise(gpu, &texture, kind));
    texture.create_view(&Default::default())
}

fn paint_noise(gpu: &Gpu, texture: &wgpu::Texture, kind: u32) {
    use wgpu::BindingResource::TextureView;
    let compute = wgpu::ShaderStages::COMPUTE;
    let d3 = wgpu::TextureViewDimension::D3;
    let (size, mips) = (texture.width(), texture.mip_level_count());
    let level = |i| {
        texture.create_view(&wgpu::TextureViewDescriptor {
            base_mip_level: i,
            mip_level_count: Some(1),
            ..Default::default()
        })
    };
    let module = plain_shader(gpu, "cloud noise", include_str!("shaders/clouds_noise.wgsl"));
    let fill_layout = layout(
        gpu,
        "cloud noise",
        &[entry(0, compute, uniform_type()), entry(1, compute, storage_type(Format::Rgba8Unorm, d3))],
    );
    // Explicit bindings: halving skips the uniform.
    let halve_layout = layout(
        gpu,
        "halve noise",
        &[entry(1, compute, storage_type(Format::Rgba8Unorm, d3)), entry(2, compute, texture_type(d3))],
    );
    let fill = compute_pipeline(gpu, "cloud noise", &module, "fill_noise", &[&fill_layout]);
    let halve = compute_pipeline(gpu, "halve noise", &module, "halve_noise", &[&halve_layout]);
    let settings = uniform(gpu, "cloud noise", 16);
    gpu.queue.write_buffer(&settings, 0, bytemuck::cast_slice(&[size, kind, 0, 0]));
    let first = level(0);
    let fill_group = group(gpu, &fill_layout, &[settings.as_entire_binding(), TextureView(&first)]);
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    {
        let mut pass = begin(&mut encoder, "cloud noise");
        pass.set_pipeline(&fill);
        pass.set_bind_group(0, &fill_group, &[]);
        let n = size.div_ceil(4);
        pass.dispatch_workgroups(n, n, n);
        pass.set_pipeline(&halve);
        for i in 1..mips {
            let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &halve_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 1, resource: TextureView(&level(i)) },
                    wgpu::BindGroupEntry { binding: 2, resource: TextureView(&level(i - 1)) },
                ],
            });
            pass.set_bind_group(0, &bind, &[]);
            let n = (size >> i).max(1).div_ceil(4);
            pass.dispatch_workgroups(n, n, n);
        }
    }
    gpu.queue.submit([encoder.finish()]);
    note_card(&gpu.queue, || "noise for the clouds".into());
}

/// The whole globe as a cube map, and a finer map around the landmark, both with smaller copies for far views.
/// The great storm's middle, then east and north there. The first carries `w`.
fn storm_axes(w: f32) -> [Vec4; 3] {
    let (east, north, up) = east_north_up(storm::middle());
    [up.as_vec3().extend(w), east.as_vec3().extend(0.0), north.as_vec3().extend(0.0)]
}

fn paint_weather(gpu: &Gpu, site: &Site) -> (wgpu::TextureView, wgpu::TextureView, wgpu::TextureView) {
    use wgpu::TextureViewDimension::{Cube, D2};
    let maps = [(GLOBE, 6), (SITE_MAP, 1), (STORM_MAP, 1)].map(|(size, layers)| weather_map(gpu, size, layers, size.ilog2() + 1, Format::Rgba8Unorm));
    let place = format!("{site:?}");
    let code = [&place, include_str!("clouds.rs"), include_str!("storm.rs"), include_str!("shaders/clouds_weather.wgsl")];
    painted(gpu, "weather", &code, &maps.each_ref(), || paint_maps(gpu, site, &maps));
    let whole = |texture: &wgpu::Texture, dimension| {
        texture.create_view(&wgpu::TextureViewDescriptor { dimension: Some(dimension), ..Default::default() })
    };
    (whole(&maps[0], Cube), whole(&maps[1], D2), whole(&maps[2], D2))
}

fn weather_map(gpu: &Gpu, size: u32, layers: u32, mips: u32, format: Format) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("weather"),
        size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: layers },
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: PAINTED,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn paint_maps(gpu: &Gpu, site: &Site, maps: &[wgpu::Texture; 3]) {
    use wgpu::BindingResource::{Sampler, TextureView};
    use wgpu::TextureViewDimension::{Cube, D2Array};
    let compute = wgpu::ShaderStages::COMPUTE;
    let module = plain_shader(gpu, "weather", include_str!("shaders/clouds_weather.wgsl"));
    let sampled = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
    let flow_layout = layout(
        gpu,
        "weather flow",
        &[entry(0, compute, uniform_type()), entry(2, compute, storage_type(Format::Rgba16Float, D2Array))],
    );
    let paint_layout = layout(
        gpu,
        "weather",
        &[
            entry(0, compute, uniform_type()),
            entry(1, compute, storage_type(Format::Rgba8Unorm, D2Array)),
            entry(3, compute, texture_type(Cube)),
            entry(4, compute, sampled),
        ],
    );
    let shrink_layout = layout(
        gpu,
        "shrink weather",
        &[entry(1, compute, storage_type(Format::Rgba8Unorm, D2Array)), entry(5, compute, texture_type(D2Array))],
    );
    let flow_pipeline = compute_pipeline(gpu, "weather flow", &module, "paint_flow", &[&flow_layout]);
    let paint_pipeline = compute_pipeline(gpu, "weather", &module, "paint_weather", &[&paint_layout]);
    let shrink_pipeline = compute_pipeline(gpu, "shrink weather", &module, "shrink_weather", &[&shrink_layout]);
    let bind = |layout: &wgpu::BindGroupLayout, entries: &[(u32, wgpu::BindingResource<'_>)]| {
        let entries: Vec<_> =
            entries.iter().map(|(binding, r)| wgpu::BindGroupEntry { binding: *binding, resource: r.clone() }).collect();
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("weather"), layout, entries: &entries })
    };

    let (east, north, up) = east_north_up(site.landmark);
    // The way down leads from beyond the landing spot towards the landmark.
    let back = site.landing - site.landmark;
    let along = DVec2::new(back.dot(east), back.dot(north)).normalize_or(DVec2::NEG_Y);
    let settings = [(0.0f32, 1.0), (1.0, SITE_REACH), (2.0, storm::REACH)].map(|(map, reach)| {
        let buffer = uniform(gpu, "weather", 112);
        let [storm, storm_east, storm_north] = storm_axes(reach as f32);
        let values = [
            up.as_vec3().extend(0.0),
            east.as_vec3().extend((back.length() * PLANET_RADIUS / 1000.0) as f32),
            north.as_vec3().extend(0.0),
            Vec4::new(map, PLANET_RADIUS as f32, along.x as f32, along.y as f32),
            storm,
            storm_east,
            storm_north,
        ];
        gpu.queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&values));
        buffer
    });
    let level = |texture: &wgpu::Texture, i: u32| {
        texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(D2Array),
            base_mip_level: i,
            mip_level_count: Some(1),
            ..Default::default()
        })
    };
    let whole = |texture: &wgpu::Texture, dimension| {
        texture.create_view(&wgpu::TextureViewDescriptor { dimension: Some(dimension), ..Default::default() })
    };
    let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("weather flow"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });

    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    let flow = weather_map(gpu, FLOW, 6, 1, Format::Rgba16Float);
    {
        let mut pass = begin(&mut encoder, "weather flow");
        pass.set_pipeline(&flow_pipeline);
        let group =
            bind(&flow_layout, &[(0, settings[0].as_entire_binding()), (2, TextureView(&level(&flow, 0)))]);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(FLOW.div_ceil(8), FLOW.div_ceil(8), 6);
    }
    for (n, texture) in maps.iter().enumerate() {
        let (size, layers, mips) = (texture.width(), texture.depth_or_array_layers(), texture.mip_level_count());
        let mut pass = begin(&mut encoder, "weather");
        pass.set_pipeline(&paint_pipeline);
        let group = bind(
            &paint_layout,
            &[
                (0, settings[n].as_entire_binding()),
                (1, TextureView(&level(texture, 0))),
                (3, TextureView(&whole(&flow, Cube))),
                (4, Sampler(&sampler)),
            ],
        );
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(size.div_ceil(8), size.div_ceil(8), layers);
        pass.set_pipeline(&shrink_pipeline);
        for i in 1..mips {
            let group = bind(
                &shrink_layout,
                &[(1, TextureView(&level(texture, i))), (5, TextureView(&level(texture, i - 1)))],
            );
            pass.set_bind_group(0, &group, &[]);
            let n = (size >> i).max(1).div_ceil(8);
            pass.dispatch_workgroups(n, n, layers);
        }
    }
    gpu.queue.submit([encoder.finish()]);
    note_card(&gpu.queue, || "weather over the globe".into());
}

/// Void and cluster: hand out ranks so that each new point lands in the emptiest spot.
fn blue_ranks(n: usize) -> Vec<u32> {
    let kernel: Vec<f32> = (0..n * n)
        .map(|i| {
            let wrap = |v: usize| v.min(n - v) as f32;
            let (x, y) = (wrap(i % n), wrap(i / n));
            (-(x * x + y * y) / (2.0 * 1.9 * 1.9)).exp()
        })
        .collect();
    let mut energy: Vec<f32> = (0..n * n).map(|i| (i.wrapping_mul(2_654_435_761) >> 8 & 255) as f32 * 1e-6).collect();
    let mut rank = vec![u32::MAX; n * n];
    for r in 0..n * n {
        let best = (0..n * n)
            .filter(|&i| rank[i] == u32::MAX)
            .min_by(|&a, &b| energy[a].total_cmp(&energy[b]))
            .unwrap();
        rank[best] = r as u32;
        let (bx, by) = (best % n, best / n);
        for y in 0..n {
            let row = (y + n - by) % n * n;
            for x in 0..n {
                energy[y * n + x] += kernel[row + (x + n - bx) % n];
            }
        }
    }
    rank
}

fn blue_noise(gpu: &Gpu) -> wgpu::TextureView {
    let n = BLUE as usize;
    let values: Vec<f32> = blue_ranks(n).iter().map(|r| (*r as f32 + 0.5) / (n * n) as f32).collect();
    let extent = wgpu::Extent3d { width: BLUE, height: BLUE, depth_or_array_layers: 1 };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("blue noise"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: Format::R32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    gpu.queue.write_texture(
        texture.as_image_copy(),
        bytemuck::cast_slice(&values),
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(BLUE * 4), rows_per_image: None },
        extent,
    );
    texture.create_view(&Default::default())
}
