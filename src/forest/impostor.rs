//! Pictures of each tree from 64 directions, drawn once at startup, for trees too far to need a mesh.

use wgpu::util::DeviceExt;

use super::{COMMON, DRAW, VERTEX};
use crate::gpu::{DEPTH_FORMAT, Gpu, texture_entry};
use crate::session::note_card;
use crate::shadow;

/// Pixels along one page. A page is 8 x 8 views.
const PAGE: u32 = 768;
const VIEWS: u32 = 8;
const MIPS: u32 = 5;
pub const ALBEDO: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
pub const DETAIL: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub struct Subject {
    pub indices: [std::ops::Range<u32>; 2],
    pub middle: f32,
    pub reach: f32,
}

pub struct Atlas {
    pub albedo: wgpu::TextureView,
    pub detail: wgpu::TextureView,
    pub bytes: u64,
}

/// An atlas with nothing drawn yet.
struct Pair {
    albedo: wgpu::Texture,
    detail: wgpu::Texture,
}

impl Pair {
    fn new(gpu: &Gpu, size: u32, layers: u32, mips: u32) -> Self {
        let make = |label, format| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: layers },
                mip_level_count: mips,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        Self { albedo: make("far trees albedo", ALBEDO), detail: make("far trees detail", DETAIL) }
    }

    fn page(&self, layer: u32, mip: u32) -> [wgpu::TextureView; 2] {
        [&self.albedo, &self.detail].map(|t| {
            t.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                base_mip_level: mip,
                mip_level_count: Some(1),
                ..Default::default()
            })
        })
    }

    fn all(&self) -> [wgpu::TextureView; 2] {
        [&self.albedo, &self.detail].map(|t| {
            t.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            })
        })
    }
}

/// Views to bind while the real atlas does not exist yet, which is while it is being drawn.
pub fn blank(gpu: &Gpu) -> [wgpu::TextureView; 2] {
    Pair::new(gpu, 4, 1, 1).all()
}

fn targets(views: &[wgpu::TextureView; 2]) -> [Option<wgpu::RenderPassColorAttachment<'_>>; 2] {
    [&views[0], &views[1]].map(|view| {
        Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
        })
    })
}

/// What it takes to draw the pictures. Made apart from drawing them, because the driver takes its
/// time over it and it needs no plants.
pub struct Baker {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    shrink_layout: wgpu::BindGroupLayout,
    shrink: wgpu::RenderPipeline,
}

impl Baker {
    pub fn new(gpu: &Gpu, textures_layout: &wgpu::BindGroupLayout) -> Self {
        let device = &gpu.device;
        let module = &gpu.shader_parts("forest bake", &[shadow::WGSL, COMMON, DRAW, include_str!("../shaders/forest_bake.wgsl")]);
        let formats = [ALBEDO, DETAIL].map(|f| Some(f.into()));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bake"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 9,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(16),
                },
                count: None,
            }],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("bake"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("bake"),
                bind_group_layouts: &[None, None, Some(&layout), Some(textures_layout)],
                ..Default::default()
            })),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs_bake"),
                compilation_options: Default::default(),
                buffers: &[Some(VERTEX)],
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
                module,
                entry_point: Some("fs_bake"),
                compilation_options: Default::default(),
                targets: &formats,
            }),
            multiview_mask: None,
            cache: None,
        });

        let shrink_module = gpu.shader("shrink", include_str!("../shaders/forest_shrink.wgsl"));
        let plain = wgpu::TextureSampleType::Float { filterable: false };
        let shrink_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shrink"),
            entries: &[texture_entry(0, plain), texture_entry(1, plain)],
        });
        let shrink = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shrink"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("shrink"),
                bind_group_layouts: &[None, Some(&shrink_layout)],
                ..Default::default()
            })),
            vertex: wgpu::VertexState {
                module: &shrink_module,
                entry_point: Some("fullscreen_vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shrink_module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &formats,
            }),
            multiview_mask: None,
            cache: None,
        });
        Self { layout, pipeline, shrink_layout, shrink }
    }
}

pub fn bake(
    gpu: &Gpu,
    baker: &Baker,
    subjects: &[Subject],
    (vertices, indices): (&wgpu::Buffer, &wgpu::Buffer),
    textures: &wgpu::BindGroup,
) -> Atlas {
    let device = &gpu.device;
    let Baker { layout, pipeline, shrink_layout, shrink } = baker;
    // Draw at twice the size, so the first shrink already smooths the edges.
    let big = Pair::new(gpu, PAGE * 2, 1, 1);
    let big_page = big.page(0, 0);
    let depth = gpu.target("bake depth", (PAGE * 2, PAGE * 2), DEPTH_FORMAT);
    let atlas = Pair::new(gpu, PAGE, subjects.len() as u32, MIPS);

    let step = device.limits().min_uniform_buffer_offset_alignment.max(16) as usize;
    let mut data = vec![0u8; step * (VIEWS * VIEWS) as usize * subjects.len()];
    for (i, s) in subjects.iter().enumerate() {
        for v in 0..VIEWS * VIEWS {
            let at = step * (i * (VIEWS * VIEWS) as usize + v as usize);
            let values = [(v % VIEWS) as f32, (v / VIEWS) as f32, s.middle, s.reach];
            data[at..at + 16].copy_from_slice(bytemuck::bytes_of(&values));
        }
    }
    let uniforms = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("bake"),
        contents: &data,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("bake"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 9,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &uniforms,
                offset: 0,
                size: wgpu::BufferSize::new(16),
            }),
        }],
    });

    for (i, s) in subjects.iter().enumerate() {
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bake"),
                color_attachments: &targets(&big_page),
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(3, textures, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            let side = (PAGE * 2 / VIEWS) as f32;
            for v in 0..VIEWS * VIEWS {
                pass.set_viewport((v % VIEWS) as f32 * side, (v / VIEWS) as f32 * side, side, side, 0.0, 1.0);
                let at = step * (i * (VIEWS * VIEWS) as usize + v as usize);
                pass.set_bind_group(2, &bind_group, &[at as u32]);
                for range in &s.indices {
                    if !range.is_empty() {
                        pass.draw_indexed(range.clone(), 0, 0..1);
                    }
                }
            }
        }
        let mut from = big_page.clone();
        for mip in 0..MIPS {
            let to = atlas.page(i as u32, mip);
            let source = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shrink"),
                layout: shrink_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&from[0]) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&from[1]) },
                ],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shrink"),
                color_attachments: &targets(&to),
                ..Default::default()
            });
            pass.set_pipeline(shrink);
            pass.set_bind_group(1, &source, &[]);
            pass.draw(0..3, 0..1);
            drop(pass);
            from = to;
        }
        gpu.queue.submit([encoder.finish()]);
        note_card(&gpu.queue, || "a picture of a far tree".into());
        // All of them at once would keep the graphics card from anything else for most of a second.
        gpu.breathe(40);
    }
    let [albedo, detail] = atlas.all();
    let bytes = subjects.len() as u64 * (PAGE as u64 * PAGE as u64 * 8) * 4 / 3;
    Atlas { albedo, detail, bytes }
}
