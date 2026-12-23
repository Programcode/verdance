//! How much to spend on light. Everything else about the picture stays the same.

use crate::gpu::Gpu;

#[derive(Clone, Copy, Debug)]
pub struct Quality {
    /// Share of the output resolution the scene is drawn at. The temporal filter makes up the rest.
    pub render_scale: f32,
    /// Most pixels a Mac's window is drawn with. A Retina screen has three times as many, and the
    /// system scales the picture up to it for free.
    pub most_pixels: u32,
    pub shadow_resolution: u32,
    pub shadow_levels: usize,
    pub shadow_taps: u32,
    pub occlusion_slices: u32,
    pub occlusion_steps: u32,
    pub mist_steps: u32,
}

impl Quality {
    /// A fanless laptop.
    pub const LAPTOP: Self = Self {
        render_scale: 0.75,
        most_pixels: 1440 * 900,
        shadow_resolution: 1536,
        shadow_levels: 5,
        shadow_taps: 8,
        occlusion_slices: 1,
        occlusion_steps: 4,
        mist_steps: 16,
    };
    pub const HIGH: Self = Self {
        render_scale: 1.0,
        most_pixels: u32::MAX,
        shadow_resolution: 2048,
        shadow_levels: 5,
        shadow_taps: 14,
        occlusion_slices: 2,
        occlusion_steps: 5,
        mist_steps: 28,
    };

    /// The picture to make for a window of this size.
    pub fn output_size(&self, window: (u32, u32)) -> (u32, u32) {
        let pixels = window.0 as f32 * window.1 as f32;
        if !cfg!(target_os = "macos") || pixels <= self.most_pixels as f32 {
            return window;
        }
        let shrink = (self.most_pixels as f32 / pixels).sqrt();
        ((window.0 as f32 * shrink) as u32, (window.1 as f32 * shrink) as u32)
    }

    pub fn drawn_size(&self, output: (u32, u32)) -> (u32, u32) {
        let scale = |v: u32| ((v as f32 * self.render_scale).round() as u32).max(1);
        (scale(output.0), scale(output.1))
    }

    /// Graphics built into the processor, as in every laptop we aim for, get the light
    /// setting. `VERDANCE_QUALITY=laptop` or `high` overrides it.
    pub fn chosen(gpu: &Gpu) -> Self {
        match std::env::var("VERDANCE_QUALITY").as_deref() {
            Ok("laptop") => Self::LAPTOP,
            Ok("high") => Self::HIGH,
            _ if cfg!(target_os = "macos") => Self::LAPTOP,
            _ if gpu.adapter.get_info().device_type == wgpu::DeviceType::IntegratedGpu => Self::LAPTOP,
            _ => Self::HIGH,
        }
    }
}
