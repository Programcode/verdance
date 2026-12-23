//! From HDR light to the picture on screen. Rough stand-in.

use crate::gpu::{Gpu, texture_entry};
use crate::renderer::{Globals, Targets, color_pass};

pub struct Post {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
}

impl Post {
    /// `output` is an sRGB format, so the shader writes linear colour.
    pub fn new(gpu: &Gpu, globals: &Globals, targets: &Targets, output: wgpu::TextureFormat) -> Self {
        let layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post"),
            entries: &[texture_entry(0, wgpu::TextureSampleType::Float { filterable: true })],
        });
        let module = gpu.shader("post", include_str!("shaders/post.wgsl"));
        let pipeline = gpu.fullscreen_pipeline("post", &module, &[&globals.layout, &layout], output, None);
        let bind_group = Self::bind(gpu, &layout, targets);
        Self { pipeline, layout, bind_group }
    }

    fn bind(gpu: &Gpu, layout: &wgpu::BindGroupLayout, targets: &Targets) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&targets.hdr),
            }],
        })
    }

    pub fn resize(&mut self, gpu: &Gpu, targets: &Targets) {
        self.bind_group = Self::bind(gpu, &self.layout, targets);
    }

    pub fn draw(
        &mut self,
        _gpu: &Gpu,
        globals: &Globals,
        _targets: &Targets,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
    ) {
        let mut pass = color_pass(encoder, "post", output, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}
