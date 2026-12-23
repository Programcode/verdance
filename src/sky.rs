//! Atmosphere over everything already drawn. Rough stand-in.

use crate::gpu::{Gpu, HDR_FORMAT, OVER_BACKGROUND, texture_entry};
use crate::renderer::{Globals, Targets, color_pass};

pub struct Sky {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
}

impl Sky {
    pub fn new(gpu: &Gpu, globals: &Globals, targets: &Targets) -> Self {
        let layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sky"),
            entries: &[texture_entry(0, wgpu::TextureSampleType::Depth)],
        });
        let module = gpu.shader("sky", include_str!("shaders/sky.wgsl"));
        let pipeline =
            gpu.fullscreen_pipeline("sky", &module, &[&globals.layout, &layout], HDR_FORMAT, Some(OVER_BACKGROUND));
        let bind_group = Self::bind(gpu, &layout, targets);
        Self { pipeline, layout, bind_group }
    }

    fn bind(gpu: &Gpu, layout: &wgpu::BindGroupLayout, targets: &Targets) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&targets.depth),
            }],
        })
    }

    pub fn resize(&mut self, gpu: &Gpu, targets: &Targets) {
        self.bind_group = Self::bind(gpu, &self.layout, targets);
    }

    pub fn draw(&mut self, _gpu: &Gpu, globals: &Globals, targets: &Targets, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = color_pass(encoder, "sky", &targets.hdr, wgpu::LoadOp::Load);
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}
