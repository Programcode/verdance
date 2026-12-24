//! Device setup and the few helpers every pass shares.

#[allow(unused_imports)] use crate::gpu::Salted as _;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;

pub const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

pub const GLOBALS: &str = include_str!("shaders/globals.wgsl");
pub const ATMOSPHERE: &str = include_str!("shaders/atmosphere.wgsl");

/// Where every graphics device comes from.
pub fn instance() -> wgpu::Instance {
    let mut about = wgpu::InstanceDescriptor::new_without_display_handle();
    // Draw arguments written on the graphics card would each be checked by a compute pass first.
    // Only our own culling writes them, and there are hundreds in a frame.
    about.flags.remove(wgpu::InstanceFlags::VALIDATION_INDIRECT_CALL);
    wgpu::Instance::new(about)
}

/// Do two things at once. For whatever waits on the graphics driver, which takes a while over each shader.
pub fn both<A: Send, B>(a: impl FnOnce() -> A + Send, b: impl FnOnce() -> B) -> (A, B) {
    std::thread::scope(|threads| {
        let a = threads.spawn(a);
        let b = b();
        (a.join().unwrap_or_else(|e| std::panic::resume_unwind(e)), b)
    })
}

/// Something made on a thread of its own, see `Gpu::later`. Empty until it is there.
pub struct Later<T>(Arc<OnceLock<T>>);

impl<T> Later<T> {
    pub fn get(&self) -> Option<&T> {
        self.0.get()
    }
}

#[derive(Clone)]
pub struct Gpu {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// True on a CPU renderer, whose timings say nothing about real hardware.
    pub software: bool,
    making: Arc<Mutex<Vec<JoinHandle<()>>>>,
    /// Something is on screen while things are made, so large pieces go to the graphics card bit by bit.
    pub watched: bool,
}

impl Gpu {
    pub fn new(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Self {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            ..Default::default()
        }))
        .expect("no graphics adapter found");
        let info = adapter.get_info();
        eprintln!("Drawing with {} ({:?})", info.name, info.backend);
        // Block compression and timestamps help where present. Nothing may depend on them.
        let wanted = wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::DUAL_SOURCE_BLENDING;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("verdance"),
            required_features: adapter.features() & wanted,
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .expect("the graphics device could not start");
        Self { software: info.device_type == wgpu::DeviceType::Cpu, adapter, device, queue, making: Default::default(), watched: false }
    }

    /// Make something on a thread of its own. The driver takes long over each shader the first time, and the view from orbit
    /// needs only half of them.
    pub fn later<T: Send + Sync + 'static>(&self, name: &'static str, make: impl FnOnce(&Gpu) -> T + Send + 'static) -> Later<T> {
        let place = Arc::new(OnceLock::new());
        let (gpu, own) = (self.clone(), place.clone());
        self.making.lock().unwrap().push(std::thread::spawn(move || {
            own.set(crate::session::timed(name, || make(&gpu))).ok();
        }));
        Later(place)
    }

    /// Whether everything started with `later` is there.
    pub fn all_made(&self) -> bool {
        self.making.lock().unwrap().iter().all(|m| m.is_finished())
    }

    /// Wait for all of it.
    pub fn finish(&self) {
        let making = std::mem::take(&mut *self.making.lock().unwrap());
        making.into_iter().for_each(|m| m.join().expect("a part of the scene could not be made"));
    }

    /// Give the card what it has been handed so far and leave it room for a frame, if anyone is watching.
    pub fn breathe(&self, milliseconds: u64) {
        if self.watched {
            self.queue.submit([]);
            std::thread::sleep(std::time::Duration::from_millis(milliseconds));
        }
    }

    /// Compile WGSL with the frame uniform and atmosphere functions in front of it.
    pub fn shader(&self, label: &str, source: &str) -> wgpu::ShaderModule {
        self.shader_parts(label, &[source])
    }

    /// Same, joining several shared pieces.
    pub fn shader_parts(&self, label: &str, parts: &[&str]) -> wgpu::ShaderModule {
        let source = [&[GLOBALS, ATMOSPHERE], parts].concat().join("\n");
        self.device.shad(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        })
    }

    pub fn target(&self, label: &str, size: (u32, u32), format: wgpu::TextureFormat) -> wgpu::TextureView {
        self.device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: size.0.max(1), height: size.1.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&Default::default())
    }

    /// A pipeline that covers the screen. The shader supplies `fs`; `fullscreen_vs` comes from globals.wgsl.
    pub fn fullscreen_pipeline(
        &self,
        label: &str,
        module: &wgpu::ShaderModule,
        layouts: &[&wgpu::BindGroupLayout],
        format: wgpu::TextureFormat,
        blend: Option<wgpu::BlendState>,
    ) -> wgpu::RenderPipeline {
        let layouts: Vec<_> = layouts.iter().map(|l| Some(*l)).collect();
        let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &layouts,
            ..Default::default()
        });
        self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("fullscreen_vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

/// For passes that output light added in front and how much of the background survives in alpha.
pub const OVER_BACKGROUND: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::SrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent::REPLACE,
};

/// Bind group layout entry for a texture read with `textureLoad` or a sampler.
pub fn texture_entry(binding: u32, sample_type: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

/// Temporary: shaders the driver has never seen.
pub trait Salted { fn shad(&self, d: wgpu::ShaderModuleDescriptor) -> wgpu::ShaderModule; }
impl Salted for wgpu::Device {
    fn shad(&self, d: wgpu::ShaderModuleDescriptor) -> wgpu::ShaderModule {
        let salt = std::env::var("SALT").unwrap_or("1".into());
        let wgpu::ShaderSource::Wgsl(code) = &d.source else { panic!() };
        let code = code.replace("3.14159", &format!("3.14159{salt}"));
        self.create_shader_module(wgpu::ShaderModuleDescriptor { label: d.label, source: wgpu::ShaderSource::Wgsl(code.into()) })
    }
}
