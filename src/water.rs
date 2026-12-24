//! Rivers, ponds and the sea. Surfaces come with the terrain tiles, so they share their levels and
//! blending. Drawn over a copy of the scene, which supplies the bed below and nearby reflections.

use crate::gpu::{DEPTH_FORMAT, Gpu, HDR_FORMAT, both, texture_entry};
use crate::renderer::{Globals, Targets};
use crate::shadow::{self, Shadow};
use crate::terrain::{SURF_SHADER, TILE_ATTRIBUTES, TILE_SHADER, TILE_STRIDE, Terrain, WATER_STRIDE};

pub struct Water {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    ripples: wgpu::TextureView,
    materials: wgpu::TextureView,
    repeat: wgpu::Sampler,
    clamp: wgpu::Sampler,
    scene: Scene,
}

struct Scene {
    color: wgpu::Texture,
    depth: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

impl Water {
    /// What takes a while and needs no ground yet.
    pub fn begin(gpu: &Gpu, globals: &Globals, shadow: &Shadow, shelf: &str) -> (wgpu::BindGroupLayout, wgpu::RenderPipeline, wgpu::TextureView) {
        let filtered = wgpu::TextureSampleType::Float { filterable: true };
        let sampler = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("water"),
            entries: &[
                texture_entry(0, filtered),
                texture_entry(1, wgpu::TextureSampleType::Depth),
                texture_entry(2, filtered),
                sampler(3),
                sampler(4),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: filtered,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let make = || {
            let module = gpu.shader_parts("water", &[shadow::WGSL, include_str!("shaders/moon.wgsl"), TILE_SHADER, SURF_SHADER, shelf, include_str!("shaders/shelf.wgsl"), include_str!("shaders/water.wgsl")]);
            let pipeline_layout = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("water"),
                bind_group_layouts: &[Some(&globals.layout), Some(&shadow.layout), Some(&layout)],
                ..Default::default()
            });
            gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("water"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[
                        Some(wgpu::VertexBufferLayout {
                            array_stride: WATER_STRIDE,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x3, 2 => Uint16x2, 3 => Float32x2],
                        }),
                        Some(wgpu::VertexBufferLayout {
                            array_stride: TILE_STRIDE,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &TILE_ATTRIBUTES,
                        }),
                    ],
                },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(HDR_FORMAT.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let (ripples, pipeline) = both(|| ripples(gpu), make);
        (layout, pipeline, ripples)
    }

    pub fn new(gpu: &Gpu, targets: &Targets, terrain: &Terrain, (layout, pipeline, ripples): (wgpu::BindGroupLayout, wgpu::RenderPipeline, wgpu::TextureView)) -> Self {
        let repeat = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ripples"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let clamp = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("scene copy"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let materials = terrain.materials.clone();
        let scene = Scene::new(gpu, &layout, &ripples, &materials, &repeat, &clamp, targets);
        Self { pipeline, layout, ripples, materials, repeat, clamp, scene }
    }

    /// Recreate whatever depends on the screen size.
    pub fn resize(&mut self, gpu: &Gpu, targets: &Targets) {
        self.scene = Scene::new(gpu, &self.layout, &self.ripples, &self.materials, &self.repeat, &self.clamp, targets);
    }

    pub fn draw(
        &mut self,
        globals: &Globals,
        targets: &Targets,
        shadow: &Shadow,
        terrain: &Terrain,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        if !terrain.has_water(&globals.frame.view_proj) {
            return;
        }
        for (from, to) in [(&targets.hdr, &self.scene.color), (&targets.depth, &self.scene.depth)] {
            encoder.copy_texture_to_texture(from.texture().as_image_copy(), to.as_image_copy(), to.size());
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("water"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &targets.hdr,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &targets.depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &shadow.bind_group, &[]);
        pass.set_bind_group(2, &self.scene.bind_group, &[]);
        terrain.draw_water(&mut pass, &globals.frame.view_proj);
    }

    /// Use what water is drawn from, without drawing any. See `Renderer::keep_at_hand`.
    pub fn touch(&self, terrain: &Terrain, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(2, &self.scene.bind_group, &[]);
        terrain.touch_water(pass);
    }
}

impl Scene {
    fn new(
        gpu: &Gpu,
        layout: &wgpu::BindGroupLayout,
        ripples: &wgpu::TextureView,
        materials: &wgpu::TextureView,
        repeat: &wgpu::Sampler,
        clamp: &wgpu::Sampler,
        targets: &Targets,
    ) -> Self {
        let copy = |label, like: &wgpu::TextureView| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: like.texture().size(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: like.texture().format(),
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let (color, depth) = (copy("scene copy", &targets.hdr), copy("scene depth copy", &targets.depth));
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("water"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&color.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&depth.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(ripples) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(repeat) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(clamp) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(materials) },
            ],
        });
        Self { color, depth, bind_group }
    }
}

/// Slopes of a patch of small waves that repeats without a seam: many swells whose lengths fit the
/// patch a whole number of times.
fn ripples(gpu: &Gpu) -> wgpu::TextureView {
    use rayon::prelude::*;
    const N: usize = 256;
    let random = |i: u32| {
        let n = i.wrapping_mul(0x9E37_79B1);
        let n = (n ^ (n >> 15)).wrapping_mul(0x2C1B_3C6D);
        ((n ^ (n >> 13)) >> 8) as f32 / (1 << 24) as f32
    };
    let swells: Vec<[f32; 4]> = (0..60)
        .map(|i| {
            let long = 2.0 + 26.0 * random(i * 4) * random(i * 4 + 1);
            // Mostly along the wind, some across it.
            let angle = (random(i * 4 + 2) - 0.5) * 3.4;
            let (x, y) = ((long * angle.cos()).round(), (long * angle.sin()).round());
            [x, y, random(i * 4 + 3) * std::f32::consts::TAU, 0.17 / (1.0 + 0.04 * long)]
        })
        .collect();
    let mut level: Vec<[f32; 2]> = (0..N * N)
        .into_par_iter()
        .map(|k| {
            let (u, v) = ((k % N) as f32 / N as f32, (k / N) as f32 / N as f32);
            swells.iter().fold([0.0; 2], |sum, [x, y, phase, steep]| {
                let length = x.hypot(*y).max(1.0);
                let c = ((x * u + y * v) * std::f32::consts::TAU + phase).cos() * steep;
                [sum[0] + c * x / length, sum[1] + c * y / length]
            })
        })
        .collect();
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ripples"),
        size: wgpu::Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 1 },
        mip_level_count: N.ilog2() + 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let mut side = N;
    for mip in 0..=N.ilog2() {
        let byte = |v: f32| ((v * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
        let bytes: Vec<[u8; 4]> = level.iter().map(|s| [byte(s[0]), byte(s[1]), 0, 255]).collect();
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: mip,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&bytes),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side as u32 * 4), rows_per_image: None },
            wgpu::Extent3d { width: side as u32, height: side as u32, depth_or_array_layers: 1 },
        );
        if side > 1 {
            let half = side / 2;
            level = (0..half * half)
                .map(|k| {
                    let i = (k / half * 2) * side + k % half * 2;
                    [0, 1].map(|c| (level[i][c] + level[i + 1][c] + level[i + side][c] + level[i + side + 1][c]) / 4.0)
                })
                .collect();
            side = half;
        }
    }
    texture.create_view(&Default::default())
}
