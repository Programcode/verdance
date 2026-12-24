//! How much to spend on light. Everything else about the picture stays the same.

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Quality {
    /// Share of the picture's resolution the scene is drawn at. The temporal filter makes up the rest.
    pub render_scale: f32,
    /// Most pixels the picture is made with. A Retina screen has three to four times as many, and
    /// one last pass stretches the picture over them.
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
    pub fn picture_size(&self, window: (u32, u32)) -> (u32, u32) {
        let pixels = window.0 as f32 * window.1 as f32;
        if pixels <= self.most_pixels as f32 {
            return window;
        }
        let shrink = (self.most_pixels as f32 / pixels).sqrt();
        ((window.0 as f32 * shrink) as u32, (window.1 as f32 * shrink) as u32)
    }

    pub fn drawn_size(&self, window: (u32, u32)) -> (u32, u32) {
        let picture = self.picture_size(window);
        let scale = |v: u32| ((v as f32 * self.render_scale).round() as u32).max(1);
        (scale(picture.0), scale(picture.1))
    }

    /// Macs and graphics built into the processor start on `laptop`. `VERDANCE_QUALITY=laptop` or
    /// `high` overrides it.
    pub fn chosen(gpu: &crate::gpu::Gpu) -> Self {
        match std::env::var("VERDANCE_QUALITY").as_deref() {
            Ok("laptop") => Self::LAPTOP,
            Ok("high") => Self::HIGH,
            _ if cfg!(target_os = "macos") => Self::LAPTOP,
            _ if gpu.adapter.get_info().device_type == wgpu::DeviceType::IntegratedGpu => Self::LAPTOP,
            _ => Self::HIGH,
        }
    }
}

/// Lowers the drawn resolution when frames come too late, such as once a fanless laptop is warm,
/// and raises it again when there is time to spare. It thinks in seconds, so nothing pumps.
pub struct Governor {
    pub scale: f32,
    best: f32,
    /// Frame time averaged over about a second, milliseconds.
    average: f32,
    /// Seconds spent too slow, or with time to spare if negative.
    strain: f32,
}

impl Governor {
    const LOWEST: f32 = 0.5;
    const STEP: f32 = 0.9;
    /// Slower than this is under 30 frames a second.
    const SLOW: f32 = 34.5;
    const EASY: f32 = 22.0;

    pub fn new(quality: &Quality) -> Self {
        Self { scale: quality.render_scale, best: quality.render_scale, average: 25.0, strain: 0.0 }
    }

    /// Take in how long the last frame took. True when `scale` has changed.
    pub fn frame(&mut self, seconds: f32) -> bool {
        // A single hitch is loading, not a slow graphics card.
        let seconds = seconds.min(0.08);
        let ms = seconds * 1e3;
        self.average += (ms - self.average) * seconds;
        self.strain = if self.average > Self::SLOW {
            self.strain.max(0.0) + seconds
        } else if self.average < Self::EASY {
            self.strain.min(0.0) - seconds
        } else {
            0.0
        };
        let wanted = if self.strain > 1.0 {
            (self.scale * Self::STEP).max(Self::LOWEST)
        } else if self.strain < -15.0 {
            (self.scale / Self::STEP).min(self.best)
        } else {
            return false;
        };
        self.strain = 0.0;
        self.average = 25.0;
        std::mem::replace(&mut self.scale, wanted) != wanted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A laptop that slows down gets a smaller picture until it keeps up, and settles there.
    #[test]
    fn a_warm_laptop_settles_at_a_scale_it_can_hold() {
        let mut g = Governor::new(&Quality::LAPTOP);
        let mut changes = 0;
        for _ in 0..3000 {
            // Forty milliseconds at full size, most of it for pixels.
            let ms = 8.0 + 32.0 * (g.scale / 0.75).powi(2);
            changes += g.frame(ms * 1e-3) as u32;
        }
        assert!(g.scale < 0.75 && changes <= 3, "{} after {changes} changes", g.scale);
    }
}
