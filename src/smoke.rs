//! Smoke over the burning world, lit by its fires, and sparks near the eye. Costs nothing anywhere else.

use crate::gpu::{Gpu, HDR_FORMAT, Later, OVER_BACKGROUND, texture_entry};
use crate::renderer::{Globals, Targets, color_pass};

/// Metres above the ground from which the smoke is too thin and too small to see.
const HIGHEST: f64 = 2.4e6;
const SPARKS: u32 = 900;
/// Sparks do not rise higher than this over the lake.
const SPARKS_REACH: f64 = 400.0;

pub struct Smoke {
    layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    /// The air and the sparks in it.
    pipelines: Later<[wgpu::RenderPipeline; 2]>,
}

impl Smoke {
    pub fn new(gpu: &Gpu, globals: &Globals, targets: &Targets) -> Self {
        let layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("smoke"),
            entries: &[texture_entry(0, wgpu::TextureSampleType::Depth)],
        });
        let groups = [globals.layout.clone(), layout.clone()];
        let pipelines = gpu.later("smoke shaders", move |gpu| {
            let module = gpu.shader("smoke", include_str!("shaders/smoke.wgsl"));
            let air = gpu.fullscreen_pipeline("smoke", &module, &groups.each_ref(), HDR_FORMAT, Some(OVER_BACKGROUND));
            let both = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("sparks"),
                bind_group_layouts: &groups.each_ref().map(Some),
                ..Default::default()
            });
            let sparks = gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("sparks"),
                layout: Some(&both),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("spark_vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("spark_fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR_FORMAT,
                        blend: Some(OVER_BACKGROUND),
                        write_mask: wgpu::ColorWrites::COLOR,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
            [air, sparks]
        });
        let bind_group = Self::bind(gpu, &layout, targets);
        Self { layout, bind_group, pipelines }
    }

    fn bind(gpu: &Gpu, layout: &wgpu::BindGroupLayout, targets: &Targets) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("smoke"),
            layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&targets.depth) }],
        })
    }

    pub fn resize(&mut self, gpu: &Gpu, targets: &Targets) {
        self.bind_group = Self::bind(gpu, &self.layout, targets);
    }

    /// Use both without drawing any. Group 0 is bound.
    pub fn touch(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_bind_group(1, &self.bind_group, &[]);
        for pipeline in self.pipelines.get().into_iter().flatten() {
            pass.set_pipeline(pipeline);
            pass.draw(0..1, 0..1);
        }
    }

    /// Lay the smoke over the finished picture. `clear` is how far the eye is above the ground.
    pub fn draw(&self, globals: &Globals, targets: &Targets, clear: f64, encoder: &mut wgpu::CommandEncoder) {
        let [(center, radius), (fire, wide)] = globals.ember;
        let eye = globals.view.eye;
        if eye.distance(center) - radius > HIGHEST {
            return;
        }
        let Some([air, sparks]) = self.pipelines.get() else { return };
        let mut pass = color_pass(encoder, "smoke", &targets.hdr, wgpu::LoadOp::Load);
        pass.set_bind_group(0, &globals.bind_group, &[]);
        pass.set_bind_group(1, &self.bind_group, &[]);
        pass.set_pipeline(air);
        pass.draw(0..3, 0..1);
        if clear < SPARKS_REACH && eye.distance(fire) < wide * 1.3 {
            pass.set_pipeline(sparks);
            pass.draw(0..6, 0..SPARKS);
        }
    }
}
